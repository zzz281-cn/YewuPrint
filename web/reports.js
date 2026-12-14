const $=s=>document.querySelector(s);

export function diagnose(text=''){
  if(/卡纸|纸张堵塞/.test(text))return '按设备面板提示清除卡纸，合盖后刷新状态。';
  if(/缺纸|纸张用尽/.test(text))return '补充匹配的纸张，检查纸盒与进纸方向。';
  if(/Q5|USB/.test(text))return '检查 USB 原端口、标签方向与上盖，换纸后可到维护页校准间隙。';
  if(/脱机|离线|连接|端口/.test(text))return '检查电源和连接，确认 Windows 队列未设置为脱机。';
  if(/未应用|双面|纸型|纸张|驱动/.test(text))return '先在维护页查看支持的纸型和双面能力，尝试驱动默认设置。';
  if(/文件|PDF|图片|页码/.test(text))return '核对文件、页码和密码保护，必要时重新导出 PDF。';
  if(/暂停/.test(text))return '请在 Windows 打印队列中恢复打印。';
  return '请先核对 Windows 队列与实际出纸，再决定是否重打。';
}

export function totals(items){
  const t={jobs:items.length,handed:0,issues:0,pages:0,sheets:0,missing:0};
  for(const j of items){
    if(['failed','uncertain'].includes(j.status))t.issues++;
    if(j.status!=='handed_off')continue;
    t.handed++;
    if(!j.usage){t.missing++;continue;}
    t.pages+=j.usage.pages;t.sheets+=j.usage.sheets;
  }
  return t;
}

export function csvValue(v){
  const s=String(v??'');
  return '"'+(/^\s*[=+@-]/.test(s)?"'":"")+s.replaceAll('"','""')+'"';
}

export function mountReports(states,onFilter){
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
    const q=$('#job-query').value.trim().toLowerCase();
    matching=items.filter(j=>(!days||j.created*1000>=since)&&
      [j.printer,j.filename,states[j.status],j.windows_id].join(' ').toLowerCase().includes(q));
    const t=totals(matching);
    const stats=[['任务',t.jobs],['已交付页数',t.pages],['预计用纸（张）',t.sheets],['待处理异常',t.issues]];
    $('#usage').replaceChildren(...stats.map(([k,v])=>{
      const box=document.createElement('div'),label=document.createElement('span'),value=document.createElement('strong');
      label.textContent=k;value.textContent=v;box.append(label,value);return box;
    }));
    $('#usage-note').textContent='统计筛选结果中的进行中和历史任务，最多 100 条。按 Windows 交付记录估算，含试打，实际用量以设备为准。'+
      (t.missing?'有 '+t.missing+' 个旧任务缺少用纸数据。':'');
    $('#export-jobs').disabled=!matching.length;
    const recent=items.filter(j=>ids.includes(j.id));
    $('#batch-result').hidden=!recent.length && $('#receipt').hidden;
    const bad=recent.some(j=>['failed','uncertain'].includes(j.status));
    $('#batch-result').classList.toggle('needs-review',bad);
    $('#batch-states').replaceChildren(...recent.map(j=>{
      const line=document.createElement('p');
      line.textContent=j.filename+' · '+states[j.status]+(j.error?' · '+j.error+' '+diagnose(j.error):'');
      return line;
    }));
    $('#jobs-empty-tip').textContent=matching.length?'请切换任务范围或查看最近提交结果。':'可更换搜索条件，或新建打印。';
    return matching;
  }
  $('#job-query').oninput=$('#job-period').onchange=()=>onFilter(records);
  $('#export-jobs').onclick=()=>{
    const rows=[['时间','文件','打印机','状态','份数','交付页数','面数','预计用纸','纸宽 mm','纸高 mm','故障'],
      ...matching.map(j=>[new Date(j.created*1000).toLocaleString(),j.filename,j.printer,states[j.status],j.copies,
        j.usage?.pages,j.usage?.sides,j.usage?.sheets,j.usage?.width.toFixed(1),j.usage?.height.toFixed(1),j.error])];
    const link=document.createElement('a');
    link.download='页坞打印-用纸记录.csv';
    link.href=URL.createObjectURL(new Blob(['\ufeff',rows.map(r=>r.map(csvValue).join(',')).join('\r\n')],{type:'text/csv;charset=utf-8'}));
    link.click();setTimeout(()=>URL.revokeObjectURL(link.href),10000);
  };
  return {update,record};
}
