export const fullPage=()=>[[0,0],[1,0],[1,1],[0,1]];
export const distance=(a,b)=>Math.hypot(a[0]-b[0],a[1]-b[1]);
export function validQuad(q){
  return q.every(([x,y],i)=>{
    const [a,b]=q[(i+1)%4],[c,d]=q[(i+2)%4];
    return (a-x)*(d-y)-(b-y)*(c-x)>.006;
  });
}

// Largest connected bright region. Reject small components and ambiguous full-frame backgrounds.
export function paperCorners(pixels,w,h) {
  const gray=new Uint8Array(w*h),hist=new Uint32Array(256);
  let mean=0;
  for(let i=0;i<gray.length;i++){
    const p=i*4,g=(pixels[p]*77+pixels[p+1]*150+pixels[p+2]*29)>>8;
    gray[i]=g; hist[g]++;mean+=g;
  }
  let best=0,n=0,sum=0,cut=0;
  for(let t=0;t<255;t++){
    n+=hist[t];sum+=hist[t]*t;
    if(!n||n===gray.length)continue;
    const score=n*(gray.length-n)*(sum/n-(mean-sum)/(gray.length-n))**2;
    if(score>best){cut=t;best=score;}
  }
  if(!best)return null;
  const queue=new Int32Array(w*h);
  let size=0,corners;
  for(let i=0;i<gray.length;i++){
    if(gray[i]<=cut)continue;
    let end=0;
    function add(j){if(gray[j]>cut){gray[j]=0;queue[end++]=j;}}
    add(i);
    const q=[],scores=[Infinity,Infinity,Infinity,Infinity];
    for(let k=0;k<end;k++){
      const j=queue[k],x=j%w,y=Math.floor(j/w);
      if(x>0)add(j-1);if(x<w-1)add(j+1);
      if(y>0)add(j-w);if(y<h-1)add(j+w);
      const u=x/(w-1),v=y/(h-1);
      [u+v,v-u,-u-v,u-v].forEach((s,m)=>{if(s<scores[m]){scores[m]=s;q[m]=[u,v];}});
    }
    if(end>size){size=end;corners=q;}
  }
  if(!corners||size<w*h*.13||!validQuad(corners)||corners.every((v,i)=>distance(v,fullPage()[i])<.012))return null;
  return corners;
}

// Homography from a unit square into a convex image quadrilateral.
export function projection(q){
  const [[x0,y0],[x1,y1],[x2,y2],[x3,y3]]=q;
  const ax=x1-x2,bx=x3-x2,cx=x0-x1+x2-x3;
  const ay=y1-y2,by=y3-y2,cy=y0-y1+y2-y3;
  const den=ax*by-bx*ay;
  const g=(cx*by-bx*cy)/den,h=(ax*cy-cx*ay)/den;
  return [x1-x0+g*x1,x3-x0+h*x3,x0,y1-y0+g*y1,y3-y0+h*y3,y0,g,h];
}

export function rectify(ctx,q) {
  const {width:w,height:h}=ctx.canvas;
  if(!validQuad(q))throw Error('请调整四个角，避免交叉或重叠。');
  const p=q.map(([x,y])=>[x*(w-1),y*(h-1)]);
  const width=Math.round(Math.max(distance(p[0],p[1]),distance(p[3],p[2])))+1;
  const height=Math.round(Math.max(distance(p[0],p[3]),distance(p[1],p[2])))+1;
  const [a,b,c,d,e,f,g,k]=projection(p);
  const data=ctx.getImageData(0,0,w,h).data;
  const out=new ImageData(width,height);
  for(let y=0,pos=0;y<height;y++)for(let x=0;x<width;x++,pos+=4){
    const s=x/(width-1),t=y/(height-1),z=g*s+k*t+1;
    const u=Math.min(w-1,Math.max(0,(a*s+b*t+c)/z)),v=Math.min(h-1,Math.max(0,(d*s+e*t+f)/z));
    const i=Math.min(w-2,Math.floor(u)),j=Math.min(h-2,Math.floor(v));
    const dx=u-i,dy=v-j,at=(j*w+i)*4;
    for(let m=0;m<3;m++){
      const l=at+m,r=l+4*w;
      out.data[pos+m]=(1-dy)*(data[l]*(1-dx)+data[l+4]*dx)+dy*(data[r]*(1-dx)+data[r+4]*dx);
    }
    out.data[pos+3]=255;
  }
  return out;
}
