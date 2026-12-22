import {strict as assert} from 'node:assert';
import {bar} from './kite.mjs';

export async function phraseEdits(ctx,song) {
  const edits=[];
  const n=x=>Math.round(1e5*x)/1e5;
  for(const c of song.clips){
    if(c.id===song.tacking.id) continue;
    const b=Array.from({length:16},(_,i)=>i*4+1).find(k=>bar(k)===c.start);
    assert.ok(b);
    const span=bar(b+4)-bar(b);
    const args=[];
    for(const [i,note] of c.notes.entries()) {
      const next=c.notes.slice(i+1).find(q=>q.pitch===note.pitch);
      let gate=note.length;
      if(next && note.start+gate>next.start) gate=next.start-note.start-.029;
      if(c.track!==song.parts[34].id) gate=Math.min(gate,span-note.start-.005);
      if(n(gate)<note.length)args.push({op:'note',clip:c.id,note:note.id,length:n(gate)});
    }
    if(c.length>span&&c.track!==song.parts[34].id)args.push({op:'clip',clip:c.id,length:span});
    if(args.length) {
      const live=await ctx.call('clip',{clip:c.id});
      assert.equal(live.name,c.name);
      assert.deepEqual(live.notes.map(q=>q.id).sort(),c.notes.map(q=>q.id).sort());
      edits.push(...args);
    }
  }
  return edits;
}
