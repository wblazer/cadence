import {strict as assert} from 'node:assert';
import {bar,name} from './kite.mjs';
import {fx,eq,cut} from './voices.mjs';

export const mixName='Crosswind • leave the reed a window';
export async function proposal({call,inspect},label,edits) {
  const s=await inspect();
  assert.equal(s.name,name);
  assert.ok(!s.variation && !s.selection.notes.length);
  const selected=await call('clip',{clip:s.selection.clip});
  assert.equal(selected.name,s.selected_clip.name);
  assert.equal(selected.notes.length,s.selected_clip.notes);
  assert.deepEqual((await inspect()).selection,s.selection);
  await call('propose',{label,edits});
  const v=await call('variation');
  const staged=(await inspect()).variation;
  assert.equal(staged.label,label);
  assert.equal(staged.side,'b');
  assert.equal(v.edits.length,edits.length);
  console.log('Take:',staged.label,v.cue);
}
export async function accept({call,inspect},label) {
  const before=await inspect();
  assert.equal(before.variation.label,label);
  assert.equal(before.variation.side,'b');
  await call('keep');
  const h=await call('history');
  assert.equal(h.edits[0].label,label);
  assert.equal(h.edits[0].author,'agent');
}
export async function crosswind(ctx,s) {
  const {call}=ctx;
  const t=(await call('tracks')).tracks;
  assert.deepEqual(t.map(r=>[r.id,r.name]),s.parts.map(p=>[p.id,p.name]));
  const [
    kite,reed,glass,cedar,brass,line,keys,chop,nylon,cuatro,wind,violas,bows,cello,pizz,
    timber,bass,fret,weight,kick,boom,rim,snare,clap,dust,hat,steam,sand,palm,stick,tom,ride,wash,metal,air,halo
  ]=s.parts.map(p=>p.id);
  const edits=[];
  const strip=(track,gain,pan,reverb,delay)=>edits.push({op:'track',track,gain,pan,reverb,delay});
  const chain=(track,...effects)=>edits.push({op:'inserts',track,effects});
  const patch=(track,patch)=>edits.push({op:'patch',track,patch});
  const rideGain=(track,points)=>edits.push({op:'automate',track,param:'gain',points:points.map(([b,value])=>({beat:bar(b),value}))});
  strip(kite,.99,-.038,.37);
  chain(kite,cut(209),fx('chorus',.24,.26,.37,.29),eq(886,-1.67),eq(2130,1.7));
  strip(reed,.87,.139,.39,.37);
  strip(glass,.89,.59,.52,.58);
  strip(cedar,.78,0,.45,.24);
  strip(brass,.66,-.56,.32,.13);
  strip(line,.84,-.23,.39,.22);
  strip(keys,.605,-.42,.33,.125);
  strip(chop,.77,.56,.36,.22);
  chain(chop,cut(263),fx('chorus',.28,.4,.61,.21));
  strip(nylon,.77,-.7,.31,.14);
  rideGain(nylon,[[1,.81],[9,.77],[17,.76],[29,.73],[32,.59],[41,.59],[57,.76],[64,.73]]);
  strip(cuatro,.63,.69,.37,.21);
  chain(cuatro,fx('tape',.76,.28,.91,.015));
  strip(wind,.67,0,.42);
  strip(violas,.86,-.54,.35);
  strip(bows,undefined,.63,.42);
  strip(cello,.83,.09,.32);
  strip(pizz,.81,.63,.28,.19);
  strip(timber,.784);
  strip(bass,.64);
  patch(bass,{layer_mix:.33});
  strip(fret,.82,.11,.2);
  strip(weight,.565);
  strip(kick,.645);
  strip(boom,.54);
  patch(boom,{morph:.16,tone:.63});
  strip(rim,.8,-.21,.29);
  strip(snare,.655,.058,.23);
  chain(snare,eq(3050,-1.38,.68),eq(9800,-1.73,.6));
  strip(clap,.78,-.35,.4,.15);
  strip(dust,.6,.39);
  strip(hat,.94,.48);
  strip(steam,.83,-.5);
  strip(sand,.86,-.57);
  strip(palm,.62,.47);
  strip(stick,.81,-.54);
  strip(tom,.635,.25);
  strip(ride,.576,.54);
  strip(wash,.67,-.35);
  strip(metal,.69,.58);
  strip(air,.77);
  strip(halo,.715,-.38,.62,.61);
  chain(undefined,eq(296,-1.18),eq(1860,1.42,.68),eq(9480,-.9,.7),
    fx('compressor',.61,.362,.42,.38),fx('tape',1,.122,.97,0));
  edits.push({op:'master',gain:.993});
  await proposal(ctx,mixName,edits);
}
