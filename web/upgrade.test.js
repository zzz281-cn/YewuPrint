import {test} from 'node:test';
import assert from 'node:assert/strict';
import {matchingForm,sheetPages,cell,trimBounds} from './layout.js';
import {batchSender} from './batch.js';

test('recognize rotated A4 within 2 mm without substituting unrelated media',()=>{
  const paper=[{id:'9',width:210,height:297}];
  assert.equal(matchingForm(paper,296,210).direction,'landscape');
  assert.equal(matchingForm(paper,216,279),undefined);
});

test('impose only selected pages and use the printable rectangle',()=>{
  assert.deepEqual(sheetPages({range:'1,3,5-7',pages:9},4),[[1,3,5,6],[7]]);
  const area=cell({width:210,height:297,left:3,top:2,printable_width:204,printable_height:292},4,3);
  assert.deepEqual([area.left,area.top,area.printable_width,area.printable_height],[105,148,102,146]);
});

test('trim retains padding and skips transparent or blank pages',()=>{
  const px=new Uint8ClampedArray(400).fill(255);
  assert.equal(trimBounds(px,10,10),undefined);
  px[220]=0;
  assert.deepEqual(trimBounds(px,10,10),{x:4,y:4,w:3,h:3});
  px[223]=0;
  assert.equal(trimBounds(px,10,10),undefined);
});

function mock(){
  globalThis.confirm=()=>true;
  const storage=new Map();
  globalThis.sessionStorage={setItem:(k,v)=>storage.set(k,v),getItem:k=>storage.get(k)};
  const files=['A','B'].map(name=>({file:new File(['raw'],name,{lastModified:1}),pages:[]}));
  const sent=[];
  let i=0;
  const factory=()=>batchSender({progress:()=>{},requestId:()=>String(++i),api:async(path,req)=>{
    if(!req)return [];
    sent.push([req.body.get('file').name,JSON.parse(req.body.get('settings'))]);
    if(sent.length===2)throw Object.assign(Error('busy'),{status:429});
  }});
  return {factory,files,sent};
}
test('reordering, changing copies and refreshing keep accepted receipts',async()=>{
  const {factory,files,sent}=mock();
  await assert.rejects(factory().send(files,{copies:1,options:{}}));
  await factory().send(files.reverse(),{copies:2,options:{}});
  assert.deepEqual(sent.map(([name,j])=>[name,j.copies]),[['A',1],['B',1],['B',2]]);
});
test('retrying just one failed item preserves its request id',async()=>{
  const {factory,files,sent}=mock();
  const settings={copies:1,options:{}};
  await assert.rejects(factory().send(files,settings));
  await factory().send([files[1]],settings);
  assert.equal(sent[1][1].request_id,sent[2][1].request_id);
});
