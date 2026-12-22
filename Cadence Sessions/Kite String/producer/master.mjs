import {accept,proposal} from './mix.mjs';
import {phraseEdits} from './phrase.mjs';
import {measure} from './tack.mjs';
import {bar} from './kite.mjs';

export const label='Open air • trim the pickups';
export async function stage(ctx,song) {
  const edits=await phraseEdits(ctx,song);
  const ride=(i,points)=>edits.push({op:'automate',track:song.parts[i].id,param:'gain',points:points.map(([b,value])=>({beat:bar(b),value}))});
  ride(0,[[1,.932],[5,.98],[13,.965],[15,.916],[16,.87],[17,1.021],[25,.98],[31,.934],[33,.9],[37,.86],[39,.91],[40,.88],[41,1.022],[47,.976],[54,.987],[55,.962],[56,.93],[57,.98],[61,.936],[63,.86],[65,.69]]);
  ride(6,[[1,.61],[5,.585],[13,.535],[16,.46],[17,.631],[24,.63],[25,.555],[31,.56],[33,.45],[41,.66],[49,.614],[55,.556],[57,.6],[61,.529],[64,.543],[65,.43]]);
  ride(12,[[1,.619],[5,.683],[9,.56],[13,.54],[16,.53],[17,.81],[24,.78],[32,.565],[33,.5],[37,.495],[40,.589],[41,.83],[49,.68],[55,.69],[57,.617],[61,.552],[65,.43]]);
  ride(15,[[1,.725],[5,.747],[9,.722],[13,.675],[16,.593],[57,.767],[61,.68],[65,.535]]);
  ride(18,[[33,.455],[35,.428],[37,.402],[40,.506]]);
  ride(19,[[1,.608],[5,.592],[12,.594],[15,.536],[16,.492],[17,.6],[31,.534],[33,.452],[37,.46],[39,.54],[41,.62],[53,.58],[57,.597],[61,.455]]);
  ride(3,[[33,.743],[36,.704],[37,.638],[39,.661],[40,.586],[41,.425]]);
  ride(25,[[5,.94],[13,.89],[17,1],[21,.95],[41,1],[49,.87],[57,.84]]);
  ride(27,[[1,.77],[12,.78],[16,.718],[23,.875],[25,.787],[31,.727],[37,.701],[45,.826],[53,.809],[57,.74],[64,.658]]);
  ride(28,[[1,.594],[8,.573],[14,.536],[17,.64],[27,.59],[35,.543],[39,.578],[45,.629],[57,.56],[61,.49]]);
  ride(29,[[1,.757],[9,.74],[16,.86],[19,.79],[35,.652],[39,.673],[40,.807],[61,.692]]);
  ride(30,[[1,.557],[13,.55],[16,.508],[17,.662],[31,.562],[33,.46],[39,.552],[41,.634],[49,.61],[57,.547]]);
  const duck=[];
  for (const {beat} of song.parts[20].events) {
    duck.push([beat-.031,.669],[beat+.016,.388],[beat+.113,.571],[beat+.206,.669]);
  }
  edits.push({op:'automate',track:song.parts[16].id,param:'gain',points:duck.map(([beat,value])=>({beat:Number(beat.toFixed(5)),value}))});
  await proposal(ctx,label,edits);
}
export async function choose(ctx) {
  for(const side of ['a','b']) await measure(ctx.call,bar(37),bar(41)-bar(37),side);
  await accept(ctx,label);
}
export default async function master(ctx,song){
  await stage(ctx,song);
  await choose(ctx);
}
