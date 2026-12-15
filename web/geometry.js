import {core,input,args,result} from './core.js';
export const fullPage=()=>[[0,0],[1,0],[1,1],[0,1]];
export const distance=(a,b)=>Math.hypot(a[0]-b[0],a[1]-b[1]);
export function validQuad(q){
  if(!Array.isArray(q)||q.length!==4||q.some(p=>p.length!==2))return false;
  args(q.flat());
  return Boolean(core.valid());
}
export function paperCorners(pixels,w,h){
  input(pixels);
  const n=core.detect(w,h);
  if(!n)return null;
  const points=result(n);
  return Array.from({length:4},(_,i)=>points.slice(i*2,i*2+2));
}
export function projection(q){
  args(q.flat());
  return result(core.projection());
}
export function rectifyPixels({data,width,height},q){
  if(!validQuad(q))throw Error('请调整四角，避免交叉或重叠。');
  input(data);
  const ptr=core.rectify(width,height);
  if(!ptr)throw Error('图片或裁剪范围无效，请重新选择。');
  const [w,h]=result(2);
  return {width:w,height:h,data:new Uint8ClampedArray(core.memory.buffer,ptr,w*h*4).slice()};
}
