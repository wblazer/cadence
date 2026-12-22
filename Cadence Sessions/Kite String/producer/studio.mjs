import { strict as assert } from 'node:assert';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { mkdtempSync, existsSync, appendFileSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { setTimeout as pause } from 'node:timers/promises';
import { createHash } from 'node:crypto';

export const hash = data => createHash('sha256').update(data).digest('hex');

export function privateStudio(exe) {
  const home = mkdtempSync(join(tmpdir(), 'kite-'));
  const env = { HOME:home, CADENCE_HOME:join(home, 'studio'),
    CADENCE_SOCKET:join(home, 'studio.sock'), XDG_RUNTIME_DIR:home,
    XDG_CONFIG_HOME:join(home, 'config'), XDG_DATA_HOME:join(home, 'data'),
    XDG_CACHE_HOME:join(home, 'cache'), RAYON_NUM_THREADS:'2', DISABLE_RTKIT:'1',
    LD_LIBRARY_PATH:process.env.LD_LIBRARY_PATH || '', PATH:process.env.PATH };
  mkdirSync(env.CADENCE_HOME, {mode:0o700});
  const proc = spawn(resolve(exe), ['--serve','--blank','--silent'], { env, stdio:'inherit' });
  return { exe:resolve(exe), home, env, proc };
}

export async function connect({exe, env, home, proc}, run) {
  assert.equal(env.CADENCE_SOCKET, join(home,'studio.sock'));
  for (let i=0; i<200 && !existsSync(env.CADENCE_SOCKET); i++) {
    if (proc && proc.exitCode !== null) throw Error('Studio terminated');
    await pause(25);
  }
  assert.ok(existsSync(env.CADENCE_SOCKET), 'No private studio');
  const mcp = spawn(exe, ['mcp'], { env, stdio:['pipe','pipe','inherit'] });
  const ended = once(mcp,'close');
  const lines = createInterface({input:mcp.stdout})[Symbol.asyncIterator]();
  let id = 0, rev;
  const put = obj => {
    const data = JSON.stringify({jsonrpc:'2.0', ...obj});
    assert.ok(Buffer.byteLength(data)<1048576, 'Request exceeds the live guard');
    mcp.stdin.write(data+'\n');
    return data;
  };
  const log = obj => appendFileSync(join(home,'session.jsonl'),
    JSON.stringify(obj).replaceAll(home,'<private>')+'\n');
  async function rpc(method,params={}) {
    const sent = put({method,id:++id,params});
    const {value,done} = await lines.next();
    assert.ok(!done, `Disconnected during ${method}`);
    const r = JSON.parse(value);
    assert.equal(r.id,id);
    if (r.error) throw Error(JSON.stringify(r.error));
    return { result:r.result, bytes:Buffer.byteLength(sent), sha256:hash(sent) };
  }
  async function call(op,args={}) {
    const request = {name:`cadence_${op}`, arguments:{...args,if_revision:op==='describe'?undefined:rev}};
    const {result,bytes,sha256} = await rpc('tools/call',request);
    const payload = JSON.parse(result.content[0].text);
    if (op==='describe' && !result.isError) return payload;
    const {ok,revision,error,data} = payload;
    const {edits,source,...inputs} = request.arguments;
    const summary = {op, ...inputs, edits:edits?.length, bytes,sha256,ok,revision};
    if (result.isError || !ok) {
      log({...summary,error});
      throw Error(`${op} revision ${rev}: ${error}`);
    }
    rev = revision;
    let receipt = data;
    if (op==='inspect' && data.transport) {
      receipt = {project:data.name,selection:data.selection,variation:data.variation,
        next_id:data.next_id,track:data.selected_track?.name,clip:data.selected_clip?.name,
        stopped:!data.transport.playing};
    } else if (op==='listen') {
      assert.equal(data.revision,revision);
      receipt = {...data,analysis:{...data.analysis,
        tracks:data.analysis.tracks.filter(t=>t.peak_dbfs > -90)}};
    } else if (op==='clip') {
      receipt = {id:data.id,name:data.name,notes:data.notes.length,points:data.performance?.length};
    } else if (JSON.stringify(data)?.length>4500) {
      receipt = {sha256:hash(JSON.stringify(data))};
    }
    log({...summary,receipt});
    return data;
  }
  async function inspect() {
    const s = await call('inspect');
    assert.ok(!s.dragging && !s.editing_dialog && !s.transport.playing && !s.transport.recording);
    assert.equal(s.selection.notes.length,s.selected_note_count);
    assert.ok(s.transport.silent && !s.transport.device && !s.transport.midi.input && !s.transport.midi.output.port);
    return s;
  }
  try {
    const {result:info} = await rpc('initialize',{protocolVersion:'2025-11-25',
      capabilities:{},clientInfo:{name:'kite-string',version:'1.0'}});
    put({method:'notifications/initialized'});
    const {result:{tools}} = await rpc('tools/list');
    log({info,tools:tools.map(t=>t.name)});
    const first = await inspect();
    return await run({first,inspect,call,tools,home,env,revision:()=>rev});
  } finally {
    mcp.stdin.end();
    await ended;
  }
}

export async function session(exe,run) {
  const studio = privateStudio(exe);
  console.log('Private session:',studio.home);
  try { return await connect(studio,run); }
  finally {
    if (studio.proc.exitCode===null) {
      const exited = once(studio.proc,'exit');
      studio.proc.kill();
      await exited;
    }
  }
}
