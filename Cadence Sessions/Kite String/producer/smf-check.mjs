import {strict as assert} from 'node:assert';
import {readFileSync} from 'node:fs';
import {hash} from './studio.mjs';
const buf=readFileSync(process.argv[2]);
const chunk=(p,id)=>{assert.equal(buf.toString('ascii',p,p+4),id);return p+8+buf.readUInt32BE(p+4);};
let off=chunk(0,'MThd');
const tracks=buf.readUInt16BE(10),ppq=buf.readUInt16BE(12);
const summary={sha256:hash(buf),format:buf.readUInt16BE(8),tracks,ppq,notes:0,bends:0,controllers:{},tempos:0,meters:[]};
const tempo=[];
function variable(){
  let t=0,c;
  do { c=buf[off++]; t=t*128+(c&127); } while(c&128);
  return t;
}
for(let i=0;i<tracks;i++){
  const end=chunk(off,'MTrk');
  off+=8;
  let status=0,tick=0;
  while(off<end){
    tick+=variable();
    if(buf[off]>=128) status=buf[off++];
    if(status===255){
      const type=buf[off++],n=variable();
      if(type===88) summary.meters.push([tick/ppq,buf[off],2**buf[off+1]]);
      if(type===81){tempo.push([tick/ppq,buf.readUIntBE(off,3)]);summary.tempos++;}
      off+=n;
    } else if(status===240||status===247) {
      const n=variable();
      off+=n;
    } else {
      const cmd=status>>4,x=buf[off++],y=cmd===12||cmd===13?0:buf[off++];
      if(cmd===9&&y) summary.notes++;
      if(cmd===14) summary.bends++;
      if(cmd===11)summary.controllers[x]=(summary.controllers[x]??0)+1;
    }
  }
  assert.equal(off,end);
}
assert.equal(off,buf.length);
assert.equal(summary.notes,3498);
assert.ok(summary.bends>300&&summary.controllers[74]>100);
assert.deepEqual(summary.meters,[[0,7,8],[56,4,4],[120,6,8],[144,4,4],[224,7,8]]);
const {times}=JSON.parse(readFileSync(process.argv[3]));
const errors=times.map(({seconds,beat})=>{
  let t=0;
  for(let i=0;i<tempo.length&&tempo[i][0]<beat;i++){
    const [from,us]=tempo[i];
    t+=us*(Math.min(tempo[i+1]?.[0]??beat,beat)-from);
  }
  return Math.abs(t-seconds*1e6);
});
summary.maxCueErrorMicroseconds=Math.max(...errors);
console.log(JSON.stringify(summary,null,2));
