import {readFileSync} from 'node:fs';
import {strict as assert} from 'node:assert';
import {hash} from './studio.mjs';
const N=4096, l=new Float64Array(N), r=new Float64Array(N), w=new Float64Array(N);
const co=new Float64Array(N),si=new Float64Array(N);
for(let i=0;i<N;i++){
  co[i]=Math.cos(i/N*Math.PI*2);
  si[i]=Math.sin(i/N*Math.PI*2);
  w[i]=.5-.5*co[i];
}
function fft() {
  let j=0;
  for(let i=1;i<N;i++){
    let b=N>>1;
    while(j&b){j^=b;b>>=1;}
    j|=b;
    if(i<j){let t=l[i];l[i]=l[j];l[j]=t;t=r[i];r[i]=r[j];r[j]=t;}
  }
  for(let n=2;n<=N;n*=2){
    for(let a=0;a<N;a+=n){
      const step=N/n;
      for(let i=0;i<n/2;i++){
        const p=a+i,q=p+n/2,c=co[i*step],s=si[i*step];
        const x=c*l[q]+s*r[q], y=c*r[q]-s*l[q];
        l[q]=l[p]-x;r[q]=r[p]-y;l[p]+=x;r[p]+=y;
      }
    }
  }
}
const rd=n=>Math.round(n*100)/100;
const db=n=>rd(10*Math.log10(Math.max(n,1e-14)));
const bands=[30,75,150,300,600,1200,2400,4800,9600,24001];
const range=(a,start,end,rate)=>{
  let L=0,R=0,C=0,p=0,at=0,clipped=0;
  const n=end-start;
  for(let i=start;i<end;i++){
    const x=a[i*2],y=a[i*2+1];L+=x*x;R+=y*y;C+=x*y;
    const peak=Math.max(Math.abs(x),Math.abs(y));
    if(peak>=1) clipped++;
    if(peak>p){p=peak;at=i;}
  }
  const energy=bands.map(()=>0);
  let frames=0;
  for(let j=start;j+N<=end;j+=N) {
    for(let i=0;i<N;i++){l[i]=w[i]*a[(i+j)*2];r[i]=w[i]*a[(i+j)*2+1];}
    fft();frames++;
    let b=0;
    for(let i=1;i<N/2;i++){
      while(rate*i/N>bands[b]) b++;
      energy[b]+=l[i]**2+r[i]**2+l[N-i]**2+r[N-i]**2;
    }
  }
  return {start:rd(start/rate),end:rd(end/rate),clipped,rms:db((L+R)/n/2),L:db(L/n),R:db(R/n),
    peak:db(p*p),at:rd(at/rate),correlation:rd(C/Math.sqrt(L*R)),side:rd(50*(L+R-2*C)/(L+R)),
    bands:energy.map(e=>db(e/(N*N*.375*frames*2)))};
};
export function decode(filename) {
  const bytes=readFileSync(filename);
  const data=bytes.indexOf(Buffer.from('data'))+8;
  assert.ok(data>8&&data<512);
  assert.equal(bytes.readUInt16LE(34),24);
  assert.equal(bytes.readUInt16LE(22),2);
  const n=(bytes.length-data)/6;
  const a=new Float32Array(n*2);
  for(let i=0;i<n*2;i++) a[i]=bytes.readIntLE(data+3*i,3)/8388607;
  return {rate:bytes.readUInt32LE(24),sha256:hash(bytes),n,a};
}
export function analyze(filename,cuts=[]) {
  const {rate,sha256,n,a}=decode(filename);
  const intro=range(a,0,n,rate);
  const sections=cuts.slice(0,-1).map((t,i)=>range(a,Math.round(t*rate),Math.round(cuts[i+1]*rate),rate));
  const tail=range(a,n-rate/2,n,rate);
  return {filename,sha256,rate,frames:n,seconds:n/rate,bands,...intro,sections,tail};
}
if(process.argv[1].endsWith('inspect-wav.mjs')) {
  const a=analyze(process.argv[2],[0,8.235,16.47,24.706,32.095,39.714,47.333,54.952,62.807,69.235,75.247,82.747,90.247,97.747,105.247,113.62,122.44]);
  const {sections,tail,...rest}=a;
  console.log(rest,'tail',tail.rms);
  console.table(sections.map(s=>({start:s.start,rms:s.rms,peak:s.peak,at:s.at,side:s.side,levels:s.bands.map(Math.round).join(' ')})));
}
