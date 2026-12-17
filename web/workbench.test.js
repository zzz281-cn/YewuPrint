import {test} from 'node:test';
import assert from 'node:assert/strict';
import {checkFiles,inspectPage} from './preflight.js';
import {batchSender} from './batch.js';
import {chooseQueue} from './print-state.js';
import {completed} from './preferences.js';

const label={width:100,height:30};
const a4={width:210,height:297};
const opts={scaling:'fit',rotation:0,offset_x:0,offset_y:0,nup:1};

test('always start without a printer, even if only one is available',()=>{
  const boot={driver_layout:true,queues:[{name:'A'},{name:'B'}]};
  assert.equal(chooseQueue({queues:[{name:'B'}]},null,true),null);
  assert.equal(chooseQueue({...boot,default:'A'},null,true,'B'),null);
  assert.equal(chooseQueue(boot,null,true,'gone'),null);
  assert.equal(chooseQueue(boot,'gone',false,'B'),null);
});
test('check the label in printable coordinates excluding its gap',()=>{
  assert.deepEqual(inspectPage(label,label,{...opts,offset_y:5}).edges,[0,0,0,5]);
  assert.deepEqual(inspectPage(label,label,{...opts,offset_x:-0.5}).edges,[0.5,0,0,0]);
  assert.deepEqual(inspectPage(label,label,opts).edges,[0,0,0,0]);
  assert.equal(inspectPage({width:30,height:100},label,{...opts,rotation:90}).mismatch,false);
});
test('paper mismatch accounts for rotation, page precision, intentional imposition and unknown photo size',()=>{
  assert.equal(inspectPage({width:209.9,height:297.2},a4,opts).mismatch,false);
  assert.equal(inspectPage({width:297,height:210},a4,{...opts,auto_rotate:true}).mismatch,false);
  assert.equal(inspectPage(a4,label,opts).mismatch,true);
  assert.equal(inspectPage(a4,label,opts,0,false).mismatch,false);
  assert.equal(inspectPage(a4,label,{...opts,nup:2}).mismatch,false);
  assert.equal(inspectPage(a4,label,{...opts,trim:true}).mismatch,false);
});
test('actual size respects unprintable hardware margins',()=>{
  const paper={...a4,left:2,top:3,printable_width:205,printable_height:289};
  assert.deepEqual(inspectPage(a4,paper,{...opts,scaling:'actual'}).edges,[2,3,3,5]);
  assert.deepEqual(inspectPage(a4,paper,opts).edges,[0,0,0,0]);
});
test('preflight checks the selected pages of each document including unpreviewed pages',async()=>{
  const visited=[],closed=[];
  const files=[{file:{name:'A'},pages:[2]},{file:{name:'B'},pages:[]}];
  const result=await checkFiles(files,a4,{...opts,scaling:'actual'},async file=>({
    pdf:true,pages:3,dimensions:async n=>{visited.push(file.name+n);return n===3?{width:330,height:400}:a4;},
    dispose:()=>closed.push(file.name)
  }),()=>{});
  assert.deepEqual(visited,['A2','B1','B2','B3']);
  assert.deepEqual(closed,['A','B']);
  assert.equal(result.issues.length,1);
  assert.match(result.issues[0],/B · 第 3 页/);
});
test('a failed page is released and does not silently pass the check',async()=>{
  let closed=false;
  await assert.rejects(checkFiles([{file:{},pages:[1]}],a4,opts,async()=>({
    dimensions:async()=>{throw Error('bad');},dispose:()=>{closed=true;}
  }),()=>{}),/bad/);
  assert.equal(closed,true);
});
test('canceling preflight sends nothing and leaves no pending receipt',async()=>{
  let posts=0;
  globalThis.sessionStorage={getItem:()=>null,setItem:()=>assert.fail('unexpected write')};
  const sender=batchSender({api:()=>posts++,requestId:()=>1,preflight:async()=>false});
  const file=new File(['test'],'one.png');
  await sender.send([{file,pages:[]}],{printer:'A',copies:1,options:opts});
  assert.equal(posts,0);
  assert.equal(sender.status(file),'');
});
test('only watched jobs generate terminal notices, including uncertain delivery',()=>{
  const items=['queued','held','receiving','delivering','handed_off','failed','uncertain','canceled','failed'].map((status,id)=>({status,id}));
  assert.deepEqual(completed(new Set([0,1,2,3,4,5,6,7]),items).map(j=>j.id),[4,5,6,7]);
});

test('different paper size alone does not interrupt fit printing',async()=>{
  const result=await checkFiles([{file:{name:'small'},pages:[1]}],a4,opts,async()=>({
    pdf:true,dimensions:async()=>label,dispose(){}
  }),()=>{});
  assert.deepEqual(result.issues,[]);
});
