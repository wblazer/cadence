import {strict as assert} from 'node:assert';
import {readFileSync,writeFileSync,existsSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {join} from 'node:path';
import {analyze,decode} from './inspect-wav.mjs';
import {hash} from './studio.mjs';
const [ffmpeg,directory,basename]=process.argv.slice(2);
const file=join(directory,'studio','exports',basename+'.wav');
const {times,duration}=JSON.parse(readFileSync(join(directory,'cues.json')));
const cut=b=>times.find(t=>t.bar===b).sample;
const cueFrames=times.filter(t=>(t.bar-1)%4===0).map(t=>t.seconds).concat(duration);
const facts=analyze(file,cueFrames);
const {a,rate}=decode(file);
assert.equal(rate,48000);
function quiet(first,last) {
  let frame,level=Infinity;
  for(let i=first;i<last;i++){
    let v=0;
    for(let k=-2;k<3;k++) v+=Math.abs(a[2*(i+k)])+Math.abs(a[2*(i+k)+1]);
    if (v<level) {frame=i;level=v;}
  }
  return {frame,seconds:frame/rate,value:[a[2*frame],a[2*frame+1]]};
}
const start=quiet(cut(37)-1100,cut(37)-20),end=quiet(cut(49)-1900,cut(49)-30);
const run=(...args)=>execFileSync(ffmpeg,['-nostdin','-v','error','-threads','1',...args]);
const encode=(label,title,excerpt=[])=>{
  const out=join(directory,label+'.mp3');
  assert.ok(!existsSync(out),out);
  run('-i',file,...excerpt,'-map','0:a:0','-c:a','libmp3lame','-b:a','320k','-ar','48000','-ac','2','-metadata','title='+title,'-metadata','album=Kite String','-id3v2_version','3','-n',out);
  const pcm=run('-i',out,'-map','0:a:0','-f','md5','-');
  return {path:label+'.mp3',sha256:hash(readFileSync(out)),decode:pcm.toString().trim()};
};
const record=encode('kite-string','Kite String');
const clip=encode('full-sail','Kite String • Full sail (excerpt)',['-ss',String(start.seconds),'-t',String((end.frame-start.frame)/rate)]);
const checks={record,clip:{...clip,start,end},wav:{...facts,filename:'Kite String.wav'}};
writeFileSync(join(directory,'analysis.json'),JSON.stringify(checks,null,2));
console.log({record,clip,start,end});
