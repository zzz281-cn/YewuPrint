import {core,area,result,input,run} from './core.js';
// A disappeared queue must never silently redirect an open document.
export function chooseQueue(boot, previous, initial, remembered) {
  return run('media',{kind:'choose',boot,previous,initial:Boolean(initial),remembered});
}

export function placement(paper,w,h,mode,x=0,y=0){
  area(paper);
  const [scale,cx,cy,clipped]=result(core.place(w,h,mode==='actual'?1:mode==='fill'?2:0,x,y));
  return {scale,cx,cy,cropped:Boolean(clipped)};
}

export function pageNumbers(range,total){
  input(new TextEncoder().encode(range));
  const n=core.selection(total);
  if(n<0)throw Error('请输入 1 到 '+total+' 之间的页码，例如 1,3-5');
  return result(n);
}
