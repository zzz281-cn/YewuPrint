import {core,input,run} from './core.js';

const hashes=new WeakMap();
const reading=new WeakMap();
async function digest(file){
  const id=core.hash_start();
  if(!id)throw Error('正在读取的文件过多，请稍后重试。');
  let finished=false;
  try{
    for(let i=0;i<file.size;i+=1048576){
      input(new Uint8Array(await file.slice(i,i+1048576).arrayBuffer()));
      if(!core.hash_chunk(id))throw Error('文件摘要计算中断。');
    }
    const size=core.hash_finish(id);
    finished=true;
    if(size!==64)throw Error('文件摘要无效。');
    const hash=new TextDecoder().decode(new Uint8Array(core.memory.buffer,core.output(),size));
    hashes.set(file,hash);
    return hash;
  }finally{
    if(!finished)core.hash_finish(id);
  }
}
export async function identify(file){
  if(hashes.has(file))return hashes.get(file);
  if(!reading.has(file))reading.set(file,digest(file).finally(()=>reading.delete(file)));
  return reading.get(file);
}
const key=(file,trial=false)=>JSON.stringify([trial,file.name,hashes.get(file)]);
const storage='yewu:batch-2.1';
const persist=rows=>{
  const map=Object.fromEntries(rows.map(r=>[JSON.stringify([r.group,r.identity]),r]));
  try{sessionStorage.setItem(storage,JSON.stringify(map));return true;}catch{return false;}
};
function load(){
  try{
    const saved=sessionStorage.getItem(storage);
    if(saved)return Object.values(JSON.parse(saved));
    const legacy=sessionStorage.getItem('yewu:batch-1.8');
    if(legacy){
      const rows=Object.entries(JSON.parse(legacy)).map(([identity,row])=>({...row,identity}));
      if(persist(rows))sessionStorage.removeItem('yewu:batch-1.8');
      return rows;
    }
  }catch{}
  return [];
}

export function batchSender({api,requestId,progress,received=()=>{},chooseBatch,ready=()=>true,preflight}){
  let rows=load();
  const groups=new WeakMap();
  const batch=data=>run('batch',{...data,rows});
  function save(next){rows=next;persist(rows);}
  function find(file,trial=false){
    const id=key(file,trial);
    return rows.findLast(r=>r.identity===id&&(trial||!groups.has(file)||r.group===groups.get(file)));
  }
  function restore(entries,printer){
    const items=entries.map(({file})=>({name:file.name,identity:key(file)}));
    const order=batch({kind:'restore',items,printer});
    if(!order)return;
    const sorted=order.entries.map(({index,fields})=>{
      const item=entries[index];
      if(fields){
        groups.set(item.file,order.first.group);
        Object.assign(item,fields);
      }
      return item;
    });
    entries.splice(0,entries.length,...sorted);
    return order.first;
  }
  async function send(files,settings){
    const trial=Boolean(settings.options.trial);
    let legacy;
    try{legacy=JSON.parse(sessionStorage.getItem('yewu:incomplete'));}catch{}
    if(legacy&&Object.keys(legacy).length){
      if(!confirm('此标签页有旧版未完成的打印批次，无法可靠恢复。请先核对任务和出纸，确认已移除打印过的文件，再继续新批次。已核对并继续？'))return;
      try{sessionStorage.removeItem('yewu:incomplete');}catch{}
    }
    for(const {file} of files)await identify(file);
    const items=files.map(({file,pages,crop,page_crops,page_copies,copies})=>({
      identity:key(file,trial),name:file.name,pages,crop,page_crops,page_copies,copies,
      selected:!trial&&groups.has(file),group:groups.get(file),nonce:String(requestId())
    }));
    const request={kind:'plan',settings,items,group:String(requestId())};
    let plan=batch(request);
    if(plan.choose){
      const choice=chooseBatch?await chooseBatch(plan.choose,plan.printer):
        confirm(plan.choose+'\n确认作为新任务打印？')?'new':'cancel';
      if(choice!=='new')return;
      plan=batch({...request,fresh:true});
    }
    if(plan.lookup)plan=batch({...request,jobs:await api('jobs')});
    if(plan.conflict&&!confirm(plan.conflict))return;
    const {todo,group,ids}=plan;
    const finish=()=>save(batch({kind:'finish',group}));
    if(!todo.length){save(plan.rows);received(ids);finish();return -1;}
    if(preflight&&!await preflight(todo.map(t=>files[t.index]),settings.options))return;
    if(plan.confirm&&!confirm(plan.confirm))return;
    if(!ready(settings.printer))throw Error('设备或纸型已改变，请重新核对。');
    if(!trial)for(const t of todo)groups.set(files[t.index].file,group);
    // Persist the complete plan before posting any file, including the unsent tail.
    save(plan.rows);
    for(const [i,{index,key,args}] of todo.entries()){
      if(!ready(settings.printer))throw Error('设备或纸型已改变，请重新核对未提交的文件。');
      const {file}=files[index];
      const transition=(event,job)=>save(batch({kind:'transition',event,key,job}));
      transition('sending');
      progress(i+1,todo.length,file.name);
      const body=new FormData();
      body.set('settings',JSON.stringify(args));
      body.set('file',file,file.name);
      let job;
      try{job=await api('jobs',{method:'POST',body});}
      catch(error){
        const rejected=error.status>=400&&error.status<500;
        transition(rejected?'rejected':'unknown');
        throw Error(file.name+' · '+(rejected?error.message:'接收结果待核对，请保持原参数重试。')+' 已接收的文件将跳过。');
      }
      transition('accepted',job?.id);
      if(job?.id)ids.push(job.id);
      received(ids);
    }
    finish();
    return todo.length;
  }
  return {send,restore,hasTrial:file=>Boolean(find(file,true)),original:file=>find(file)?.printer,
    status(file){const row=find(file);return row?.done?'已接收':row?.uncertain?'待核对':row?'待重试':'';},
    forget(files,trial=false){
      for(const file of files){
        const row=find(file,trial);
        if(row)rows=rows.filter(r=>r!==row);
        if(!trial)groups.set(file,null);
      }
      persist(rows);
    }
  };
}
