import {resolve} from 'node:path'
import {spawn} from 'node:child_process'
import {createInterface} from 'node:readline'

async function connect(binary) {
  const proc = spawn(binary, ['mcp'], {stdio: ['pipe', 'pipe', 'inherit']})
  let problem
  proc.once('error',e=>{problem=e})
  proc.stdin.once('error',e=>{problem??=e})
  const lines = createInterface({input:proc.stdout})[Symbol.asyncIterator]()
  const close = () => proc.stdin.end()
  let id = 0, revision
  function notify(method,params={}) {
    proc.stdin.write(JSON.stringify({jsonrpc:'2.0',method,params})+'\n')
  }
  async function rpc(method,params={}) {
    const req = {jsonrpc:'2.0',id:++id,method,params}
    proc.stdin.write(JSON.stringify(req)+'\n')
    for (;;) {
      const {done,value} = await lines.next()
      if(done) throw problem??Error('Bridge closed')
      const res = JSON.parse(value)
      if(res.id!==req.id) continue
      if(res.error) throw Error(JSON.stringify(res.error))
      return res.result
    }
  }
  async function call(op,args={}) {
    const params = {name:'cadence_'+op,arguments:{if_revision:revision,...args}}
    const r = await rpc('tools/call',params)
    const text = r.content.find(c=>c.type==='text')?.text
    if(r.isError) throw Error(`${op}: ${text}`)
    const reply = JSON.parse(text)
    if(reply.ok===false) throw Error(`${op}: ${reply.error}`)
    const data = reply.data??reply
    revision=reply.revision??revision
    return data
  }
  try {
    const info = await rpc('initialize',{protocolVersion:'2025-11-25',clientInfo:{name:'Six Forty-Six',version:'1.0.0'},capabilities:{}})
    notify('notifications/initialized')
    return {rpc,call,close,info,get revision(){return revision}}
  } catch(e) {close(); throw e}
}

const [studio,mode,...extra]=process.argv.slice(2)
if(!studio||extra.length||(mode&&mode!=='--stage')){
  console.error('node encore.mjs /path/to/cadence [--stage]')
  process.exit(2)
}
const c=await connect(resolve(studio))
const {call}=c
const requireState=(ok,why)=>{if(!ok)throw new Error(why)}
const note=([start,pitch,length,velocity])=>({start,pitch,length,velocity})
const label='Other window — Passenger sings first'
try{
  const live=await call('inspect')
  requireState(live.name==='Six Forty-Six'&&live.length===184&&live.bpm===100,'Open Six Forty-Six in Cadence first.')
  requireState(!live.variation&&!live.transport.playing&&!live.transport.recording&&!live.dragging,'Finish the pending take or edit, then stop transport.')
  const state=await call('status')
  const lead=state.tracks.find(t=>t.name==='06:46  /  Throat')
  const singer=state.tracks.find(t=>t.name==='Passenger  /  Ah')
  const hook=lead?.clips.find(k=>!k.start&&k.length===16&&k.name==='Six, four, six')
  requireState(hook&&singer&&!lead.muted&&!singer.muted&&!live.dirty,'Open the unmodified Six Forty-Six from Songbook, with Throat and Passenger unmuted.')
  const phrase=await call('inspect',{clip:hook.id})
  const voice=await call('track',{track:singer.id})
  const vowels=voice.automation.find(a=>a.param==='morph')?.points
  requireState(phrase.total===20&&!phrase.muted&&phrase.notes.slice(0,4).map(n=>n[3]).join()==='78,74,77,78','Expected the original 6–4–6 hook.')
  requireState(voice.patch.graph?.name==='Missing Passenger'&&voice.clips.every(k=>k.start>=16)&&vowels?.[0]?.beat===0&&vowels?.[1]?.beat===48,'Expected clear space and the original passenger circuit.')
  const notes=phrase.notes.map(([,start,length,pitch,velocity])=>({start,length,pitch,velocity}))
  const sung=notes.filter(n=>n.start<8&&n.length>.11).map(n=>({
    start:n.start+.028,pitch:n.pitch-12,length:n.length,velocity:Math.min(.84,n.velocity*.942)
  }))
  sung.push(...[[10.555,66,.375,.552],[11.112,64,.283,.462],[11.599,62,.243,.434],[12.249,61,1.17,.558],[14.079,56,.601,.495]].map(note))
  const whistle=[[1.062,81,.18,.46],[3.406,81,.175,.524],[3.787,78,.29,.472],[6.314,76,.255,.565],[6.646,73,.334,.509],[7.578,71,.268,.468]].map(note)
  const points=[[0,.185],[1.161,.11],[1.589,.86],[1.914,.938],[2.54,.225],[3.701,.168],[4.191,.722],[5.019,.663],[5.23,.22],[6.895,.414],[7.561,.712],[10.547,.198],[11.571,.804],[12.308,.265],[14.234,.632],[16,vowels[0].value+(vowels[1].value-vowels[0].value)/3]]
  const edits=[
    {op:'replace_notes',clip:hook.id,notes:whistle.concat(notes.filter(n=>n.start>=8))},
    {op:'add_clip',track:singer.id,start:0,length:16,name:'Other window',notes:sung},
    {op:'automate',track:singer.id,param:'morph',points:points.map(([beat,value])=>({beat,value})).concat(vowels.slice(1))}
  ]
  console.log(`Bars 1–4: ${sung.length} sung notes, ${whistle.length} new whistle replies, EE → AH → EE. The rest of the arrangement stays put.`)
  if(!mode)console.log('Read-only. Append --stage to offer one reversible B.')
  else{
    await call('propose',{label,edits})
    for(const side of ['a','b']){
      await call('compare',{side})
      const {analysis:a,revision,variation}=await call('listen',{start:0,beats:16})
      requireState(revision===c.revision&&variation?.side===side&&variation.label===label,'Take changed during comparison.')
      console.log(`${side.toUpperCase()} · ${a.peak_dbfs.toFixed(2)} dBFS peak · ${a.rms_dbfs.toFixed(2)} dBFS RMS · ${a.clipped_samples} clipped`)
    }
    console.log('B staged. Try A / B from the beginning, then Keep or Discard in Cadence. Nothing saved or played.')
  }
}catch(error){
  console.error(error.message)
  process.exitCode=1
}finally{
  c.close()
}
