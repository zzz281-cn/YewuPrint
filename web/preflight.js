import {planPrint} from './planning.js';

const mm = n => Number(n.toFixed(1));
export const sizeText = p => mm(p.width)+' × '+mm(p.height)+' mm';
export const edgeText = edges => edges.map((v,i)=>v?['左','上','右','下'][i]+v:'').filter(Boolean).join('、')+' mm';

export function inspectPage(content,paper,options,slot=0,isPdf=true){
  return planPrint({kind:'inspect',paper,content:[content.width,content.height],options,slot,pdf:isPdf});
}

export async function checkFiles(files,paper,options,open,progress){
  const issues=[];
  let clipped=false;
  for(const [index,{file,crop,page_crops,pages}] of files.entries()){
    const doc=await open(file);
    try {
      const selected=pages.length?pages:Array.from({length:doc.pages},(_,i)=>i+1);
      for(const [i,n] of selected.entries()){
        progress(n,index,files.length);
        const content=await doc.dimensions(n,page_crops?.[n]??crop,options.trim);
        const result=inspectPage(content,paper,options,i%options.nup,doc.pdf);
        const spill=result.edges.some(Boolean);
        if(!spill)continue;
        clipped ||= spill;
        const reason=[result.mismatch?'原稿 '+sizeText(content):'',spill?'超出可打印区 '+edgeText(result.edges):''].filter(Boolean);
        issues.push(file.name+' · 第 '+n+' 页\n'+reason.join('，'));
      }
    } finally {await doc.dispose();}
  }
  return {issues,clipped};
}
