const osc = (ratio, more={}) => ({kind:'osc',wave:'sine',ratio,...more});
const scale = (input,gain,bias=0) => ({kind:'scale', input,gain,bias});
const env = (attack,decay,sustain,release) => ({kind:'envelope',attack,decay,sustain,release});
const mul = (a,b) => ({kind:'multiply',a,b});
const sum = (a,b) => ({kind:'add',a,b});
const cv = source => ({kind:'control',source});
const noise = color => ({kind:'noise',color});
const bp = (input,hz,resonance,cutoff,octaves=1) => ({kind:'filter',input,mode:'bandpass',hz,resonance,cutoff,octaves});
const grid = (name,units,left=units.length,right) => ({name,nodes:units.map((unit,i)=>({id:i+1,unit})),left,right});

export const whistle = grid('Reed under paper', [
  cv('velocity'), cv('morph'), env(.001,.24,.12,.12), mul(3,1), mul(4,2),
  osc(2.006), mul(5,6), osc(1,{phase:7,index:.26}),
  noise('pink'), bp(9,2460,.43,2), env(.003,.09,.095,.085), mul(10,11),
  scale(12,.62), sum(8,13), osc(1.001,{wave:'triangle'}), scale(15,.26),
  sum(14,16), osc(2.996), scale(18,.18), mul(19,3), sum(17,20),
  osc(2.004), scale(22,.22), sum(21,23), scale(24,.8)
]);
export const tine = grid('Four nails in cedar',[
  env(.0003,.24,.09,.14), cv('velocity'), mul(1,2), osc(3.024), mul(3,4),
  osc(1,{phase:5,index:.094}), osc(4.027), mul(1,7), scale(8,.39), sum(6,9),
  osc(9.14), env(.0003,.053,0,.03), mul(11,12), scale(13,.34), sum(10,14),
  noise('white'), bp(16,2820,.44), mul(12,17), scale(18,.28), sum(15,19),
  osc(1,{detune:-6}),osc(1,{detune:8}),scale(21,.25),scale(22,.25),
  sum(20,23),sum(20,24)
],25,26);
export const spume = grid('Comb the sky',[
  noise('white'),noise('pink'),cv('morph'),cv('tone'),
  bp(1,164,.41,3,5.4),bp(2,260,.33,3,5.1),scale(5,.68),scale(6,1.45),
  mul(4,7),mul(4,8),sum(9,10),scale(11,.27),sum(9,12),sum(10,12)
],13,14);

export const fx=(kind,mix,amount,tone,time)=>({kind,mix,amount,tone,time,bypass:false});
export const cut=hz=>fx('low_cut',1,.24,Math.log2(hz/20)/7,.95);
export const eq=(hz,db,q=.87)=>fx('bell_eq',1,.5+db/30,Math.log2(hz/30)/9,Math.log2(q/.25)/5);
export const adsr=(attack,decay,sustain,release)=>({attack,decay,sustain,release});
export const vel=(amount,target='tone')=>({source:'velocity',target,amount});
export const drift=(amount,target='pan')=>({source:'random',target,amount});
export const silk=(tone,morph,attack,release)=>({
  ...adsr(attack,.7,.79,release),tone,morph,width:.91,motion:.24,lfo_rate:.47,
  layer:'synth',layer_mix:.27,wave_a:'saw',wave_b:'triangle',interval:0,detune:7,
  fm:.02,mods:[drift(.11),drift(.0021,'tune')]
});
