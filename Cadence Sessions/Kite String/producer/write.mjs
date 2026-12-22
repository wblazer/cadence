import assert from 'node:assert/strict';
import {score,name,bar} from './kite.mjs';

export default async function write({first,inspect,call}) {
  assert.equal(first.name,'Untitled');
  assert.equal(first.dirty,false);
  assert.equal(first.track_count,1);
  assert.equal(first.selected_clip.notes,0);
  assert.equal(first.selected_track.id,first.selection.track);
  assert.equal(first.selected_clip.id,first.selection.clip);
  assert.ok(!first.variation);
  const s=score(first);
  console.log(s.parts.length,'strips,',s.clips.length,'clips,',s.edits.length,'edits');
  assert.deepEqual((await inspect()).selection,first.selection);
  const report=await call('edit',{label:'Kite String • 64 bars',edits:s.edits});
  console.log(JSON.stringify(report).slice(0,320));
  const state=await inspect();
  assert.equal(state.name,name);
  assert.equal(state.track_count,s.parts.length);
  assert.equal(state.length,bar(65));
  assert.equal(state.bars,64);
  const overview=await call('tracks');
  assert.ok(!overview.voice_warning);
  const hook=await call('clip',{clip:s.hook.id});
  assert.equal(hook.notes.length,s.hook.notes.length);
  console.log('Hook',hook.id,hook.name,hook.notes.length,hook.performance.length);
  await call('select',{track:s.tacking.track,clip:s.tacking.id,panel:'notes',notes:[]});
  const target=await inspect();
  assert.equal(target.selection.clip,s.tacking.id);
  assert.equal(target.selection.track,s.tacking.track);
  assert.equal(target.selection.notes.length,0);
  return s;
}
