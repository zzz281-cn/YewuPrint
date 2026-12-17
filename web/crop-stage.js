// Store all geometry in page coordinates. Zoom and pan only affect the canvas.
const $=id=>document.getElementById(id);
const limit=(v,a=0,b=1)=>Math.max(a,Math.min(b,v));
const quad=(l,t,r,b)=>[[l,t],[r,t],[r,b],[l,b]];
const handles=['nw','ne','se','sw','n','e','s','w'];
export function moveBox(q,dx,dy){
  const [[l,t],,[r,b]]=q;
  dx=limit(dx,-l,1-r);dy=limit(dy,-t,1-b);
  return quad(l+dx,t+dy,r+dx,b+dy);
}
export function resizeBox(q,mode,x,y,ratio){
  const [[l,t],,[r,b]]=q;
  const ax=mode.includes('w')?r:l,ay=mode.includes('n')?b:t;
  const horizontal=/[ew]/.test(mode),vertical=/[ns]/.test(mode);
  const sx=mode.includes('w')?-1:1,sy=mode.includes('n')?-1:1;
  let w=horizontal?(x-ax)*sx:r-l,h=vertical?(y-ay)*sy:b-t;
  if(ratio){
    const maxW=horizontal?(sx>0?1-ax:ax):2*Math.min((l+r)/2,1-(l+r)/2);
    const maxH=vertical?(sy>0?1-ay:ay):2*Math.min((t+b)/2,1-(t+b)/2);
    h=Math.min(maxH,maxW/ratio,horizontal?w/ratio:Infinity,vertical?h:Infinity);
    w=h*ratio;
  }
  if(w<.01||h<.01)return null;
  const left=horizontal?Math.min(ax,ax+sx*w):(l+r-w)/2;
  const top=vertical?Math.min(ay,ay+sy*h):(t+b-h)/2;
  return quad(limit(left),limit(top),limit(left+w),limit(top+h));
}

