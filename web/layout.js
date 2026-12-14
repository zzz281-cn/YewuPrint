import { pageNumbers } from './print-state.js';

export function matchingForm(forms, width, height) {
  const distance = (a,b) => Math.max(Math.abs(a-width), Math.abs(b-height));
  const candidates = forms.filter(form => form.id !== 'custom').flatMap(form => [
    {id:form.id, direction:'portrait', distance:distance(form.width,form.height)},
    {id:form.id, direction:'landscape', distance:distance(form.height,form.width)}
  ]);
  return candidates.filter(c=>c.distance<=2)
    .sort((a,b)=>a.distance-b.distance || Number(a.id==='default')-Number(b.id==='default'))[0];
}

export function sheetPages(item,nup) {
  if (!item) return [];
  const selected=pageNumbers(item.range,item.pages);
  const pages=selected.length ? selected : Array.from({length:item.pages},(_,i)=>i+1);
  const sides=[];
  for (let i=0;i<pages.length;i+=nup) sides.push(pages.slice(i,i+nup));
  return sides;
}

export function cell(area,nup,i) {
  const {left=0,top=0,printable_width:w=area.width,printable_height:h=area.height}=area;
  const cols=nup===4 || (nup===2 && w>h) ? 2:1;
  const rows=nup/cols;
  return {...area,left:left+(i%cols)*w/cols,top:top+Math.floor(i/cols)*h/rows,
    printable_width:w/cols,printable_height:h/rows};
}

export function trimBounds(rgba,width,height) {
  let x0=width,y0=height,x1=0,y1=0;
  for(let y=0,p=0;y<height;y++) for(let x=0;x<width;x++,p+=4) {
    if(rgba[p+3]>16 && Math.min(rgba[p],rgba[p+1],rgba[p+2])<246) {
      x0=Math.min(x0,x);x1=Math.max(x1,x+1);y0=Math.min(y0,y);y1=Math.max(y1,y+1);
    }
  }
  if(x1<=x0||y1<=y0) return;
  const pad=Math.ceil(Math.min(width,height)/100);
  const x=Math.max(0,x0-pad),y=Math.max(0,y0-pad);
  return {x,y,w:Math.min(width,x1+pad)-x,h:Math.min(height,y1+pad)-y};
}

const trimmed=new WeakMap();
export function trimPage(content) {
  if(trimmed.has(content)) return trimmed.get(content);
  const {bitmap}=content;
  const stage=document.createElement('canvas');
  const factor=Math.min(1,2400/Math.max(bitmap.width,bitmap.height));
  const w=stage.width=Math.max(1,Math.round(bitmap.width*factor));
  const h=stage.height=Math.max(1,Math.round(bitmap.height*factor));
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
