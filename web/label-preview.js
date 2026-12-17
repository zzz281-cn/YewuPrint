import {core,input,args} from './core.js';

// Rotate before sampling, in the same order as printing::prepared.
export function labelPreview(content,paper,rotation,box){
  const cols=Math.round(paper.width*8),rows=Math.round(paper.height*8);
  const {bitmap}=content,swap=rotation%180!==0;
  const w=bitmap.naturalWidth||bitmap.width,h=bitmap.naturalHeight||bitmap.height;
  const scale=Math.min(1,Math.sqrt(9000000/(w*h)));
  const frame=document.createElement('canvas');
  frame.width=Math.max(1,Math.floor((swap?h:w)*scale));
  frame.height=Math.max(1,Math.floor((swap?w:h)*scale));
  const ctx=frame.getContext('2d');
  ctx.translate(frame.width/2,frame.height/2);
  ctx.rotate(rotation*Math.PI/180);
  const dw=swap?frame.height:frame.width,dh=swap?frame.width:frame.height;
  ctx.drawImage(bitmap,-dw/2,-dh/2,dw,dh);
  input(ctx.getImageData(0,0,frame.width,frame.height).data);
  const width=(swap?content.height:content.width)*box.scale*8;
  const height=(swap?content.width:content.height)*box.scale*8;
  args([box.cx*8-width/2,box.cy*8-height/2,width,height]);
  const size=core.label_dots(frame.width,frame.height,cols,rows);
  const stride=Math.ceil(cols/8);
  if(!size||size!==stride*rows)throw Error('标签点阵尺寸无效。');
  const bytes=new Uint8Array(core.memory.buffer,core.output(),size);
  frame.width=cols;frame.height=rows;
  const pixels=ctx.createImageData(cols,rows);
  pixels.data.fill(255);
  for(let y=0;y<rows;y++)for(let x=0;x<cols;x++){
    if(!(bytes[y*stride+(x>>3)]&(128>>(x%8)))){
      const i=(y*cols+x)*4;
      pixels.data[i]=pixels.data[i+1]=pixels.data[i+2]=0;
    }
  }
  ctx.putImageData(pixels,0,0);
  return frame;
}