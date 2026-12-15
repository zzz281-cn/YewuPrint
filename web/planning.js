import {core,area,result,run} from './core.js';

export const planPrint=data=>run('planning',data);
export const mediaRule=data=>run('media',data);
export const presetRule=data=>run('presets',data);
// Don't serialize the File, its thumbnail or any canvas when computing a plan.
export const documentSettings=({file,pages,range,copies,crop})=>({name:file?.name,pages,range,copies,crop});

export function estimate(items,copies,nup,duplex,skip=()=>false){
  const entries=items.map(item=>({...documentSettings(item),skip:Boolean(skip(item))}));
  return planPrint({kind:'estimate',items:entries,copies,nup,duplex});
}
export const changeNotice=(previous,selected)=>mediaRule({kind:'change',previous,selected});
export function excess(paper,box,w,h){
  area(paper);
  return result(core.overflow(w,h,box.scale,box.cx,box.cy));
}
export function presetIssue(item,forms,color,duplex){
  // Some older label presets stored numeric dimensions and only a custom ID.
  const fields=Object.fromEntries(Object.entries(item).map(([k,v])=>[k,String(v)]));
  const media=forms.map(p=>p.id==='custom'?{width:100,height:30,...p}:p);
  return presetRule({kind:'issue',device:{forms:media,color,duplex},item:fields});
}
