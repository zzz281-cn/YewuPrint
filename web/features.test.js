import {test} from 'node:test';
import assert from 'node:assert/strict';
import {batchSender,identify} from './batch.js';
import {sheetPages} from './layout.js';
import {fullPage,validQuad,paperCorners,projection} from './geometry.js';
import {diagnose,totals,csvValue} from './reports.js';

function fixture(status) {
  const storage=new Map(),sent=[];
  globalThis.confirm=()=>true;
  globalThis.sessionStorage={setItem:(k,v)=>storage.set(k,v),getItem:k=>storage.get(k)};
  const files=['A','B','C'].map((name,i)=>({file:new File(['x'],name,{lastModified:7}),pages:[i+1],crop:[0,0,.9,.9]}));
  let seq=0;
  const sender=()=>batchSender({requestId:()=>String(++seq),progress:()=>{},api:async(_,req)=>{
    if(!req)return [];
    const info=JSON.parse(req.body.get('settings'));
    sent.push([req.body.get('file').name,info]);
    if(sent.length===2||info.options.trial)throw Object.assign(Error('busy'),{status});
    return {id:info.request_id};
  }});
  return {sender,sent,files,settings:{printer:'Office',copies:3,options:{nup:2,trim:true},ui:{media:'9'}}};
}

test('recover even unsent items, including order, range, crop, settings and retry ID',async()=>{
  const {files,sender,sent,settings}=fixture(429);
  await assert.rejects(sender().send(files,settings));
  const items=files.map(({file})=>({file:new File(['x'],file.name,{lastModified:8})})).reverse();
  await Promise.all(items.map(i=>identify(i.file)));
  const next=sender(),row=next.restore(items);
  assert.deepEqual([row.printer,row.copies,row.options.nup,row.options.trim,row.ui.media],['Office',3,2,true,'9']);
  assert.deepEqual(items.map(i=>[i.file.name,i.range,i.crop]),files.map(i=>[i.file.name,String(i.pages[0]),i.crop]));
  await next.send(items.map(i=>({...i,pages:[Number(i.range)]})),settings);
  assert.deepEqual(sent.map(i=>i[0]),['A','B','B','C']);
  assert.deepEqual(sent[1][1],sent[2][1]);
});
test('matching metadata cannot transfer an accepted receipt to different content',async()=>{
  const {files,sender,settings}=fixture(429);
  await assert.rejects(sender().send(files,settings));
  const other=new File(['y'],'A',{lastModified:7});
  await identify(other);
  assert.equal(sender().status(files[0].file),'已接收');
  assert.equal(sender().status(other),'');
});
test('clearing an uncertain trial leaves regular receipts intact',async()=>{
  const {files,sender,settings}=fixture(503);
  const trial={...settings,options:{trial:true}};
  const job=sender();
  await assert.rejects(job.send(files,settings));
  assert.equal(job.status(files[1].file),'待核对');
  const row=files[1];
  await assert.rejects(job.send([row],trial));
  assert.equal(job.hasTrial(row.file),true);
  job.forget([row.file],true);
  assert.equal(job.hasTrial(row.file),false);
  assert.equal(job.status(row.file),'待核对');
});
test('n-up sides only contain selected pages including short last sides',()=>{
  assert.deepEqual(sheetPages({range:'2-3',pages:3},2),[[2,3]]);
  assert.deepEqual(sheetPages({range:'1,3,5,7,9',pages:9},4),[[1,3,5,7],[9]]);
});
test('document detection rejects a blank frame and locates a bright rectangle',()=>{
  const data=new Uint8Array(101*101*4);
  assert.equal(paperCorners(data,101,101),null);
  for(let y=10;y<=90;y++)data.fill(255,(y*101+20)*4,(y*101+81)*4);
  assert.deepEqual(paperCorners(data,101,101),[[.2,.1],[.8,.1],[.8,.9],[.2,.9]]);
});
test('perspective transform maps four corners and rejects crossed edges',()=>{
  const q=[[.2,.1],[.8,.2],[.9,.8],[.1,.9]];
  assert.ok(validQuad(q));
  assert.ok(!validQuad([q[0],q[2],q[1],q[3]]));
  const [a,b,c,d,e,f,g,h]=projection(q);
  fullPage().forEach(([x,y],i)=>{
    const z=g*x+h*y+1;
    assert.ok(Math.abs((a*x+b*y+c)/z-q[i][0])<1e-7);
    assert.ok(Math.abs((d*x+e*y+f)/z-q[i][1])<1e-7);
  });
});
test('only handed-off jobs contribute to paper estimates, including older jobs without usage',()=>{
  const usage={pages:8,sheets:2};
  const jobs=[{status:'failed',usage},{status:'handed_off',usage},{status:'handed_off'},{status:'queued',usage}];
  assert.deepEqual(totals(jobs),{jobs:4,handed:2,issues:1,pages:8,sheets:2,missing:1});
  assert.match(diagnose('设备卡纸'),/清除卡纸/);
  assert.ok(csvValue('  =1').startsWith('"\''));
});

test('parallel file hashing is compatible with SHA-256 across chunk boundaries',async()=>{
  const {createHash}=await import('node:crypto');
  const data=new Uint8Array(1048583).fill(42);
  const file=new File([data],'one');
  const hash=createHash('sha256').update(data).digest('hex');
  const values=await Promise.all([identify(file),identify(new File(['abc'],'two')),identify(file)]);
  assert.deepEqual(values,[hash,'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',hash]);
});
