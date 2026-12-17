import {core,area,result,input} from './core.js';
import {planPrint,mediaRule,documentSettings} from './planning.js';

export function matchingForm(forms,width,height){
  return mediaRule({kind:'match',forms,width,height})??undefined;
}
export function sheetPages(item,nup){
  if(!item)return [];
  return planPrint({kind:'groups',item:documentSettings(item),nup});
}

export function cell(paper,nup,i){
  area(paper);
  const [left,top,printable_width,printable_height]=result(core.slot(nup,i));
  return {...paper,left,top,printable_width,printable_height};
}

export function trimBounds(rgba,width,height){
  input(rgba);
  const n=core.trim(width,height);
  if(!n)return;
  const [x,y,w,h]=result(n);
  return {x,y,w,h};
}

const trimmed=new WeakMap();
export function trimPage(content) {
  if(trimmed.has(content)) return trimmed.get(content);
  const {bitmap}=content;
  const stage=document.createElement('canvas');
  const factor=Math.min(1,Math.sqrt(9000000/(bitmap.width*bitmap.height)));
  const w=stage.width=Math.max(1,Math.floor(bitmap.width*factor));
  const h=stage.height=Math.max(1,Math.floor(bitmap.height*factor));
  const ctx=stage.getContext('2d',{willReadFrequently:true});
  ctx.drawImage(bitmap,0,0,w,h);
  const box=trimBounds(ctx.getImageData(0,0,w,h).data,w,h);
  if(!box) return content;
  const crop=document.createElement('canvas');
  crop.width=box.w;crop.height=box.h;
  crop.getContext('2d').drawImage(stage,-box.x,-box.y);
  const page={bitmap:crop,width:content.width*box.w/w,height:content.height*box.h/h};
  trimmed.set(content,page);
  return page;
}

export function thumbnail(content) {
  const image=document.createElement('canvas');
  const ratio=96/Math.max(content.width,content.height);
  image.width=Math.max(1,Math.round(content.width*ratio));
  image.height=Math.max(1,Math.round(content.height*ratio));
  image.getContext('2d').drawImage(content.bitmap,0,0,image.width,image.height);
  return image.toDataURL();
}
