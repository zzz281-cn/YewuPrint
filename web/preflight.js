import {cell} from './layout.js';
import {placement} from './print-state.js';
import {excess} from './planning.js';

const mm = n => Number(n.toFixed(1));
export const sizeText = p => mm(p.width)+' × '+mm(p.height)+' mm';
export const edgeText = edges => edges.map((v,i)=>v?['左','上','右','下'][i]+v:'').filter(Boolean).join('、')+' mm';

export function inspectPage(content,paper,options,slot=0,isPdf=true){
  const area=cell(paper,options.nup,slot);
  const rotate=options.auto_rotate && (content.width-content.height)*(area.printable_width-area.printable_height)<0;
  const rotation=options.rotation+(rotate?90:0);
  const {width:w,height:h}=content;
  const [width,height]=rotation%180?[h,w]:[w,h];
  const box=placement(area,width,height,options.scaling,options.offset_x,options.offset_y);
  const edges=excess(area,box,width,height);
  // Images have no reliable physical size. Trim and N-up intentionally change page geometry.
  const mismatch=isPdf && !options.trim && options.nup===1 &&
    Math.max(Math.abs(width-paper.width),Math.abs(height-paper.height))>2;
  return {rotation,box,edges,mismatch};
}

export async function checkFiles(files,paper,options,open,progress){
  const issues=[];
  let clipped=false;
  for(const [index,{file,crop,pages}] of files.entries()){
    const doc=await open(file);
    try {
      const selected=pages.length?pages:Array.from({length:doc.pages},(_,i)=>i+1);
      for(const [i,n] of selected.entries()){
        progress(n,index,files.length);
        const content=await doc.dimensions(n,crop,options.trim);
        const result=inspectPage(content,paper,options,i%options.nup,doc.pdf);
        const spill=result.edges.some(Boolean);
        if(!spill && !result.mismatch)continue;
        clipped ||= spill;
        const reason=[result.mismatch?'原稿 '+sizeText(content):'',spill?'超出可打印区 '+edgeText(result.edges):''].filter(Boolean);
        issues.push(file.name+' · 第 '+n+' 页\n'+reason.join('，'));
      }
    } finally {await doc.dispose();}
  }
  return {issues,clipped};
}