export function mountCropStage(canvas,state,apply){
  const ctx=canvas.getContext('2d');
  let zoom=1,dx=0,dy=0,frame,drag,mode='draw',history=[],index=-1;
  function record(){
    const {q,warped,smart}=state();
    const entry=JSON.stringify({q,warped,smart});
    if(entry===history[index])return;
    history.splice(index+1);history.push(entry);
    if(history.length>50)history.shift();
    index=history.length-1;
  }
  function render(){
    const {image,q,edited,physical,warped,pending}=state();
    if(!image||!canvas.clientWidth)return;
    if(!drag&&!edited)record();
    $('crop-undo').disabled=index<=0||pending;
    $('crop-redo').disabled=index>=history.length-1||pending;
    $('crop-focus').disabled=!!edited||!!pending;
    $('crop-minus').disabled=zoom<=1;
    $('crop-plus').disabled=zoom>=5;
    $('crop-fit').textContent=zoom===1?'适应':Math.round(zoom*100)+'%';
    const src=edited||image,W=canvas.clientWidth,H=canvas.clientHeight;
    const scale=Math.min((W-42)/src.width,(H-42)/src.height)*zoom;
    const w=src.width*scale,h=src.height*scale;
    const mx=Math.max(0,(w-W)/2+21),my=Math.max(0,(h-H)/2+21);
    dx=limit(dx,-mx,mx);dy=limit(dy,-my,my);
    const x=(W-w)/2+dx,y=(H-h)/2+dy;
    frame={x,y,w,h};
    const d=Math.max(1,Math.min(2,window.devicePixelRatio||1));
    if(canvas.width!==Math.round(W*d)||canvas.height!==Math.round(H*d)){
      canvas.width=Math.round(W*d);canvas.height=Math.round(H*d);
    }
    ctx.setTransform(d,0,0,d,0,0);ctx.clearRect(0,0,W,H);
    ctx.save();ctx.shadowColor='rgba(61,55,135,.21)';ctx.shadowBlur=16;ctx.shadowOffsetY=4;
    ctx.drawImage(src,x,y,w,h);ctx.restore();
    $('photo-preview').textContent=edited?'继续调整':'查看效果';
    const [[l,t],,[r,b]]=q;
    $('crop-size').textContent=warped?'透视纠偏':((r-l)*physical[0]).toFixed(1)+' × '+((b-t)*physical[1]).toFixed(1)+' mm';
    if(edited)return;
    const points=q.map(([u,v])=>[x+u*w,y+v*h]);
    const path=new Path2D();
    for(const p of points)path.lineTo(...p);
    path.closePath();
    const mask=new Path2D(path);mask.rect(x,y,w,h);
    ctx.fillStyle='rgba(30,35,67,.48)';ctx.fill(mask,'evenodd');
    ctx.strokeStyle='#6562ca';ctx.lineWidth=2;ctx.stroke(path);
    if(!warped){
      if($('crop-grid').getAttribute('aria-pressed')==='true'){
        ctx.save();ctx.setLineDash([5,4]);ctx.strokeStyle='rgba(100,95,191,.55)';ctx.lineWidth=1;
        ctx.beginPath();
        for(const k of [1/3,2/3]){
          const u=x+(l+(r-l)*k)*w,v=y+(t+(b-t)*k)*h;
          ctx.moveTo(u,y+t*h);ctx.lineTo(u,y+b*h);ctx.moveTo(x+l*w,v);ctx.lineTo(x+r*w,v);
        }
        ctx.stroke();ctx.restore();
      }
      for(let i=0;i<4;i++)points.push(points[i].map((v,j)=>(v+points[(i+1)%4][j])/2));
    }
    frame.points=points;
    points.forEach(([u,v],i)=>{
      ctx.beginPath();ctx.arc(u,v,i<4?6:4.5,0,Math.PI*2);ctx.fillStyle='white';ctx.fill();ctx.stroke();
    });
  }
  function setMode(next){
    mode=next;
    for(const el of document.querySelectorAll('[data-crop-mode]'))el.setAttribute('aria-pressed',String(el.dataset.cropMode===next));
    canvas.style.cursor=mode==='pan'?'grab':'crosshair';
  }
  function travel(step){
    if(drag||state().pending||!history[index+step])return;
    index+=step;apply(JSON.parse(history[index]),true);
  }
  function magnify(next,x=canvas.clientWidth/2,y=canvas.clientHeight/2){
    if(drag)return;
    next=limit(next,1,5);
    dx=(x-canvas.clientWidth/2)*(1-next/zoom)+dx*next/zoom;
    dy=(y-canvas.clientHeight/2)*(1-next/zoom)+dy*next/zoom;
    zoom=next;render();
  }
  $('crop-focus').onclick=()=>{
    const {q}=state(),xs=q.map(p=>p[0]),ys=q.map(p=>p[1]);
    const l=Math.min(...xs),r=Math.max(...xs),t=Math.min(...ys),b=Math.max(...ys);
    const W=canvas.clientWidth,H=canvas.clientHeight;
    const w=frame.w/zoom,h=frame.h/zoom;
    zoom=limit(Math.min((W-42)/(w*(r-l)),(H-42)/(h*(b-t))),1,5);
    dx=(1-l-r)*w*zoom/2;dy=(1-t-b)*h*zoom/2;
    render();
  };
  $('crop-plus').onclick=()=>magnify(zoom*1.25);
  $('crop-minus').onclick=()=>magnify(zoom/1.25);
  $('crop-fit').onclick=()=>magnify(1);
  $('crop-undo').onclick=()=>travel(-1);
  $('crop-redo').onclick=()=>travel(1);
  $('crop-grid').onclick=e=>{
    const el=e.currentTarget;el.setAttribute('aria-pressed',String(el.getAttribute('aria-pressed')!=='true'));render();
  };
  for(const el of document.querySelectorAll('[data-crop-mode]'))el.onclick=()=>setMode(el.dataset.cropMode);
  canvas.addEventListener('wheel',e=>{
    if(e.ctrlKey||e.metaKey||!e.deltaY)return;
    e.preventDefault();magnify(zoom*(e.deltaY<0?1.2:1/1.2),e.offsetX,e.offsetY);
  },{passive:false});
  canvas.ondblclick=()=>magnify(1);
  function hit(e){
    const {q,edited,warped}=state();
    if(edited||mode==='pan'||e.button===1)return 'pan';
    const {points,x,y,w,h}=frame;
    const distances=points.map(([u,v])=>Math.hypot(u-e.offsetX,v-e.offsetY));
    const nearest=Math.min(...distances);
    const tolerance=e.pointerType==='touch'?18:10;
    if(warped||nearest<=tolerance)return handles[distances.indexOf(nearest)];
    const [[left,top],,[right,bottom]]=points;
    if(e.offsetX>=left&&e.offsetX<=right){
      if(Math.abs(e.offsetY-top)<tolerance)return 'n';
      if(Math.abs(e.offsetY-bottom)<tolerance)return 's';
    }
    if(e.offsetY>=top&&e.offsetY<=bottom){
      if(Math.abs(e.offsetX-left)<tolerance)return 'w';
      if(Math.abs(e.offsetX-right)<tolerance)return 'e';
    }
    const [[l,t],,[r,b]]=q;
    if(e.offsetX>x+l*w&&e.offsetX<x+r*w&&e.offsetY>y+t*h&&e.offsetY<y+b*h&&(l||t||r<1||b<1)&&!e.shiftKey)return 'move';
    return 'draw';
  }
  const point=e=>[limit((e.offsetX-frame.x)/frame.w),limit((e.offsetY-frame.y)/frame.h)];
  canvas.onpointerdown=e=>{
    if(drag||e.button>1||state().pending)return;
    const {q,warped,smart}=state();
    drag={id:e.pointerId,kind:hit(e),start:point(e),x:e.offsetX,y:e.offsetY,dx,dy,q,warped,smart};
    canvas.setPointerCapture(e.pointerId);
  };
  canvas.onpointermove=e=>{
    if(!drag){
      const kind=hit(e);
      canvas.style.cursor=kind==='pan'?'grab':kind==='draw'?'crosshair':kind==='move'?'move':kind+'-resize';
      return;
    }
    if(e.pointerId!==drag.id)return;
    const {kind,q,start:[u,v]}=drag;
    if(kind==='pan'){dx=drag.dx+e.offsetX-drag.x;dy=drag.dy+e.offsetY-drag.y;render();return;}
    const [x,y]=point(e);
    let next;
    if(drag.warped){next=q.slice();next[handles.indexOf(kind)]=[x,y];}
    else if(kind==='move')next=moveBox(q,x-u,y-v);
    else{
      const fresh=kind==='draw';
      next=resizeBox(fresh?quad(u,v,u,v):q,fresh?(y<v?'n':'s')+(x<u?'w':'e'):kind,x,y,state().ratio);
    }
    if(next)apply({q:next,warped:drag.warped,smart:false});
  };
  canvas.onlostpointercapture=e=>{if(drag?.id===e.pointerId){drag=null;render();}};
  canvas.onpointercancel=()=>{if(drag&&drag.kind!=='pan')apply(drag);};
  canvas.onkeydown=e=>{
    const {q,edited,physical,warped,pending}=state();
    if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='z'){e.preventDefault();travel(e.shiftKey?1:-1);return;}
    const step=e.shiftKey?1:.1;
    const vector={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[e.key];
    if(!vector||edited||pending||warped||drag)return;
    e.preventDefault();
    apply({q:moveBox(q,vector[0]*step/physical[0],vector[1]*step/physical[1]),warped:false,smart:false});
  };
  new ResizeObserver(render).observe(canvas);
  return {render,start(){drag=null;history=[];index=-1;zoom=1;dx=dy=0;setMode('draw');},fit(){magnify(1);setMode('draw');}};
}