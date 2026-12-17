import {mountCropStage} from './crop-stage.js';
import {trimBounds} from './layout.js';
import {pageNumbers} from './print-state.js';
import {core,compiled,result as values} from './core.js';
import {fullPage, paperCorners, rectifyPixels, validQuad} from './geometry.js';
const $=s=>document.querySelector(s);
const create=(w,h)=>{
  const canvas=document.createElement('canvas');
  canvas.width=Math.max(1,Math.round(w));canvas.height=Math.max(1,Math.round(h));
  return canvas;
};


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
  let image,q,photo,original,edited,warped;
  let number,physical,ratio,smart=false;
  const unit=$('#crop-unit'),lock=$('#crop-lock'),range=$('#crop-range'),custom=$('#crop-custom');
  const margins=['上','下','左','右'].map((side,i)=>{
    const label=document.createElement('label');
    label.textContent=side+'边距';
    const input=document.createElement('input');
    input.type='number';input.min='0';input.step='0.001';input.className='control';
    const adjust=(text,delta)=>{
      const b=document.createElement('button');
      b.type='button';b.textContent=text;b.className='button-subtle';
      b.setAttribute('aria-label',(delta>0?'增加':'减少')+side+'边距');
      b.onclick=()=>setMargin(i,+input.value+delta/+unit.value);
      return b;
    };
    input.setAttribute('aria-label',side+'边距');
    input.onchange=()=>setMargin(i,+input.value);
    label.append(adjust('−',-1),input,adjust('+',1));
    $('#crop-margins').append(label);
    return input;
  });
  function rectangle(x,y,w,h,automatic=false){
    if(w<.01||h<.01||x<0||y<0||x+w>1.000001||y+h>1.000001){
      tip.textContent='边距过大，请保留有效的裁剪范围。';sync();return;
    }
    q=[[x,y],[x+w,y],[x+w,y+h],[x,y+h]];
    warped=false;edited=null;smart=automatic;draw();return true;
  }
  function sync(){
    const [x,y,w,h]=box();
    const [a,b]=physical;
    [y*b,(1-y-h)*b,x*a,(1-x-w)*a].forEach((v,i)=>{
      margins[i].value=Math.max(0,v/unit.value).toFixed(3);
    });
    $('#crop-margins').inert=warped||!!edited||!!pending;
    lock.disabled=warped||!!edited;
    $('#crop-smart').setAttribute('aria-pressed',String(smart));
    $('#crop-manual').setAttribute('aria-pressed',String(!smart&&!warped));
  }
  function setMargin(i,value){
    let [x,y,w,h]=box();
    const v=Math.max(0,value)*unit.value/physical[i<2?1:0];
    if(i===0){h+=y-v;y=v;}
    if(i===1)h=1-y-v;
    if(i===2){w+=x-v;x=v;}
    if(i===3)w=1-x-v;
    if(lock.checked){
      if(i<2){const next=h*ratio;x=Math.max(0,Math.min(1-next,x+(w-next)/2));w=next;}
      else{const next=w/ratio;y=Math.max(0,Math.min(1-next,y+(h-next)/2));h=next;}
    }
    rectangle(x,y,w,h);
  }
  lock.onchange=()=>{ratio=box()[2]/box()[3];};
  unit.onchange=sync;
  range.onchange=()=>{custom.hidden=range.value!=='custom';};
  $('#crop-manual').onclick=()=>{if(pending)return;if(warped)reset();smart=false;edited=null;draw();};
  $('#crop-smart').onclick=()=>{
    if(pending)return;
    const {width:w,height:h}=image;
    const box=trimBounds(image.getContext('2d').getImageData(0,0,w,h).data,w,h);
    if(!box){tip.textContent='未检测到内容，请手动选区。';return;}
    const l=Math.max(0,box.x-4),t=Math.max(0,box.y-4);
    lock.checked=false;
    if(!rectangle(l/w,t/h,(Math.min(w,box.x+box.w+4)-l)/w,(Math.min(h,box.y+box.h+4)-t)/h,true))return;
    editor.fit();tip.textContent='已按当前页内容框选，请核对边缘。多页按相同比例裁剪。';
  };
  function saveCrop(item,bounds){
    if(bounds[2]<.01||bounds[3]<.01)throw Error('选区过小，请扩大范围。');
    const full=bounds.join(',')==='0,0,1,1';
    if(photo||range.value==='all'){
      item.crop=full?null:bounds;delete item.page_crops;return;
    }
    const pages=Array.from({length:item.pages},(_,i)=>i+1);
    if(range.value==='custom'&&!custom.value.trim())throw Error('请输入页码。');
    const selected=range.value==='current'?[number]:range.value==='custom'?pageNumbers(custom.value,item.pages):
      pages.filter(n=>n%2===(range.value==='odd'?1:0));
    if(!selected.length)throw Error('所选范围没有页面。');
    const map={...item.page_crops};
    if(item.crop)for(const n of pages)map[n]??=item.crop;
    for(const n of selected){if(full)delete map[n];else map[n]=bounds;}
    item.crop=null;
    item.page_crops=Object.keys(map).length?map:undefined;
  }

  const editor=mountCropStage(stage,()=>({
    image,q,edited,physical,warped,pending,smart,ratio:lock.checked?ratio:null
  }),(next,restore)=>{
    q=next.q;smart=next.smart;warped=next.warped;edited=null;
    if(restore){lock.checked=false;tip.textContent='已恢复选区。';}
    draw();
  });
  function draw(){sync();editor.render();}
  function reset(){
    edited=null;warped=false;smart=false;lock.checked=false;q=fullPage();
    tip.textContent='拖动框选，拖框内移动，按住 Shift 可重新框选。滚轮缩放，双击复位。';
    draw();
  }
  function detect(){
    smart=false;lock.checked=false;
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
    if(warped&&!validQuad(q))throw Error('请调整四角，避免交叉或重叠。');
    if(!warped)return cropContent({bitmap:image},box()).bitmap;
    tip.textContent='正在纠偏…';
    const pixels=image.getContext('2d').getImageData(0,0,image.width,image.height);
    const {data:rgba,width,height}=await warp(pixels,q);
    tip.textContent='请核对纠偏效果。';
    const data=new ImageData(rgba,width,height);
    const out=create(data.width,data.height);
    out.getContext('2d').putImageData(data,0,0);return out;
  }
  $('#photo-auto').onclick=()=>{if(pending)return;detect();};
  $('#photo-preview').onclick=async()=>{
    if(pending)return;
    try{edited=edited?null:await result();editor.fit();draw();}
    catch(e){if(dialog.open&&e.name!=='AbortError')tip.textContent=e.message;}
  };
  $('#photo-reset').onclick=()=>{cancelWarp();reset();editor.fit();};
  $('#photo-close').onclick=()=>dialog.close();
  dialog.onclose=()=>{cancelWarp();image=original=edited=null;stage.width=1;};
  $('#photo-use').onclick=async()=>{
    if(pending||source().item!==original||busy())return;
    const item=original;
    try{
      if(warped&&!validQuad(q))throw Error('请调整四角，避免交叉或重叠。');
      if(warped){
        const out=edited||await result();
        const blob=await new Promise(resolve=>out.toBlob(resolve,'image/jpeg',.96));
        if(!blob||!dialog.open||source().item!==item)return;
        const file=new File([blob],item.file.name.replace(/\.[^.]+$/,'')+'-纠偏.jpg',{type:'image/jpeg'});
        dialog.close();await change(file,item);
      }else{
        const bounds=box();
        saveCrop(item,bounds);
        dialog.close();apply();
      }
    }catch(e){if(dialog.open&&e.name!=='AbortError')tip.textContent=e.message;}
  };
  async function open(auto=false){
    const {item,page,number:current}=source();
    if(!item||busy())return;
    const content=await page();
    if(item!==source().item)return;
    original=item;number=current;physical=[content.width,content.height];
    range.value='current';range.options[0].textContent='当前页 · '+number;
    custom.hidden=true;custom.value='';$('#crop-pages').hidden=item.pages<2;
    photo=!(item.file.type==='application/pdf'||/\.pdf$/i.test(item.file.name));
    const img=content.bitmap,scale=Math.min(1,3000/Math.max(img.width,img.height));
    image=create(img.width*scale,img.height*scale);
    const ctx=image.getContext('2d',{willReadFrequently:true});
    ctx.fillStyle='white';ctx.fillRect(0,0,image.width,image.height);ctx.drawImage(img,0,0,image.width,image.height);
    $('#photo-auto').hidden=!photo;
    $('#photo-title').textContent=photo?'裁剪与纠偏':'裁剪文档';
    dialog.showModal();reset();
    const saved=item.page_crops?.[number]??item.crop;
    if(saved){
      const [x,y,w,h]=saved;q=[[x,y],[x+w,y],[x+w,y+h],[x,y+h]];draw();
    }
    editor.start();draw();
    if(auto&&photo)detect();
  }
  $('#edit-media').onclick=()=>open().catch(()=>{
    const err=$('#file-error');
    if(err){err.textContent='无法打开当前页面。';err.hidden=false;}
  });
  return open;
}
