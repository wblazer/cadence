import {strict as assert} from 'node:assert';
import {readFileSync,writeFileSync,copyFileSync,mkdirSync} from 'node:fs';
import {join,basename} from 'node:path';
import {hash,session} from './studio.mjs';
import {bar,name} from './kite.mjs';
import {proposal} from './mix.mjs';
import {measure} from './tack.mjs';

export async function verifyScore(ctx) {
  const {inspect,call,home}=ctx;
  const current=await inspect();
  assert.equal(current.name,name);
  assert.equal(current.track_count,36);
  assert.equal(current.length,bar(65));
  assert.equal(current.bars,64);
  assert.ok(!current.looping && !current.variation);
  const {tracks:t,next_offset,voice_warning}=await call('tracks');
  assert.ok(!next_offset && !voice_warning);
  assert.equal(new Set(t.map(p=>p.name)).size,36);
  assert.ok(t.every(p=>!p.muted&&!p.solo&&p.gain>0&&p.clip_count));
  const sheet=[];
  for(const p of t){
    const r=await call('inspect',{track:p.id});
    assert.equal(p.clip_count,r.clips.length);
    assert.ok(r.clips.every(c=>!c.muted && c.notes>0));
    const sum=key=>r.clips.reduce((n,c)=>n+(c[key]??0),0);
    sheet.push({id:p.id,name:p.name,clips:r.clips.length,notes:sum('notes'),
      performance:sum('performance_points'),automation:r.automation,gain:r.gain,pan:r.pan});
  }
  writeFileSync(join(home,'sheet.json'),JSON.stringify(sheet,null,2));
  const callsign=await call('inspect',{track:t[0].id});
  const cedar=await call('inspect',{track:t[3].id});
  assert.equal(callsign.clips[0].name,'Kite String • call');
  assert.equal(cedar.clips[0].notes,40);
  const hook=await call('clip',{clip:callsign.clips[0].id});
  assert.equal(hook.notes.length,17);
  assert.equal(hook.performance.length,111);
  const times=[];
  for (const b of [1,5,9,13,15,17,21,25,29,31,33,37,40,41,45,48,49,53,57,61,63,64]) {
    const c=await call('conductor',{bar:b,sample_rate:48000});
    assert.equal(c.beat,bar(b));
    assert.equal(c.sample,Math.round(c.seconds*48000));
    times.push({bar:b,beat:c.beat,bpm:c.bpm,meter:`${c.measure.numerator}/${c.measure.denominator}`,seconds:c.seconds,sample:c.sample});
  }
  writeFileSync(join(home,'cues.json'),JSON.stringify({times,duration:current.seconds},null,2));
  return {hook,tracks:t,times};
}
export async function muteProof(ctx) {
  const {call,inspect}=ctx;
  const {tracks}=await call('tracks');
  const four=tracks.slice(32);
  assert.deepEqual(four.map(t=>t.name),['White caps','Bell tree','Salt • gusts','Kites • reflection']);
  const label='Pull back the sky';
  await proposal(ctx,label,four.map(t=>({op:'track',track:t.id,muted:true})));
  const a=await measure(call,bar(15),bar(20)-bar(15),'a');
  const b=await measure(call,bar(15),bar(20)-bar(15),'b');
  assert.notEqual(a.rms_dbfs,b.rms_dbfs);
  for(const t of four){
    const before=a.tracks.find(p=>p.id===t.id),after=b.tracks.find(p=>p.id===t.id);
    assert.ok(before.peak_dbfs>-45&&after.peak_dbfs===-120,t.name);
  }
  const staged=await inspect();
  assert.equal(staged.variation.label,label);
  await call('discard');
  assert.ok(!(await inspect()).variation);
}
export async function bounce({call,revision},format='wav'){
  const result=await call('export',{name,format,sample_rate:48000});
  assert.equal(result.rendered_revision,revision());
  console.log(format,hash(readFileSync(result.path)));
  return result.path;
}
export async function finish(ctx){
  const {call,env,inspect,revision}=ctx;
  const {hook,tracks}=await verifyScore(ctx);
  await call('select',{track:tracks[0].id,clip:hook.id,notes:[],panel:'notes'});
  const s=await inspect();
  assert.equal(s.selection.clip,hook.id);
  const files=await call('files');
  assert.equal(files.root,env.CADENCE_HOME);
  assert.ok(!files.projects.length);
  const save=await call('save',{name});
  assert.equal(save.saved_revision,revision());
  assert.equal(save.media_folder,null);
  const project=save.path;
  console.log('Cadence',project,hash(readFileSync(project)));
  await bounce(ctx,'midi');
  const wav=await bounce(ctx);
  return {project,wav};
}
export async function reopen(exe,project,wav) {
  return await session(exe,async ctx=>{
    const {first,call,env}=ctx;
    assert.equal(first.name,'Untitled');
    assert.ok(!first.dirty&&!first.variation);
    const root=(await call('files')).root;
    assert.equal(root,env.CADENCE_HOME);
    const dir=join(root,'projects');
    mkdirSync(dir,{recursive:true});
    copyFileSync(project,join(dir,basename(project)));
    const files=await call('files');
    assert.equal(files.projects.length,1);
    assert.deepEqual((await ctx.inspect()).selection,first.selection);
    await call('open',{name});
    await verifyScore(ctx);
    const repeat=await bounce(ctx);
    assert.ok(readFileSync(wav).equals(readFileSync(repeat)),'Fresh-profile WAV differs');
    await muteProof(ctx);
    console.log('Exact reopen and omissions verified.');
  });
}
