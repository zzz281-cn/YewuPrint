import {run} from './core.js';
const $=s=>document.querySelector(s);
const report=data=>run('reports',data);
export const diagnose=text=>report({kind:'diagnose',text:String(text??'')});
export const totals=items=>report({kind:'report',items}).totals;
export const csvValue=value=>report({kind:'field',text:String(value??'')});

export function mountReports(onFilter){
  let records=[],matching=[],ids=[];
  try {ids=JSON.parse(sessionStorage.getItem('yewu:lastJobs')||'[]');}catch{}
  function record(list){
    ids=[...new Set(list)];
    try{sessionStorage.setItem('yewu:lastJobs',JSON.stringify(ids));}catch{}
  }
  function update(items){
    records=items;
    const days=Number($('#job-period').value);
    const since=new Date();since.setHours(0,0,0,0);since.setDate(since.getDate()+1-(days||1));
    const {matches,totals:t,note,recent,review}=report({
      kind:'report',items,since:days?Math.max(0,Math.floor(since.getTime()/1000)):0,
      query:$('#job-query').value,recent:ids
    });
    matching=matches.map(view=>({...items[view.index],view}));
    const stats=[['任务',t.jobs],['已交付页数',t.pages],['预计用纸（张）',t.sheets],['待处理异常',t.issues]];
    $('#usage').replaceChildren(...stats.map(([k,v],index)=>{
      const box=document.createElement('div'),label=document.createElement('span'),value=document.createElement('strong');
      label.textContent=k;value.textContent=v;box.append(label,value);
      if(index===3&&Number(v)>0){
        box.dataset.tone='danger';
        box.title='点击查看历史中的异常任务';
        box.onclick=()=>document.querySelector('[data-job-filter="history"]')?.click();
      }
      return box;
    }));
    $('#usage-note').textContent=note;
    $('#export-jobs').disabled=!matching.length;
    $('#batch-result').hidden=!recent.length&&$('#receipt').hidden;
    $('#batch-result').classList.toggle('needs-review',review);
    $('#batch-states').replaceChildren(...recent.map(text=>{
      const line=document.createElement('p');line.textContent=text;return line;
    }));
    $('#jobs-empty-tip').textContent=matching.length?'请切换任务范围或查看最近提交结果。':'可更换搜索条件，或新建打印。';
    return matching;
  }
  $('#job-query').oninput=$('#job-period').onchange=()=>onFilter(records);
  $('#export-jobs').onclick=()=>{
    const csv=report({kind:'csv',items:matching,dates:matching.map(j=>new Date(j.created*1000).toLocaleString())});
    const link=document.createElement('a');
    link.download='页坞打印-用纸记录.csv';
    link.href=URL.createObjectURL(new Blob([csv],{type:'text/csv;charset=utf-8'}));
    link.click();setTimeout(()=>URL.revokeObjectURL(link.href),10000);
  };
  return {update,record};
}
