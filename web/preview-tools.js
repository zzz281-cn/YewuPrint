import {core,compiled,result as values} from './core.js';
import {distance, fullPage, paperCorners, rectifyPixels, validQuad} from './geometry.js';
const $=s=>document.querySelector(s);
const create=(w,h)=>{
  const canvas=document.createElement('canvas');
  canvas.width=Math.max(1,Math.round(w));canvas.height=Math.max(1,Math.round(h));
  return canvas;
};
const clamp=n=>Math.min(1,Math.max(0,n));

let rulerKey='';
export function drawRulers(paper,width,height){
  const key=[document.documentElement.dataset.theme,paper.width,paper.height,width,height].join('/');
  if(rulerKey===key)return;
  rulerKey=key;
  for(const vertical of [false,true]){
    const el=$(vertical?'.ruler-length':'.ruler-width');
    const length=vertical?height:width,mm=vertical?paper.height:paper.width;
    const c=vertical?create(30,length*2):create(length*2,30);
    const ctx=c.getContext('2d');ctx.scale(2,2);
    if(vertical){ctx.translate(15,0);ctx.rotate(Math.PI/2);}
    ctx.font='10px system-ui';
    ctx.fillStyle=getComputedStyle(el).color;
    const unit=length/mm;
    const step=[1,2,5,10,20,50,100,200,500].find(s=>unit*s>32)??1000;
    const tick=unit>=3?1:unit>=1?5:step/2;
    for(let i=0;i<=mm;i+=tick){
      const x=Math.round(i*unit),major=i%step===0;
      ctx.fillRect(x,major?7:12,1,major?8:3);
      if(major&&x<length-22)ctx.fillText(String(i),x+2,10);
    }
    c.style.width=(vertical?15:length)+'px';c.style.height=(vertical?length:15)+'px';
    el.replaceChildren(c);
  }
}
const crops=new WeakMap();
export function cropContent(content,box){
  if(crops.get(content)?.box===box)return crops.get(content).value;
  const [x,y,w,h]=box;
  const image=content.bitmap;
  const width=image.naturalWidth||image.width,height=image.naturalHeight||image.height;
  const [left,top,cw,ch]=values(core.bounds(x,y,w,h,width,height));
  const out=create(cw,ch);
  out.getContext('2d').drawImage(image,-left,-top);
  const value={bitmap:out,width:content.width*w,height:content.height*h};
  crops.set(content,{value,box});return value;
}

