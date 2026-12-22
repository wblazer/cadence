import {strict as assert} from 'node:assert';
import {resolve} from 'node:path';
import {readFileSync} from 'node:fs';
import {session} from './studio.mjs';
import {reopen,finish} from './audit.mjs';
import write from './write.mjs';
import tack,{measure} from './tack.mjs';
import {crosswind,accept,mixName} from './mix.mjs';
import master from './master.mjs';

const [exe,project,wav]=process.argv.slice(2);
assert.ok(exe && (!!project===!!wav),'node replay.mjs /absolute/path/to/cadence [project reference.wav]');
if(project&&project!=='--check-score') {
  await reopen(resolve(exe),resolve(project),resolve(wav));
} else {
  const printed=await session(exe,async ctx=>{
    const s=await write(ctx);
    await tack(ctx);
    await crosswind(ctx,s);
    for(const side of ['a','b']) await measure(ctx.call,56,16,side);
    await accept(ctx,mixName);
    await master(ctx,s);
    if(project==='--check-score') {
      const saved=await ctx.call('save',{name:'Kite String'});
      assert.ok(readFileSync(wav).equals(readFileSync(saved.path)),'Score differs from reference');
      console.log('Byte-identical from a new session:',saved.path);
      return;
    }
    return await finish(ctx);
  });
  if(printed) {
    console.log(printed);
    await reopen(exe,printed.project,printed.wav);
  }
}
