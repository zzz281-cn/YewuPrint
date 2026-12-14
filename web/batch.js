import {sha256} from '@noble/hashes/sha256';
import {bytesToHex} from '@noble/hashes/utils';

const hashes=new WeakMap();
export async function identify(file) {
  if(!hashes.has(file)){
    const digest=sha256.create();
    for(let i=0;i<file.size;i+=1048576){
      digest.update(new Uint8Array(await file.slice(i,i+1048576).arrayBuffer()));
    }
    hashes.set(file,bytesToHex(digest.digest()));
  }
  return hashes.get(file);
}

function key(file,trial=false) {
  return JSON.stringify([Boolean(trial),file?.name,hashes.get(file)]);
}

export function batchSender({api,requestId,progress,received=()=>{},chooseBatch,ready=()=>true,preflight}) {
  const storage='yewu:batch-2.1';
  let receipts={};
  const save=()=>{try{sessionStorage.setItem(storage,JSON.stringify(receipts));return true;}catch{return false;}};
  try{
    const saved=sessionStorage.getItem(storage);
    if(saved)receipts=JSON.parse(saved);
    else {
      const old=JSON.parse(sessionStorage.getItem('yewu:batch-1.8')||'{}');
      for(const [identity,row] of Object.entries(old)){
        receipts[JSON.stringify([row.group,identity])]={...row,identity};
      }
      if(save())sessionStorage.removeItem('yewu:batch-1.8');
    }
  }catch{}
  const groups=new WeakMap();
  const rowsFor=(file,trial=false)=>Object.values(receipts).filter(r=>r.identity===key(file,trial));
  function find(file,trial=false){
    const rows=rowsFor(file,trial);
    if(!trial && groups.has(file))return rows.find(r=>r.group===groups.get(file));
    return rows.at(-1);
  }
  const status=file=>{
    const row=find(file);
    return row?.done?'已接收':row?.uncertain?'待核对':row?'待重试':'';
  };
  function restore(entries,printer){
    const rows=entries.flatMap(entry=>rowsFor(entry.file));
    const first=rows.find(r=>!r.done&&r.printer===printer)??rows.find(r=>!r.done);
    if(!first)return;
    for(const item of entries){
      const row=rowsFor(item.file).find(r=>r.group===first.group);
      if(!row)continue;
      groups.set(item.file,row.group);
      item.range=row.pages.join(',');
      item.crop=row.crop;
      item.copies=row.itemCopies;
    }
    const rank=item=>find(item.file)?.group===first.group?find(item.file).order:Infinity;
    entries.sort((a,b)=>rank(a)-rank(b));
    return first;
  }
  async function send(files,settings) {
    const trial=Boolean(settings.options.trial);
    let oldBatch;
    try{oldBatch=JSON.parse(sessionStorage.getItem('yewu:incomplete'));}catch{}
    if(oldBatch&&Object.keys(oldBatch).length){
      if(!confirm('此标签页有旧版未完成的打印批次，无法可靠恢复。请先核对任务和出纸，确认已移除打印过的文件，再继续新批次。已核对并继续？'))return;
      try{sessionStorage.removeItem('yewu:incomplete');}catch{}
    }
    for(const item of files)await identify(item.file);
    const identities=files.map(({file})=>key(file,trial));
    if(new Set(identities).size!==files.length) throw Error('存在内容和名称都相同的文件，请用份数控制重复打印。');
    const old=files.map(({file})=>find(file,trial));
    const prior=old.filter(Boolean);
    const mixed=prior.some(row=>row.printer!==settings.printer||row.group!==prior[0].group)
      || (prior.length>0 && prior.length!==files.length);
    const onlyDone=prior.length>0&&prior.every(row=>row.done);
    if(mixed||onlyDone){
      const names=[...new Set(prior.map(row=>row.printer))].join('、');
      const list=files.map((item,i)=>item.file.name+' · '+(old[i]?.done?'原任务已接收':old[i]?'原批次未完成':'新增')).join('\n');
      const message='原打印机「'+names+'」 → 当前「'+settings.printer+'」\n'+list+
        '\n作为新任务会重新提交所选全部文件。请先确认没有重复出纸。';
      const choice=chooseBatch?await chooseBatch(message,prior[0].printer):
        confirm(message+'\n确认作为新任务打印？')?'new':'cancel';
      if(choice!=='new')return;
      old.fill(undefined);
    }
    const conflicts=files.filter(({file},i)=>!old[i]&&Object.values(receipts).some(r=>{
      const [test,name]=JSON.parse(r.identity);return test===trial&&name===file.name&&r.identity!==identities[i];
    }));
    if(conflicts.length&&!confirm('以下文件与未完成批次同名，但内容不同，将作为新文件打印。确认继续？\n'+conflicts.map(t=>t.file.name).join('\n')))return;
    const group=old.find(Boolean)?.group??requestId();
    const keys=identities.map(identity=>JSON.stringify([group,identity]));
    const ids=[];
    if(keys.some(k=>receipts[k]?.uncertain)) {
      const jobs=await api('jobs');
      for(const k of keys) {
        const row=receipts[k];
        if(!row?.uncertain)continue;
        const match=jobs.find(job=>job.request_id===row.id);
        if(match){row.done=true;row.uncertain=false;row.job=match.id;}
      }
      save();
    }
    const todo=files.map(({file,pages,crop,copies},index)=>{
      const k=keys[index],old=receipts[k];
      if(old?.done){if(old.job)ids.push(old.job);return null;}
      const {ui,...args}=settings;
      if(!trial&&copies!=null)args.copies=copies;
      const options={...args.options,pages,crop:crop??null};
      const snapshot=JSON.stringify({...args,options});
      if(old?.uncertain && old.snapshot!==snapshot)throw Error('「'+file.name+'」接收结果未知，请先核对任务，再恢复原参数或清除待核对回执。');
      return {file,k,old,snapshot,index,options,args,pages,crop,copies};
    }).filter(Boolean);
    const skipped=files.length-todo.length;
    const finish=()=>{
      const groups=new Set(keys.map(k=>receipts[k]?.group));
      for(const group of groups){
        const members=Object.keys(receipts).filter(k=>receipts[k].group===group);
        if(members.every(k=>receipts[k].done)) for(const k of members)delete receipts[k];
      }
      save();
    };
    if(!todo.length){
      received(ids);finish();return -1;
    }
    if(preflight && !await preflight(todo,settings.options))return;
    const changed=todo.filter(t=>t.old&&t.old.snapshot!==t.snapshot);
    if(!trial && (files.length>1||todo.some(t=>t.old)||todo.some(t=>t.copies!=null&&t.copies!==settings.copies))){
      const details=todo.map(t=>t.file.name+' · '+t.args.copies+' 份 · '+(t.pages.length?'第 '+t.pages.join(',')+' 页':'全部页')).join('\n');
      const header=(skipped?'跳过已接收的 '+skipped+' 个文件（'+files.filter((_,i)=>receipts[keys[i]]?.done).map(t=>t.file.name).join('、')+'）。':'')+
        (changed.length?'有 '+changed.length+' 个文件的参数已变更。':'')+
        '向「'+settings.printer+'」提交 '+todo.length+' 个文件，每面 '+(settings.options.nup||1)+' 页？';
      if(!confirm(header+'\n'+details)) return;
    }
    // All settings are durable before the first POST, including the tail of the batch.
    if(!ready(settings.printer))throw Error('设备或纸型已改变，请重新核对。');
    for(const t of todo) {
      if(!trial)groups.set(t.file,group);
      receipts[t.k]={group,identity:identities[t.index],order:t.index,itemCopies:t.copies,ui:settings.ui,printer:settings.printer,
        copies:settings.copies,pages:t.pages,crop:t.crop,options:t.options,snapshot:t.snapshot,
        id:t.old?.snapshot===t.snapshot?t.old.id:requestId(),uncertain:Boolean(t.old?.uncertain)};
    }
    save();
    for(const [i,t] of todo.entries()){
      if(!ready(settings.printer))throw Error('设备或纸型已改变，请重新核对未提交的文件。');
      const row=receipts[t.k]; row.uncertain=true;save();
      progress(i+1,todo.length,t.file.name);
      const body=new FormData();
      body.set('settings',JSON.stringify({...t.args,options:t.options,request_id:row.id}));
      body.set('file',t.file,t.file.name);
      try {
        const job=await api('jobs',{method:'POST',body});
        row.done=true;row.uncertain=false;row.job=job?.id;
        if(row.job)ids.push(row.job);
        received(ids);
      } catch(error) {
        if(error.status>=400 && error.status<500) row.uncertain=false;
        save();
        throw Error(t.file.name+' · '+(row.uncertain?'接收结果待核对，请保持原参数重试。':error.message)+' 已接收的文件将跳过。');
      }
      save();
    }
    finish();
    return todo.length;
  }
  return {status,send,restore,hasTrial:file=>Boolean(find(file,true)),
    original:file=>find(file)?.printer,
    forget(files,trial=false){
      for(const file of files){
        const row=find(file,trial);
        if(row)delete receipts[JSON.stringify([row.group,row.identity])];
        if(!trial)groups.set(file,null);
      }
      save();
    }};
}
