import {test} from 'node:test';
import assert from 'node:assert/strict';
import {rectifyPixels,fullPage} from './geometry.js';
import {pageNumbers,placement} from './print-state.js';
import {presetIssue} from './planning.js';
import {trimBounds} from './layout.js';
import {Worker} from 'node:worker_threads';
import {once} from 'node:events';

test('WASM handles growth, empty selections and the Q5 limits',()=>{
  const data=new Uint8ClampedArray(1000*800*4).fill(255);
  data[0]=0;
  assert.deepEqual(trimBounds(data,1000,800),{x:0,y:0,w:9,h:9});
  assert.deepEqual(pageNumbers('',4),[]);
  assert.deepEqual(pageNumbers('200，3-5,4',200),[3,4,5,200]);
  const check=width=>presetIssue({media:'custom',width,height:30},[{id:'custom'}],false,false);
  assert.ok(check(19.99));assert.equal(check(20),'');assert.ok(check(105));
  assert.equal(placement({width:80,height:40},40,20,'fit',0,0).scale,2);
});

test('worker performs an opaque identity warp and rejects crossed edges',async()=>{
  const module=new URL('./photo-worker.js',import.meta.url);
  const code="import {parentPort} from 'node:worker_threads';"+
    "globalThis.self={postMessage:(msg,transfer)=>parentPort.postMessage(msg,transfer)};"+
    "await import("+JSON.stringify(module.href)+");parentPort.on('message',data=>self.onmessage({data}));";
  const worker=new Worker(new URL('data:text/javascript,'+encodeURIComponent(code)));
  try{
    const pixels={width:4,height:4,data:Uint8ClampedArray.from({length:64},(_,i)=>i%4===3?255:i)};
    const q=fullPage();
    const send=async quad=>{
      const received=once(worker,'message');
      worker.postMessage({pixels,quad});
      return (await received)[0];
    };
    assert.deepEqual(await send(q),pixels);
    assert.match((await send([q[0],q[2],q[1],q[3]])).error,/四角/);
    const small=rectifyPixels(pixels,[[0,0],[2/3,0],[2/3,2/3],[0,2/3]]);
    assert.deepEqual([small.width,small.height],[3,3]);
    assert.deepEqual([...small.data.slice(-4)],[40,41,42,255]);
  }finally{await worker.terminate();}
});

test('workbench handles saved labels, printer capabilities and trial dispatch together',async()=>{
  const {mediaRule,planPrint,presetRule}=await import('./planning.js');
  const caps={width:100,height:30,manual_gap:true,papers:[],default_paper:0};
  const {forms,label}=mediaRule({kind:'model',caps,name:'Q5',office:false});
  const ui={mode:'auto',orientation:'portrait',media:'custom',width:'60',height:'40',rotation:'90',gap:'2',x:'0',y:'0'};
  const device={forms,color:false,duplex:false};
  const {items}=presetRule({kind:'save',item:{...ui,name:'货架'},saved:[],template:true});
  const saved=presetRule({kind:'restore',device,item:items[0]});
  assert.equal(saved.fields.width,'60');
  const paper=mediaRule({kind:'select',label,landscape:false,media:forms[0],width:+ui.width,height:+ui.height});
  const request={ui,printer:'Q5',geometry:{rotation:90,scaling:'fit',nup:1},gap:2,paper,
    items:[{name:'labels.pdf',range:'2,4',pages:6,copies:8}],current:0,copies:2,trial:true,only:false,pageSelection:true};
  const {documents,settings}=planPrint({kind:'submit',request});
  assert.equal(settings.copies,1);
  assert.equal(settings.options.width,60);
  assert.equal(settings.options.rotation,90);
  assert.deepEqual(documents[0].pages,[2]);
});

test('Q5 preview preserves a thin black rule and skips transparent ink',async()=>{
  const {core,input,args}=await import('./core.js');
  const rgba=new Uint8Array(32).fill(255);
  rgba.fill(0,0,3);rgba.fill(0,16,20);
  input(rgba);args([0,0,2,1]);
  assert.equal(core.label_dots(8,1,2,1),1);
  assert.equal(new Uint8Array(core.memory.buffer,core.output(),1)[0],0x7f);
});