export function mountPreviewTools({source,change,apply,zoom,move,busy,moving}){
  const canvas=$('#document-canvas'),view=$('#sheet-viewport');
  const paperSheet=$('#print-sheet');
  let drag,pinch;
  function zoomAt(index,cx,cy){
    if(index===zoom.selectedIndex)return;
    const rect=paperSheet.getBoundingClientRect();
    if(!rect.width||!rect.height)return;
    const x=(cx-rect.left)/rect.width,y=(cy-rect.top)/rect.height;
    zoom.selectedIndex=index;
    zoom.dispatchEvent(new Event('input'));
    if(index===0)return;
    const after=paperSheet.getBoundingClientRect();
    view.scrollBy(after.left+x*after.width-cx,after.top+y*after.height-cy);
  }
  view.addEventListener('dblclick',e=>zoomAt(0,e.clientX,e.clientY));
  view.addEventListener('pointerdown',e=>{
    if(e.pointerType==='touch'||e.button!==0||drag||pinch||+zoom.value<=1||moving())return;
    drag={pointer:e.pointerId,x:e.clientX,y:e.clientY,pan:true,left:view.scrollLeft,top:view.scrollTop};
    view.setPointerCapture(e.pointerId);
  },true);
  view.addEventListener('pointermove',e=>{
    if(e.pointerType!=='touch'&&e.target===view)canvas.onpointermove(e);
  });
  view.addEventListener('lostpointercapture',e=>{
    if(e.pointerType!=='touch')canvas.onlostpointercapture(e);
  });
  canvas.onpointerdown=e=>{
    if(e.button!==0||!e.isPrimary||busy()||drag||pinch)return;
    const bounds=canvas.getBoundingClientRect();
    if(e.pointerType==='touch')return;
    drag={pointer:e.pointerId,x:e.clientX,y:e.clientY,bounds,...source(),pan:!moving(),left:view.scrollLeft,top:view.scrollTop};
    canvas.setPointerCapture(e.pointerId);
  };
  canvas.onpointermove=e=>{
    if(!drag||drag.pointer!==e.pointerId||(!drag.pan&&busy()))return;
    if(drag.pan){view.scrollTo(drag.left+drag.x-e.clientX,drag.top+drag.y-e.clientY);return;}
    move(drag.dx+(e.clientX-drag.x)*drag.paper.width/drag.bounds.width,
      drag.dy+(e.clientY-drag.y)*drag.paper.height/drag.bounds.height,false);
  };
  canvas.onlostpointercapture=e=>{
    if(drag?.pointer!==e.pointerId)return;
    if(!drag.pan)move(null,null,drag);
    drag=null;
  };
  // Handle both fingers on the preview, including the margins around a narrow label.
  const fingers=new Map();
  const span=()=>{
    const [a,b]=[...fingers.values()];
    return Math.hypot(a.x-b.x,a.y-b.y);
  };
  view.addEventListener('pointerdown',e=>{
    if(e.pointerType!=='touch'||(busy()&&!canvas.hidden)||fingers.size>=2)return;
    view.setPointerCapture(e.pointerId);
    fingers.set(e.pointerId,{x:e.clientX,y:e.clientY});
    if(fingers.size===2){
      if(drag&&!drag.pan)move(null,null,drag);
      drag=null;pinch={start:Math.max(1,span()),scale:+zoom.value};
    }else{
      drag={pointer:e.pointerId,x:e.clientX,y:e.clientY,bounds:canvas.getBoundingClientRect(),...source(),
        pan:!moving()||e.target!==canvas,left:view.scrollLeft,top:view.scrollTop};
    }
  });
  view.addEventListener('pointermove',e=>{
    if(!fingers.has(e.pointerId)||(busy()&&!canvas.hidden))return;
    fingers.set(e.pointerId,{x:e.clientX,y:e.clientY});
    if(!pinch){canvas.onpointermove(e);return;}
    if(fingers.size!==2)return;
    const factor=pinch.scale*span()/pinch.start;
    const next=[...zoom.options].reduce((a,b)=>Math.abs(+a.value-factor)<Math.abs(+b.value-factor)?a:b);
    if(next.selected)return;
    const [a,b]=[...fingers.values()],cx=(a.x+b.x)/2,cy=(a.y+b.y)/2;
    zoomAt(next.index,cx,cy);
  });
  view.addEventListener('lostpointercapture',e=>{
    if(!fingers.delete(e.pointerId))return;
    if(!fingers.size){pinch=null;canvas.onlostpointercapture(e);}
  });
  view.addEventListener('wheel',e=>{
    if(e.ctrlKey||e.metaKey||e.shiftKey||!e.deltaY)return;
    const next=Math.max(0,Math.min(zoom.length-1,zoom.selectedIndex+Math.sign(-e.deltaY)));
    e.preventDefault();
    if(!drag&&!pinch)zoomAt(next,e.clientX,e.clientY);
  },{passive:false});
  const dialog=$('#photo-tools'),stage=$('#edit-canvas'),tip=$('#photo-tip');
  let image,q,photo,original,edited,corner,warped;
  function draw(){
    const img=edited||image;
    const scale=Math.min(1,1200/Math.max(img.width,img.height));
    stage.width=Math.round(img.width*scale);stage.height=Math.round(img.height*scale);
    const ctx=stage.getContext('2d'),w=stage.width,h=stage.height;
    ctx.drawImage(img,0,0,w,h);
    $('#photo-preview').textContent=edited?'继续调整':'查看效果';
    if(edited)return;
    const unit=Math.max(1,w/Math.max(1,stage.clientWidth));
    ctx.beginPath();ctx.rect(0,0,w,h);ctx.moveTo(q[0][0]*w,q[0][1]*h);
    for(const [x,y] of q)ctx.lineTo(x*w,y*h);
    ctx.closePath();ctx.fillStyle='rgba(0,0,0,.36)';ctx.fill('evenodd');
    ctx.lineWidth=2*unit;ctx.strokeStyle='#0071e3';ctx.stroke();
    for(const [x,y] of q){
      ctx.beginPath();ctx.arc(x*w,y*h,9*unit,0,Math.PI*2);ctx.fillStyle='white';ctx.fill();ctx.stroke();
    }
  }
  function reset(){
    edited=null;warped=false;q=fullPage();
    tip.textContent=photo?'拖动四角框选文档，可自动检测纸面。':'拖动对角裁剪，范围应用于当前文件的所有页面。';
    draw();
  }
  function detect(){
    const factor=Math.min(1,480/Math.max(image.width,image.height));
    const thumb=create(image.width*factor,image.height*factor),ctx=thumb.getContext('2d');
    ctx.drawImage(image,0,0,thumb.width,thumb.height);
    const result=paperCorners(ctx.getImageData(0,0,thumb.width,thumb.height).data,thumb.width,thumb.height);
    tip.textContent=result?'已检测纸面，请核对四角后应用。':'未识别到清晰的纸面边缘，请手动拖动四角。';
    if(result){q=result;warped=true;edited=null;draw();}
  }
  function box(){return [q[0][0],q[0][1],q[2][0]-q[0][0],q[2][1]-q[0][1]];}
  let pending=null;
  function cancelWarp(){
    if(!pending)return;
    clearTimeout(pending.timeout);
    pending.worker.terminate();
    pending.reject(new DOMException('已取消纠偏','AbortError'));
    pending=null;
  }
  async function warp(pixels,quad){
    if(typeof Worker==='undefined')return rectifyPixels(pixels,quad);
    const module=await compiled;
    const worker=new Worker(new URL('./photo-worker.js',import.meta.url),{type:'module'});
    try{
      return await new Promise((resolve,reject)=>{
        const timeout=setTimeout(()=>reject(Error('纠偏超时，请缩小图片后重试。')),45000);
        pending={worker,reject,timeout};
        worker.onmessage=({data})=>data.error?reject(Error(data.error)):resolve(data);
        worker.onerror=()=>reject(Error('无法加载图片处理模块，请刷新工作台。'));
        worker.onmessageerror=()=>reject(Error('无法读取纠偏结果。'));
        try{worker.postMessage({pixels,quad,module},[pixels.data.buffer]);}
        catch(error){
          if(error.name!=='DataCloneError')throw error;
          worker.postMessage({pixels,quad},[pixels.data.buffer]);
        }
      });
    }finally{
      worker.terminate();
      if(pending?.worker===worker){clearTimeout(pending.timeout);pending=null;}
    }
  }
  async function result(){
    if(!validQuad(q))throw Error('请调整四角，避免交叉或重叠。');
    if(!warped)return cropContent({bitmap:image},box()).bitmap;
    tip.textContent='正在纠偏…';
    const pixels=image.getContext('2d').getImageData(0,0,image.width,image.height);
    const {data:rgba,width,height}=await warp(pixels,q);
    tip.textContent='请核对纠偏效果。';
    const data=new ImageData(rgba,width,height);
    const out=create(data.width,data.height);
    out.getContext('2d').putImageData(data,0,0);return out;
  }
  const xy=e=>{
    const rect=stage.getBoundingClientRect();
    return [clamp((e.clientX-rect.left)/rect.width),clamp((e.clientY-rect.top)/rect.height)];
  };
  stage.onpointerdown=e=>{
    if(edited||pending)return;
    const pt=xy(e);corner=q.map((v,i)=>[distance(pt,v),i]).sort((a,b)=>a[0]-b[0])[0][1];
    stage.setPointerCapture(e.pointerId);
  };
  stage.onpointermove=e=>{
    if(corner==null||edited||pending)return;
    const [x,y]=xy(e);
    if(photo&&warped){q[corner]=[x,y];}
    else{
      const [a,b]=q[(corner+2)%4];
      const u=corner===0||corner===3?Math.min(a-.01,x):Math.max(a+.01,x);
      const v=corner<2?Math.min(b-.01,y):Math.max(b+.01,y);
      const l=Math.min(a,u),r=Math.max(a,u),t=Math.min(b,v),bottom=Math.max(b,v);
      q=[[l,t],[r,t],[r,bottom],[l,bottom]];
    }
    draw();
  };
  stage.onlostpointercapture=()=>{corner=null;};
  $('#photo-auto').onclick=()=>{if(pending)return;detect();warped=true;};
  $('#photo-preview').onclick=async()=>{
    if(pending)return;
    try{edited=edited?null:await result();draw();}
    catch(e){if(dialog.open&&e.name!=='AbortError')tip.textContent=e.message;}
  };
  $('#photo-reset').onclick=()=>{cancelWarp();reset();};
  $('#photo-close').onclick=()=>dialog.close();
  dialog.onclose=()=>{cancelWarp();image=original=edited=null;stage.width=1;};
  $('#photo-use').onclick=async()=>{
    if(pending||source().item!==original||busy())return;
    const item=original;
    try{
      if(!validQuad(q))throw Error('请调整四角，避免交叉或重叠。');
      if(warped){
        const out=edited||await result();
        const blob=await new Promise(resolve=>out.toBlob(resolve,'image/jpeg',.96));
        if(!blob||!dialog.open||source().item!==item)return;
        const file=new File([blob],item.file.name.replace(/\.[^.]+$/,'')+'-纠偏.jpg',{type:'image/jpeg'});
        dialog.close();await change(file,item);
      }else{
        const bounds=box();
        item.crop=bounds.join(',')==='0,0,1,1'?null:bounds;
        dialog.close();apply();
      }
    }catch(e){if(dialog.open&&e.name!=='AbortError')tip.textContent=e.message;}
  };
  async function open(auto=false){
    const {item,page}=source();
    if(!item||busy())return;
    const content=await page();
    if(item!==source().item)return;
    original=item;
    photo=!(item.file.type==='application/pdf'||/\.pdf$/i.test(item.file.name));
    const img=content.bitmap,scale=Math.min(1,3000/Math.max(img.width,img.height));
    image=create(img.width*scale,img.height*scale);
    const ctx=image.getContext('2d',{willReadFrequently:true});
    ctx.fillStyle='white';ctx.fillRect(0,0,image.width,image.height);ctx.drawImage(img,0,0,image.width,image.height);
    $('#photo-auto').hidden=!photo;
    $('#photo-title').textContent=photo?'裁剪与纠偏':'裁剪文档';
    dialog.showModal();reset();
    if(item.crop){
      const [x,y,w,h]=item.crop;q=[[x,y],[x+w,y],[x+w,y+h],[x,y+h]];draw();
    }
    if(auto&&photo){detect();warped=true;}
  }
  $('#edit-media').onclick=()=>open().catch(()=>{
    const err=$('#file-error');
    if(err){err.textContent='无法打开当前页面。';err.hidden=false;}
  });
  return open;
}
