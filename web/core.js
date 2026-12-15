import {getModule} from './wasm-module.js';
// Same Rust module in Node tests, Vite and module workers.
const url=new URL('./print_core.wasm',import.meta.url);
async function load(){
  if(url.protocol==='file:'){
    const fs='node:fs/promises';
    return (await import(/* @vite-ignore */ fs)).readFile(url);
  }
  const response=await fetch(url);
  if(!response.ok)throw Error('无法加载打印排版模块，请刷新工作台。');
  return response.arrayBuffer();
}
export const compiled=getModule(load);
const instance=await compiled.then(module=>WebAssembly.instantiate(module)).catch(error=>{
  if(typeof document!=='undefined'){
    const notice=document.createElement('p');
    notice.textContent='排版模块加载失败，请刷新网页或检查是否已完整安装页坞打印。';
    notice.setAttribute('role','alert');
    document.body.replaceChildren(notice);
  }
  throw error;
});
export const core=instance.exports;
const numbers=()=>new Float64Array(core.memory.buffer,core.numbers(),200);
export function args(values){numbers().set(values);}
export function area({width,height,left=0,top=0,printable_width=width,printable_height=height}){
  args([width,height,left,top,printable_width,printable_height]);
}
export function result(length){
  if(length<0)throw Error('纸张尺寸或可打印范围无效。');
  return Array.from(numbers().subarray(0,length));
}
export function input(data){
  const ptr=core.reserve(data.byteLength);
  if(!ptr)throw Error('处理内容过大，请缩小后重试。');
  new Uint8Array(core.memory.buffer,ptr,data.byteLength).set(data);
}

const encoder=new TextEncoder(),decoder=new TextDecoder();
export function run(op,data){
  input(encoder.encode(JSON.stringify({op,data})));
  const size=core.run_json();
  const raw=new Uint8Array(core.memory.buffer,core.output(),size);
  const response=JSON.parse(decoder.decode(raw));
  if(response.error)throw Error(response.error);
  return response.value;
}
