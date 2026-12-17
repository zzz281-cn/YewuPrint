import {test} from 'node:test';
import assert from 'node:assert/strict';
import {estimate,excess,presetRule,presetIssue} from './planning.js';
import {placement} from './print-state.js';
import {sheetPages} from './layout.js';
import {batchSender} from './batch.js';

const first={pages:6,range:'2,4-5',copies:2};
const second={pages:1,range:''};
test('one-up navigation uses selected original pages exclusively',()=>{
  assert.deepEqual(sheetPages(first,1),[[2],[4],[5]]);
  assert.deepEqual(sheetPages({...first,range:'2'},1),[[2]]);
});
test('duplex starts each document and each copy on a fresh sheet',()=>{
  assert.deepEqual(estimate([first,second],3,1,true),{pages:9,sides:9,low:7,high:7,skipped:0});
  assert.equal(estimate([first,second],3,1,false).low,9);
});
test('unknown duplex yields bounds and n-up does not combine files',()=>{
  assert.deepEqual(estimate([first,second],3,2,null),{pages:9,sides:7,low:5,high:7,skipped:0});
  assert.deepEqual(estimate([first,second],3,4,null,item=>item===first),{pages:3,sides:3,low:3,high:3,skipped:1});
});
test('left and bottom overflow respect printable margins',()=>{
  const a={width:106,height:64,left:3,top:2,printable_width:100,printable_height:60};
  assert.deepEqual(excess(a,placement(a,100,60,'fit',-7,8),100,60),[7,0,0,8]);
  assert.deepEqual(excess(a,placement(a,100,60,'fit',0,0),100,60),[0,0,0,0]);
});
test('obsolete settings silently leave the current paper intact',()=>{
  const device={forms:[{id:'9',width:210,height:297}],color:false,duplex:false};
  for(const item of [{media:'gone'},{media:'9',invalid:{}}]){
    const result=presetRule({kind:'restore',device,item});
    assert.equal(result.fields,undefined);
    assert.equal(result.warning,undefined);
  }
});
test('preset checks dimensions and duplex availability',()=>{
  const forms=[{id:'9',width:210,height:297}];
  assert.match(presetIssue({media:'9',duplex:'true'},forms,true,false),/双面/);
  assert.match(presetIssue({media:'9',formWidth:'150',formHeight:'230'},forms,true,true),/变为/);
  assert.equal(presetIssue({media:'9'},forms,true,false),'');
});
function setup(){
  const data=new Map(),posts=[];
  let id=0;
  globalThis.confirm=()=>true;
  globalThis.sessionStorage={getItem:k=>data.get(k),setItem:(k,v)=>data.set(k,v)};
  const create=(choice='new')=>batchSender({chooseBatch:async()=>choice,progress(){},requestId:()=>String(++id),api:async(_,req)=>{
    posts.push(JSON.parse(req.body.get('settings')));
    if(posts.length===2)throw Object.assign(Error('busy'),{status:429});
    return {id:String(posts.length)};
  }});
  const files=['A','B'].map(name=>({file:new File([name],name),pages:[1],copies:3}));
  const args={printer:'Office',copies:1,options:{nup:1}};
  return {files,posts,args,create};
}
test('a new destination must never silently skip a file accepted elsewhere',async()=>{
  const {files,posts,args,create}=setup();
  await assert.rejects(create().send(files,args));
  await create('cancel').send([files[0]],{...args,printer:'Q5'});
  assert.equal(posts.length,2);
  await create().send([files[0]],{...args,printer:'Q5'});
  assert.equal(posts[2].printer,'Q5');
  assert.notEqual(posts[2].request_id,posts[0].request_id);
  await create().send(files,args);
  assert.equal(posts.length,4);
  assert.equal(posts[1].request_id,posts[3].request_id);
});
test('per-file copies survive a retry while trials remain one copy',async()=>{
  const {files,posts,args,create}=setup();
  await assert.rejects(create().send(files,args));
  const entries=files.map(({file})=>({file}));
  create().restore(entries,'Office');
  assert.deepEqual(entries.map(i=>i.copies),[3,3]);
  await create().send([files[1]],{...args,options:{trial:true}});
  assert.deepEqual(posts.map(p=>p.copies),[3,3,1]);
});
