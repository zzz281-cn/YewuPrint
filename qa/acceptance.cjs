// Read-only Windows compatibility run. No print, create-job, send-document,
// service registration, printer discovery or calibration operations.
const fs=require('node:fs'),path=require('node:path'),net=require('node:net');
const {spawn,execFileSync}=require('node:child_process');
const {setTimeout:wait}=require('node:timers/promises');
const assert=require('node:assert/strict');
const pack=path.resolve(process.argv[2]||'release/windows');
const version=fs.readFileSync(path.join(pack,'web/index.html'),'utf8').match(/yewu-(\d+\.\d+\.\d+)"/)[1];
const exe=path.join(pack,'print-hub.exe');
fs.mkdirSync('target',{recursive:true});
const root=fs.mkdtempSync(path.resolve('target/acceptance-'));
const log=event=>fs.appendFileSync(path.join(root,'events.jsonl'),JSON.stringify({at:new Date().toISOString(),...event})+'\n');
const results={version,started:new Date().toISOString(),queues:[],samples:[],failures:[]};
const save=()=>fs.writeFileSync(path.join(root,'result.json'),JSON.stringify(results,null,2));
let base,child,cookie;
const timer=()=>performance.now();
const elapsed=t=>Math.round((timer()-t)*10)/10;
async function start(){
  const s=net.createServer();
  await new Promise(resolve=>s.listen(0,'127.0.0.1',resolve));
  const addr='127.0.0.1:'+s.address().port;
  await new Promise(resolve=>s.close(resolve));
  fs.writeFileSync(path.join(root,'listen.txt'),addr);
  fs.cpSync(path.join(pack,'web'),path.join(root,'web'),{recursive:true});
  base='http://'+addr;
  child=spawn(exe,['serve',root],{windowsHide:true,stdio:['ignore','ignore','pipe']});
  child.stderr.on('data',b=>log({stderr:String(b)}));
  for(let i=0;i<60;i++){
    if(child.exitCode!==null)throw Error('test service exited');
    try{
      const response=await fetch(base+'/api/bootstrap',{signal:AbortSignal.timeout(3000)});
      const boot=await response.json();
      assert.equal(boot.version,version);
      assert.equal(boot.lan_enabled,false);
      cookie=response.headers.get('set-cookie').split(';')[0];
      return boot;
    }catch(e){if(i===59)throw e;await wait(100);}
  }
}
function attr(tag,name,value){
  const k=Buffer.from(name),v=Buffer.from(value);
  const b=Buffer.alloc(5+k.length+v.length);
  b[0]=tag;b.writeUInt16BE(k.length,1);k.copy(b,3);
  b.writeUInt16BE(v.length,3+k.length);v.copy(b,5+k.length);
  return b;
}
function ipp(kind,uri){
  // 11 = Get-Printer-Attributes, 4 = Validate-Job. End of attributes,
  // no file content. Keep the operation codes fixed.
  const bytes=[Buffer.from([1,1,0,kind==='attributes'?11:4,0,0,0,7,1]),
    attr(71,'attributes-charset','utf-8'),attr(72,'attributes-natural-language','zh-cn'),
    attr(69,'printer-uri',uri)];
  if(kind!=='attributes')bytes.push(attr(73,'document-format',kind==='bad'?'text/html':'application/pdf'));
  if(kind==='copies')bytes.push(Buffer.from([2]),attr(33,'copies',[0,0,0,100]));
  if(kind==='duplex')bytes.push(Buffer.from([2]),attr(68,'sides','two-sided-long-edge'));
  return Buffer.concat([...bytes,Buffer.from([3])]);
}
async function request(label,url,kind=null,expected=0){
  const t=timer();
  const r=await fetch(base+url,{signal:AbortSignal.timeout(185000),headers:kind?{'Content-Type':'application/ipp'}:{Cookie:cookie},
    ...(kind?{method:'POST',body:ipp(kind,base.replace('http:','ipp:')+url)}:{})});
  const bytes=Buffer.from(await r.arrayBuffer());
  const code=kind&&r.ok?bytes.readUInt16BE(2):null;
  const ms=elapsed(t);
  log({label,status:r.status,code,ms});
  if(r.status===503||code===0x507)return {busy:true,ms};
  assert.equal(r.status,200,label+' HTTP '+r.status+' '+bytes.toString().slice(0,150));
  if(kind){
    assert.equal(code,expected,label+' IPP status '+code);
    assert.equal(bytes.readUInt32BE(4),7);
    if(kind==='attributes'){
      const field=Buffer.from('printer-is-accepting-jobs');
      const pos=bytes.indexOf(field);
      assert(pos>=0);
      const queue=results.queues.find(q=>q.name+' IPP attributes'===label);
      assert(queue);
      const accepting=bytes[pos+field.length+2];
      assert.equal(accepting,Number(!queue.offline));
      queue.accepting=Boolean(accepting);
      for(const k of ['printer-name','document-format-supported','application/pdf'])assert(bytes.includes(k),k);
    }
    return {code,ms};
  }
  const data=JSON.parse(bytes);
  if(url==='/api/jobs')assert.equal(data.length,0);
  if(url==='/api/bootstrap')assert.equal(data.version,version);
  return {data,ms};
}
async function read(label,...args){
  const t=timer();
  for(let n=0;;n++){
    const result=await request(label,...args);
    if(!result.busy)return {...result,retries:n,total:elapsed(t)};
    if(elapsed(t)>185000)throw Error(label+' driver timeout');
    await wait(3000);
  }
}
function sample(){
  const ps='$p=Get-Process -Id '+child.pid+'; @($p.PrivateMemorySize64,$p.WorkingSet64,$p.HandleCount,$p.Threads.Count,$p.CPU)|ConvertTo-Json -Compress';
  const [privateBytes,workingSet,handles,threads,cpu]=JSON.parse(execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-Command',ps],{windowsHide:true,encoding:'utf8'}));
  results.samples.push({time:new Date().toISOString(),privateBytes,workingSet,handles,threads,cpu});
  save();
}
async function inspect(q){
  const id=encodeURIComponent(q.name),api='/api/printers/'+id;
  const url='/printers/'+id;
  const cap=await read(q.name+' caps',api);
  const {papers,port,...summary}=cap.data;
  Object.assign(q,{...summary,forms:papers.length,port:port.startsWith('USB')?port:port.startsWith('WSD')?'WSD':'network',
    coldMs:cap.total,retries:cap.retries,layouts:{},ipp:{}});
  const a4=papers.find(p=>p.id===9);
  if(a4){
    for(const landscape of [false,true]){
      const name=landscape?'A4-landscape':'A4-portrait';
      const res=await read(q.name+' '+name,api+'/layout?paper=9&landscape='+landscape);
      q.layouts[name]=res;
      const p=res.data;
      assert.ok(p.printable_width>0&&p.printable_height>0);
      assert.ok(Math.abs(p.width-(landscape?297:210))<1&&Math.abs(p.height-(landscape?210:297))<1);
    }
  }else{
    q.layouts.default=await read(q.name+' default',api+'/layout');
  }
  for(const [kind,expected] of [['attributes',0],['pdf',q.offline?0x506:0],['copies',0x40b],['bad',0x40a],['duplex',q.duplex?0:0x40b]]){
    q.ipp[kind]=await read(q.name+' IPP '+kind,url,kind,expected);
  }
  q.checked=true;
  save();
}
async function burst(){
  const boot=await start();
  assert.equal((await read('before','/api/jobs')).data.length,0);
  const names=boot.queues.map(q=>q.name).filter(name=>/HPRT Q5|L3250 Series\(网络\)/.test(name));
  assert.equal(names.length,2,'burst requires the two tested queues');
  const paths=['/api/bootstrap','/api/jobs',...names.map(n=>'/api/printers/'+encodeURIComponent(n))];
  for(const url of paths)await read('warm',url);
  sample();
  const samples=[],begin=timer();
  for(let cycle=0;cycle<4;cycle++){
    await Promise.all(Array.from({length:8},async(_,client)=>{
      for(let i=0;i<32;i++){
        const url=paths[(i+client)%paths.length];
        try{
          const result=await request('burst '+url,url);
          samples.push(result.ms);
          if(result.busy){results.busy=(results.busy||0)+1;await read('retry '+url,url);}
        }catch(e){results.failures.push({url,error:e.message})}
      }
    }));
    sample();
  }
  samples.sort((a,b)=>a-b);
  results.burst={ms:elapsed(begin),clients:8,total:samples.length,p50:samples[Math.floor(samples.length*.5)],
    p95:samples[Math.floor(samples.length*.95)],max:samples.at(-1),jobs:(await read('after','/api/jobs')).data.length};
  console.log(results.burst,'busy',results.busy||0,'errors',results.failures.length);
  if(results.failures.length)process.exitCode=1;
  await wait(15000);sample();
}
async function main(){
  console.log(root);
  if(process.argv.includes('--burst'))return burst();
  const boot=await start();
  results.queues=boot.queues.map(({name})=>({name}));
  assert(results.queues.length>0);
  console.log('PID',child.pid,results.queues);
  await read('before','/api/jobs');
  sample();
  const errors=(where,e)=>{results.failures.push({where,error:e.message});save()};
  const begin=timer();
  const inspectAll=Promise.all(results.queues.map(q=>inspect(q).catch(e=>errors(q.name,e))));
  let n=0;
  const latency=[];
  while(elapsed(begin)<180000){
    const calls=[['bootstrap','/api/bootstrap'],['jobs','/api/jobs']];
    if(n%3===0)for(const q of results.queues.filter(q=>q.checked)){
      calls.push(['cap '+q.name,'/api/printers/'+encodeURIComponent(q.name)]);
    }
    await Promise.all(calls.map(async args=>{
      try{
        const response=await request('soak '+args[0],args[1]);
        if(response.busy)throw Error('503');
        if(args[0]==='bootstrap')assert.deepEqual(response.data.queues,boot.queues);
        if(args[0].startsWith('cap ')){
          const q=results.queues.find(q=>'cap '+q.name===args[0]);
          assert.equal(response.data.papers.length,q.forms);
          assert.equal(response.data.offline,q.offline);
        }
        latency.push(response.ms);
      }catch(e){errors(args[0],e)}
    }));
    if(++n%10===0)sample();
    await wait(1000);
  }
  await inspectAll;
  const end=await read('after','/api/jobs');
  latency.sort((a,b)=>a-b);
  results.soak={durationMs:elapsed(begin),rounds:n,success:latency.length,p50:latency[Math.floor(latency.length*.5)],p95:latency[Math.floor(latency.length*.95)],max:latency.at(-1),jobs:end.data.length};
  sample();
  console.log(results.soak,results.failures);
  if(results.failures.length)process.exitCode=1;
}
main().catch(e=>{results.failures.push({where:'run',error:String(e)});console.error(e);process.exitCode=1})
  .finally(()=>{if(child&&child.exitCode===null)child.kill();results.finished=new Date().toISOString();save()});
