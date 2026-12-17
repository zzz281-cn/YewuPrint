// Render into a separate, lossless image PDF so preview and spooler receive
// the same marks, page order and imposition without modifying the source.
export function spreadOrder(pages,mode){
  if(mode==='book'){
    const padded=pages.slice(),out=[];
    while(padded.length%4)padded.push(null);
    for(let i=0,j=padded.length-1;i<j;i+=2,j-=2)out.push([padded[j],padded[i]],[padded[i+1],padded[j-1]]);
    return out;
  }
  return pages.flatMap(n=>mode==='normal'?[[n]]:[[n],[n]]);
}

export async function makeProof(pages,read,opts,progress){
  const sides=spreadOrder(pages,opts.mode);
  if(!sides.length||sides.length>200)throw Error('处理后需为 1–200 页，请缩小页码范围。');
  const parts=[],offsets=[0];
  let length=0;
  function add(data){
    parts.push(data);length+=typeof data==='string'?data.length:data.byteLength;
    if(length>48*1024*1024)throw Error('副本超过 48 MB，请减少页数。');
  }
  function object(head,data){
    offsets.push(length);
    add(offsets.length-1+' 0 obj\n<<'+head);
    if(data){add(' /Length '+(data.length)+'>>\nstream\n');add(data);add('\nendstream');}
    else add('>>');
    add('\nendobj\n');
  }
  add('%PDF-1.4\n');
  object('/Type /Catalog /Pages 2 0 R');
  object('/Type /Pages /Count '+sides.length+' /Kids ['+sides.map((_,i)=>(3+i*3)+' 0 R').join(' ')+']');
  const canvas=document.createElement('canvas'),ctx=canvas.getContext('2d',{willReadFrequently:true});
  for(const [i,side] of sides.entries()){
    progress(i+1,sides.length);
    const k=Math.min(240/25.4,3600/Math.max(opts.w,opts.h));
    canvas.width=Math.round(opts.w*k);canvas.height=Math.round(opts.h*k);
    const W=canvas.width,H=canvas.height,M=opts.inset*k;
    ctx.fillStyle='white';ctx.fillRect(0,0,W,H);
    const cw=W/side.length,aw=cw-2*M,ah=H-2*M;
    if(Math.min(aw,ah)<1)throw Error('页边距超过纸张可用范围。');
    for(const [slot,n] of side.entries()){
      if(!n)continue;
      const {bitmap,width,height}=await read(n);
      const x=opts.mode==='split'?2:1,y=opts.mode==='vertical'?2:1;
      const sw=bitmap.width/x,sh=bitmap.height/y;
      const scale=Math.min(aw/(width*k/x),ah/(height*k/y),opts.shrink?1:Infinity)*opts.percent/100;
      const w=width*k*scale/x,h=height*k*scale/y;
      ctx.save();ctx.translate(slot*cw,0);ctx.beginPath();ctx.rect(M,M,aw,ah);ctx.clip();
      ctx.imageSmoothingQuality='high';
      ctx.drawImage(bitmap,i%2*(x-1)*sw,i%2*(y-1)*sh,sw,sh,opts.center?(cw-w)/2:M,opts.center?(H-h)/2:M,w,h);
      ctx.restore();
    }
    ctx.save();ctx.fillStyle='#303447';ctx.textAlign='center';ctx.font=Math.round(Math.min(4*k,H*.06))+'px sans-serif';
    if(opts.title)ctx.fillText(opts.title,W/2,Math.min(6*k,H*.09),W*.9);
    if(opts.number)ctx.fillText((i+1)+' / '+sides.length,W/2,H-Math.min(3*k,H*.05));
    if(opts.stamp){
      ctx.translate(W/2,H/2);ctx.rotate(-.42);ctx.globalAlpha=.24;
      ctx.font='bold '+Math.round(Math.min(W,H)*.14)+'px sans-serif';
      ctx.fillText(opts.stamp,0,0,W*.82);
    }
    ctx.restore();
    const rgba=ctx.getImageData(0,0,W,H).data,rgb=new Uint8ClampedArray(W*H*3);
    for(let j=0,d=0;j<rgba.length;j+=4){
      const gray=.299*rgba[j]+.587*rgba[j+1]+.114*rgba[j+2];
      for(let c=0;c<3;c++){
        const v=opts.gray?gray:rgba[j+c];
        rgb[d++]=opts.clean&&gray>218?255:opts.contrast?128+(v-128)*1.28:v;
      }
    }
    const data=new Uint8Array(await new Response(new Blob([rgb]).stream().pipeThrough(new CompressionStream('deflate'))).arrayBuffer());
    const a=(opts.w*72/25.4).toFixed(4),b=(opts.h*72/25.4).toFixed(4),id=3+3*i;
    object('/Type /Page /Parent 2 0 R /MediaBox [0 0 '+a+' '+b+'] /Resources << /XObject << /Im '+(id+1)+' 0 R >> >> /Contents '+(id+2)+' 0 R');
    object('/Type /XObject /Subtype /Image /Width '+W+' /Height '+H+' /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode',data);
    object('', 'q '+a+' 0 0 '+b+' 0 0 cm /Im Do Q');
  }
  const xref=length;
  add('xref\n0 '+offsets.length+'\n0000000000 65535 f \n');
  for(const pos of offsets.slice(1))add(String(pos).padStart(10,'0')+' 00000 n \n');
  add('trailer\n<< /Size '+offsets.length+' /Root 1 0 R >>\nstartxref\n'+xref+'\n%%EOF\n');
  return new File(parts,opts.filename+'-排版.pdf',{type:'application/pdf'});
}