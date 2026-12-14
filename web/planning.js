import {pageNumbers} from './print-state.js';

export function estimate(items, copies, nup, duplex, skip=()=>false){
  let pages=0,sides=0,sheets=0,skipped=0;
  for(const item of items){
    if(skip(item)){skipped++;continue;}
    const count=item.copies??copies;
    const selected=pageNumbers(item.range,item.pages).length||item.pages;
    const faces=Math.ceil(selected/nup);
    pages+=selected*count;
    sides+=faces*count;
    sheets+=Math.ceil(faces/2)*count;
  }
  const low=duplex===false?sides:sheets,high=duplex===true?sheets:sides;
  return {pages,sides,low,high,skipped};
}

export function changeNotice(previous,selected){
  if(!previous)return '';
  const mm=p=>[p.width,p.height].map(n=>Number(n.toFixed(1))).join(' × ')+' mm';
  if(!selected)return '原纸张 '+mm(previous)+' 已不可用';
  if(previous.id==='custom'||mm(previous)===mm(selected))return '';
  return '纸张从 '+mm(previous)+' 变为 '+mm(selected);
}

export function excess(area,box,w,h){
  const {left=0,top=0,printable_width:pw=area.width,printable_height:ph=area.height}=area;
  const dx=w*box.scale/2,dy=h*box.scale/2;
  return [left-box.cx+dx,top-box.cy+dy,box.cx+dx-left-pw,box.cy+dy-top-ph]
    .map(n=>n>.05?Math.ceil(n*10-1e-7)/10:0);
}

export function presetIssue(item,forms,color,duplex){
  const form=forms.find(p=>p.id===item.media);
  if(!form)return '此打印机已不支持方案中的纸型，请重新选择。';
  if(item.formWidth&&item.formHeight){
    const changed=changeNotice({id:item.media,width:+item.formWidth,height:+item.formHeight},form);
    if(changed)return changed+'，请重新保存方案。';
  }
  if(item.color==='true'&&!color)return '设备不支持彩色。';
  if(item.duplex==='true'&&!duplex)return '设备不支持双面。';
  if(item.media==='custom'&&!(+item.width>=20&&+item.width<=104&&+item.height>=20&&+item.height<=200))return '标签尺寸不可用。';
  return '';
}
