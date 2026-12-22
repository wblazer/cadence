import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { withCadence } from "../examples/client.mjs";
import { checkBank, checkIdeas, checkPatches } from "./ideas-and-patches.mjs";
import { checkChords, checkRegions } from "./chords-and-regions.mjs";
import { checkMelody } from "./melody.mjs";
import { checkForm } from "./form.mjs";
import { checkExtensions } from "./extensions.mjs";
import { calibration, checkPlugins } from "./plugins.mjs";

const exe = resolve(process.argv[2] ?? "./cadence");
const root = mkdtempSync(join(tmpdir(), "cadence-test-"));
const home = join(root, "studio");
const env = { ...process.env, CADENCE_SOCKET: join(root, "live.sock"), CADENCE_HOME: home };
const opts = { env, timeout: 30000, encoding: "utf8", maxBuffer: 8 * 1024 * 1024 };
const cli = (...args) => JSON.parse(execFileSync(exe, ["ctl", ...args], opts));
let host;

async function start() {
  host = spawn(exe, ["--serve", "--silent"], { env, stdio: "inherit" });
  await once(host, "spawn");
  for (let i = 0; i < 100 && host.exitCode == null; i++) {
    const test = spawnSync(exe, ["ctl", "status"], opts);
    if (test.status === 0) return JSON.parse(test.stdout);
    await sleep(50);
  }
  throw Error("Silent studio did not become ready");
}

async function stop() {
  if (!host || host.exitCode != null || host.signalCode != null) return;
  const end = once(host, "exit");
  host.kill();
  await end;
}

function checkAudio(wav, preview = false, sound = true) {
  assert.equal(wav.toString("ascii", 0, 4), "RIFF");
  assert.equal(wav.toString("ascii", 8, 12), "WAVE");
  const chunks = {};
  for (let i = 12; i + 8 <= wav.length;) {
    const len = wav.readUInt32LE(i + 4);
    assert(i + 8 + len <= wav.length);
    chunks[wav.toString("ascii", i, i + 4)] = wav.subarray(i + 8, i + 8 + len);
    i += 8 + len + len % 2;
  }
  const fmt = chunks["fmt "];
  const width = fmt.readUInt16LE(14) / 8;
  const format = fmt.readUInt16LE(0) === 65534 ? fmt.readUInt16LE(24) : fmt.readUInt16LE(0);
  const channels = preview ? 1 : 2;
  const rate = preview ? 24000 : 48000;
  assert.equal(fmt.readUInt16LE(2), channels);
  assert.equal(fmt.readUInt32LE(4), rate);
  assert([1, 3].includes(format));
  const frames = chunks.data.length / (width * channels);
  assert(Number.isInteger(frames));
  if (preview) {
    assert.equal(format, 1);
    assert.equal(width, 2);
    assert(frames > 0 && frames <= rate * 6);
  } else {
    assert(frames >= rate * 4);
  }
  let peak = 0;
  for (let i = 0; i < chunks.data.length; i += width) {
    const value = format === 3
      ? chunks.data.readFloatLE(i)
      : chunks.data.readIntLE(i, width) / 2 ** (width * 8 - 1);
    peak = Math.max(peak, Math.abs(value));
  }
  if (sound) assert(peak > 0.001 && peak <= 1);
  else assert.equal(peak, 0);
  return { frames, peak: +peak.toFixed(4), bytes: wav.length };
}

async function sdkRoundTrip(prefix, preview, args) {
  const load = createRequire(resolve(prefix, "index.js"));
  const { Client } = load("@modelcontextprotocol/sdk/client/index.js");
  const { StdioClientTransport } = load("@modelcontextprotocol/sdk/client/stdio.js");
  const sdk = new Client({ name: "cadence-check", version: "1" }, { capabilities: {} });
  try {
    await sdk.connect(new StdioClientTransport({ command: exe, args: ["mcp"], env }));
    const { tools } = await sdk.listTools();
    assert(tools.some(t => t.name === "cadence_listen" && t.annotations.readOnlyHint));
    const heard = await sdk.callTool({ name: "cadence_listen", arguments: args });
    assert.equal(heard.content[0].type, "text");
    assert.equal(heard.content[1].type, "audio");
    assert.deepEqual(Buffer.from(heard.content[1].data, "base64"), preview);
    console.log("Official MCP SDK: stdio discovery + byte-identical audio OK");
  } finally {
    await sdk.close();
  }
}

function modernRoundTrip(revision) {
  const _meta = {
    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
    "io.modelcontextprotocol/clientInfo": { name: "cadence-check", version: "1" },
    "io.modelcontextprotocol/clientCapabilities": {},
  };
  const input = [
    { id: "discover", method: "server/discover", params: { _meta } },
    { id: "inspect", method: "tools/call", params: { _meta, name: "cadence_inspect" } },
  ].map(message => JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n").join("");
  const output = execFileSync(exe, ["mcp"], { ...opts, input });
  const [discovery, inspect] = output.trim().split("\n").map(line => JSON.parse(line).result);
  assert(discovery.supportedVersions.includes("2026-07-28"));
  assert.equal(inspect.resultType, "complete");
  assert.equal(JSON.parse(inspect.content[0].text).revision, revision);
}

async function vocabulary(call, index) {
  const { data: library } = await call("library");
  const current = await call("inspect");
  const loaded = await call("song", { name: library.songs[0].name, if_revision: current.revision });
  const blank = await call("new", { name: "Vocabulary", if_revision: loaded.revision });
  const track = blank.data.next_id;
  const clip = track + 1;
  const note = clip + 1;
  const edits = [
    { op: "tempo", bpm: 108 }, { op: "rename", name: "Overpass" },
    { op: "length", beats: 48 }, { op: "loop", start: 0, end: 32, enabled: true },
    { op: "tempo_point", beat: 16, bpm: 144, ramp: true },
    { op: "meter", beat: 8, numerator: 7, denominator: 8 },
    { op: "remove_tempo", beat: 16 }, { op: "remove_meter", beat: 8 },
    { op: "time_map", bpm: 108, map: { tempos: [{ beat: 16, bpm: 144, ramp: true }], meters: [{ beat: 8, numerator: 7, denominator: 8 }] } },
    { op: "swing", amount: 0.2 }, { op: "metronome", enabled: false }, { op: "master", gain: 0.78 },
    { op: "add_track", id: track, name: "Lift", instrument: "keys" },
    { op: "plugin_rack", track, plugins: [] },
    { op: "preset", track, name: library.presets[0].name },
    { op: "patch", track, patch: { layer: "bell", layer_mix: 0.3, mods: [{ source: "velocity", target: "tone", amount: 0.25 }] } },
    { op: "track", track, gain: 0.76, pan: -0.2 },
    { op: "inserts", track, effects: [{ kind: "drive" }, { kind: "delay", mix: 0.1 }] },
    { op: "automate", track, param: "pan", points: [{ beat: 0, value: -0.8 }, { beat: 8, value: 0.1 }] },
    { op: "add_clip", track, id: clip, name: "Arc", start: 0, length: 8 },
    { op: "midi_route", track, clip, channel: 3 },
    { op: "midi_learn", track, channel: 3, cc: 21, param: "tone" },
    { op: "performance", clip, points: [{ beat: 0, state: { bend: 4096 } }, { beat: 1, state: {} }] },
    { op: "performance_range", clip, controller: "expression", start: 2, end: 3, points: [{ beat: 2, value: 58 }] },
    { op: "add_notes", clip, notes: [{ start: 0, length: 1, pitch: 70 }] },
    { op: "replace_notes", clip, notes: [0, 1, 2].map(i => ({ id: note + i, pitch: 60 + i, start: i + 0.03, length: 0.5 })) },
    { op: "remove_notes", clip, notes: [note + 2] },
    { op: "note", clip, note, pitch: 65 },
    { op: "transpose", clip, semitones: 7 },
    { op: "quantize", clip, grid: 0.25, strength: 0.9 },
    { op: "humanize", clip, timing: 0.015, velocity: 0.04, seed: 51 },
    { op: "reverse", clip }, { op: "velocity", clip, velocity: 0.6 },
    { op: "duplicate_clip", clip, start: 16, id: note + 3 },
    { op: "clip", clip: note + 3, name: "Arc II", start: 20 },
    { op: "split", clip: note + 3, beat: 24, id: note + 4 },
    { op: "remove_clip", clip: note + 4 },
    { op: "arrange", clips: [clip, note + 3], action: { kind: "mute", muted: false } },
    { op: "duplicate_track", track, id: note + 5 },
    { op: "move_track", track: note + 5, index: 0 },
    { op: "remove_track", track: note + 5 },
    { op: "add_bus", tracks: [track], id: note + 20, name: "Lift Group" },
    { op: "output", track, target: note + 20 },
    { op: "send", track, target: blank.data.selection.track, db: -18, pre: true },
    { op: "duck", track: note + 20, sidechain: { source: track } },
  ];
  const take = { op: "launch_take", runs: [{ clip, start: 0, end: 12 }], end: 12 };
  const comp = { op: "comp", action: { kind: "add", mute: true } };
  assert.deepEqual([...edits, take, comp].map(e => e.op).sort(), [...index.edits].sort());
  const batch = await call("edit", { label: "Across all editors", if_revision: blank.revision, edits });
  assert.equal(batch.data.undo.label, "Across all editors");
  assert.equal(batch.data.undo.author, "agent");
  const map = await call("conductor", { bar: 4, sample_rate: 48000 });
  assert.equal(map.data.beat, 11.5);
  assert.equal(map.data.bpm, 133.875);
  assert.equal(map.revision, batch.revision);
  assert.equal((await call("project")).data.name, "Overpass");
  const sound = (await call("track", { track })).data;
  assert.equal(sound.inserts[1].kind, "delay");
  assert.equal(sound.clips.length, 2);
  assert.equal(sound.patch.layer, "bell");
  assert.equal(sound.routing.output, note + 20);
  assert.equal(sound.routing.sends[0].db, -18);
  const bus = (await call("track", { track: note + 20 })).data;
  assert.equal(bus.routing.duck.source, track);
  assert.equal((await call("clip", { clip })).data.performance[0].state.bend, 4096);
  for (const op of ["inspect", "clip"]) {
    const page = (await call(op, { clip, offset: 2, limit: 1 })).data;
    assert.equal(page.performance[0].state.expression, 58);
    assert.equal(page.performance_next_offset, 3);
    assert.equal(page.next_offset, null);
    assert.equal(page.notes.length, 0);
  }
  const notes = (await call("clip", { clip })).data.notes;
  assert.equal(notes.length, 2);
  assert.equal(notes.find(n => n.id === note).pitch, 72);
  const group = await call("select_clips", { clips: [clip, note + 3], anchor: note + 3 });
  assert.deepEqual(group.data.clips, [note + 3, clip]);
  assert.equal(group.revision, batch.revision);
  await call("select", { track, clip, notes: [note], panel: "notes" });
  await call("view", { grid: 0.25, beats: 16 });
  const scrolled = await call("view", { start: 16, track_offset: 1 });
  assert.equal(scrolled.data.follow, false);
  assert.equal(scrolled.data.track_offset, 1);
  const followed = await call("view", { follow: true, track_offset: 0 });
  assert.equal(followed.data.follow, true);
  assert.equal(followed.data.start, 0);
  const focus = (await call("inspect")).data;
  assert.deepEqual(focus.selection.notes, [note]);
  assert(focus.transport.silent);
  assert.equal(focus.transport.midi.record_clip, clip);
  assert.equal(focus.transport.midi.setup.mappings[0].cc, 21);
  assert(!focus.transport.midi.input);
  await call("preview", { track, pitch: 67, seconds: 0.1 });
  await call("panic");
  await call("record", { enabled: true, if_revision: batch.revision });
  await call("note_on", { track, pitch: 76, if_revision: batch.revision });
  await sleep(80);
  await call("note_off", { track, pitch: 76, if_revision: batch.revision });
  const recorded = await call("record", { enabled: false, if_revision: batch.revision });
  await call("stop");
  assert.equal((await call("clip", { clip })).data.notes.length, 3);
  const restored = await call("undo", { if_revision: recorded.revision });
  assert.equal((await call("clip", { clip })).data.notes.length, 2);
  const pending = await call("propose", {
    if_revision: restored.revision, label: "Test take", edits: [{ op: "tempo", bpm: 120 }],
  });
  await call("compare", { side: "a", if_revision: pending.revision });
  const intervening = cli("edit", "--if-revision", String(pending.revision), "tempo", "bpm=115");
  await assert.rejects(call("keep", { if_revision: pending.revision }), /stale/i);
  const latest = await call("inspect");
  assert.equal(latest.revision, intervening.revision);
  assert.equal(latest.data.bpm, 115);
  assert.equal(latest.data.variation, null);
  console.log(`All ${edits.length} edit kinds in one transaction, selection, view and silent key recording: OK`);
  const if_revision = latest.revision;
  const original = (await call("project")).data;
  const bank = await call("launcher", { if_revision });
  assert.equal(bank.data.active, false);
  assert(bank.data.pads.find(p => p.clip === clip)?.playable);
  const open = { action: { kind: "open" }, generation: bank.data.generation, if_revision };
  const jam = await call("launch", open);
  assert.equal(jam.data.phase, "ready");
  await assert.rejects(call("launch", open), /generation/i);
  await assert.rejects(call("export", { name: "During jam", format: "wav", if_revision }), /launcher owns/i);
  await assert.rejects(call("export", { range: "loop", preview: true, if_revision }), /launcher owns/i);
  const curve = { op: "performance_range", clip, controller: "bend", start: 0, end: 1, points: [] };
  for (const op of ["edit", "propose"]) {
    await assert.rejects(call(op, { if_revision, label: "Jam guard", edits: [curve] }), /launcher owns/i);
  }
  const back = await call("launch", { if_revision, generation: jam.data.generation, action: { kind: "back" } });
  assert.equal(back.data.active, false);
  assert.equal(back.revision, if_revision);
  await assert.rejects(call("edit", { if_revision, edits: [take, { op: "tempo", bpm: 100 }] }), /on its own/);
  const staged = await call("propose", { if_revision, label: "Scene performance", edits: [take] });
  const part = (await call("track", { track })).data;
  assert.deepEqual(part.clips.map(c => [c.start, c.length]), [[0, 8], [8, 4]]);
  assert.equal((await call("status")).data.transport.midi.record_clip, part.clips[0].id);
  assert.equal(part.clips[1].performance[0].state.bend, 4096);
  assert.deepEqual(part.routing, sound.routing);
  const crop = { if_revision: staged.revision, if_side: "b", range: "custom", start: 8, end: 10, format: "wav" };
  const plan = await call("export", { ...crop, preview: true });
  assert.equal(plan.data.bounce.side, "b");
  assert.equal(plan.data.bounce.tail_frames, 0);
  const excerpt = await call("export", { ...crop, name: "From the launcher" });
  assert.equal(excerpt.data.rendered_revision, staged.revision);
  assert.deepEqual(excerpt.data.bounce, plan.data.bounce);
  const cut = readFileSync(excerpt.data.path);
  assert.equal(cut.length, excerpt.data.bytes);
  assert.equal(cut.readUInt32LE(4) + 8, cut.length);
  const pcm = plan.data.bounce.frames * 6;
  assert.equal(plan.data.bounce.pcm_bytes, pcm);
  assert.equal(cut.toString("ascii", cut.length - pcm - 8, cut.length - pcm - 4), "data");
  assert.equal(cut.readUInt32LE(cut.length - pcm - 4), pcm);
  await call("compare", { side: "a" });
  await assert.rejects(call("export", { ...crop, preview: true }), /side changed/i);
  await call("discard", { if_revision: staged.revision });
  assert.deepEqual((await call("project")).data, original);
  console.log("Launcher: generation and export guards, isolated take, expression, MIDI pin, routing and discard: OK");
  const lead = await call("import", { name: "Spark.wav", if_revision: (await call("status")).revision });
  const donor = await call("import", { name: "Spark.wav", if_revision: lead.revision });
  comp.clip = lead.data.selection.clip;
  comp.action.take = donor.data.selection.clip;
  const proposal = { label: "Add a pass", edits: [comp], if_revision: donor.revision };
  await assert.rejects(call("edit", proposal), /propose/);
  const passes = await call("propose", proposal);
  assert.equal((await call("takes", { clip: comp.clip })).data.lane_count, 1);
  const pass = (await call("inspect", { clip: comp.clip, limit: 1 })).data;
  assert.equal(pass.take_lane_count, 1);
  assert.equal(pass.takes.lanes.length, 1);
  assert.equal(pass.takes_next_offset, null);
  assert.deepEqual((await call("clip", { clip: comp.clip, offset: 1 })).data.takes.lanes, []);
  const kept = await call("keep", { if_revision: passes.revision });
  const pads = (await call("launcher")).data.pads;
  assert.equal(pads.find(p => p.clip === comp.clip)?.playable, false);
  const run = { ...take, runs: [{ ...take.runs[0], clip: comp.clip }] };
  await assert.rejects(call("propose", { label: "Unprinted", if_revision: kept.revision, edits: [run] }), /print the comp/i);
  await call("undo", { if_revision: kept.revision });
  assert.equal((await call("takes", { clip: comp.clip })).data.lane_count, 0);
  console.log("Comp: proposal-only, read, launcher pad and launch take exclusions, undo: OK");
}

async function checkPrint(call) {
  const { revision, data: source } = await call("project");
  const track = source.tracks[0].id;
  const wait = async (job) => {
    for (let i = 0; i < 300; i++) {
      const status = await call("inspect");
      const print = status.data.print;
      assert.equal(print.job, job);
      if (!["rendering", "cancelling"].includes(print.state)) return status;
      await sleep(50);
    }
    throw Error(`Print job ${job} did not finish`);
  };
  await assert.rejects(call("print_track", { track }), /if_revision/);
  const start = await call("print_track", { track, if_revision: revision });
  assert.equal(start.data.include_release, true);
  await call("cancel_print", { job: start.data.job, if_revision: revision });
  const cancelled = await wait(start.data.job);
  assert.equal(cancelled.data.print.state, "cancelled");
  assert.equal(cancelled.revision, revision);
  assert.deepEqual((await call("project")).data, source);
  const next = await call("print_track", { track, if_revision: revision });
  const ready = await wait(next.data.job);
  const print = ready.data.print;
  assert.equal(print.state, "ready", print.error);
  const audio = (await call("track", { track: print.track })).data;
  assert.equal(audio.print_source, track);
  assert.equal(audio.muted, false);
  assert.equal((await call("clip", { clip: print.clip })).data.media.frame_count, next.data.frames);
  const back = await call("return_to_source", {
    track: print.track, source: track, if_revision: ready.revision,
  });
  assert.equal(back.data.print.state, "restored");
  assert.equal((await call("track", { track })).data.muted, false);
  assert.equal((await call("track", { track: print.track })).data.muted, true);
  const undo = await call("undo", { if_revision: back.revision });
  await call("undo", { if_revision: undo.revision });
  assert.deepEqual((await call("project")).data, source);
  console.log("Print: cancellation, complete mapped release, source switch and exact undo OK");
}

try {
  await withCadence(exe, async ({ rpc, info, call: invoke }) => {
    const covered = new Set();
    async function call(op, args) {
      const result = await invoke(op, args);
      covered.add(`cadence_${op}`);
      return result;
    }
    assert.equal(info.protocolVersion, "2025-11-25");
    const { tools } = await rpc("tools/list");
    const index = await call("describe");
    const names = tools.map(t => t.name);
    for (const op of index.commands) assert(names.includes(`cadence_${op}`));
    await assert.rejects(call("status"), /Launch Cadence/);
    calibration(home);
    const initial = await start();
    const live = await call("status");
    const focus = await call("inspect");
    assert.equal(initial.revision, live.revision);
    const trackPage = await call("tracks", { offset: 0, limit: 1, if_revision: live.revision });
    assert.equal(trackPage.revision, live.revision);
    assert.equal(trackPage.data.total, live.data.tracks.length);
    assert.equal(trackPage.data.tracks.length, 1);
    assert.equal(trackPage.data.tracks[0].id, live.data.tracks[0].id);
    assert.equal(trackPage.data.next_offset, trackPage.data.total > 1 ? 1 : null);
    modernRoundTrip(live.revision);
    assert.equal(focus.data.selected_clip.id, live.data.selection.clip);
    assert(!focus.data.tracks);
    const latency = [];
    for (let i = 0; i < 40; i++) {
      const start = performance.now();
      assert.equal((await call("status")).revision, live.revision);
      latency.push(performance.now() - start);
    }
    latency.sort((a, b) => a - b);
    console.log("MCP:", {
      tools: tools.length, edits: index.edits.length, listBytes: Buffer.byteLength(JSON.stringify(tools)),
      statusBytes: Buffer.byteLength(JSON.stringify(live)),
      inspectBytes: Buffer.byteLength(JSON.stringify(focus)),
      p50ms: +latency[19].toFixed(2), p95ms: +latency[37].toFixed(2),
    });
    const blank = await call("new", { name: "Bridge test", if_revision: live.revision });
    const { data: { selection: { track, clip } } } = await call("status");
    assert(track && clip);
    const silence = await call("listen", { start: 0, beats: 999 });
    assert.equal(silence.data.analysis.silent, true);
    assert.equal(silence.data.analysis.duration_seconds, 12);
    assert.equal(silence.data.analysis.truncated, true);
    assert.equal(silence.data.variation, null);
    assert.equal(checkAudio(execFileSync(exe, ["ctl", "listen", "beats=999", "--wav"],
      { ...opts, encoding: null }), true, false).frames, 6 * 24000);
    const before = await call("edit", { label: "First light", if_revision: blank.revision, edits: [
      { op: "tempo", bpm: 120 },
      { op: "length", beats: 8 },
      { op: "loop", start: 0, end: 8, enabled: true },
      { op: "clip", clip, length: 8 },
      { op: "add_notes", clip, notes: [
        { pitch: 62, start: 0, length: 0.6, velocity: 0.7 },
        { pitch: 69, start: 1.5, length: 0.45, velocity: 0.55 },
        { pitch: 72, start: 2.25, length: 0.4, velocity: 0.68 },
      ] },
    ] });
    const original = cli("project").data;
    const page = (await call("inspect", { clip, limit: 2 })).data;
    assert.equal(page.notes.length, 2);
    assert.equal(page.next_offset, 2);
    assert.equal(page.notes[0][3], 62);
    const duet = fileURLToPath(new URL("../examples/duet.mjs", import.meta.url));
    const demo = (...args) => execFileSync(process.execPath, [duet, exe, ...args], opts);
    assert.match(demo(), /Read only/);
    assert.equal(cli("status").revision, before.revision);
    const announced = demo("--propose");
    assert.match(announced, /Take B staged/);
    assert.match(announced, /Answer peak/);
    assert.equal(cli("project").data.tracks.length, 2);
    const discarded = await call("discard", { if_revision: cli("status").revision });
    assert.deepEqual(cli("project").data, original);

    const { example: spark } = await call("describe", { operation: "graph" });
    const proposal = await call("propose", { label: "Spark", if_revision: discarded.revision, edits: [
      { ...spark, track },
      { op: "automate", track, param: "tone", points: [{ beat: 0, value: 0.2 }, { beat: 8, value: 0.8 }] },
    ] });
    assert.match(JSON.stringify((await call("variation")).data), /Spark/);
    const b = cli("project").data;
    assert.equal(b.tracks[0].patch.graph.name, "Spark");
    assert.equal(b.tracks[0].patch.graph.nodes.length, 2);
    const grid = await call("select", { track, panel: "grid" });
    assert.equal(grid.data.panel, "grid");
    const sound = (await call("inspect", { track })).data;
    assert.equal(sound.patch.graph.name, "Spark");
    assert.equal(sound.clips[0].notes, 3);
    const point = (await call("inspect")).data.transport.beat;
    const history = await call("history");
    const files = () => ["projects", "exports", "imports"].map(dir => readdirSync(join(home, dir)));
    const beforeFiles = files();
    const listen = args => rpc("tools/call", { name: "cadence_listen", arguments: args });
    const args = { start: 0, beats: 4, if_revision: proposal.revision };
    const metrics = await listen(args);
    assert.equal(metrics.isError, false, JSON.stringify(metrics.content[0]));
    assert.equal(metrics.content.length, 1);
    assert(!metrics.content[0].text.includes("wav_base64"));
    const { data: { analysis, revision, variation } } = JSON.parse(metrics.content[0].text);
    assert.equal(revision, proposal.revision);
    assert.deepEqual(variation, { label: "Spark", side: "b" });
    assert.equal(analysis.silent, false);
    assert.equal(analysis.duration_seconds, 2);
    assert.equal(analysis.frames, 96000);
    assert.equal(analysis.clipped_samples, 0);
    assert(analysis.peak_dbfs > analysis.rms_dbfs && analysis.peak_dbfs <= 0);
    assert(analysis.stereo && analysis.balance && analysis.tracks.length === 1);
    const withAudio = { ...args, audio: true };
    const heard = await listen(withAudio);
    assert.equal(heard.content.length, 2);
    assert(!heard.content[0].text.includes("wav_base64"));
    assert.equal(heard.content[1].type, "audio");
    assert.equal(heard.content[1].mimeType, "audio/wav");
    const preview = Buffer.from(heard.content[1].data, "base64");
    const sample = checkAudio(preview, true);
    assert.equal(sample.frames, 48000);
    assert.deepEqual(execFileSync(exe, ["ctl", "listen", "--wav", "start=0", "beats=4"],
      { ...opts, encoding: null }), preview);
    if (process.argv[3]) await sdkRoundTrip(process.argv[3], preview, withAudio);
    assert.equal((await call("inspect")).data.transport.beat, point);
    assert.deepEqual(await call("history"), history);
    assert.deepEqual(files(), beforeFiles);
    console.log("Listen:", {
      ...sample, peakDbfs: analysis.peak_dbfs, rmsDbfs: analysis.rms_dbfs,
      textBytes: Buffer.byteLength(metrics.content[0].text),
    });
    await call("seek", { beat: 1 });
    await call("play");
    await sleep(150);
    const at = (await call("status")).data.transport.beat;
    assert(at > 1);
    const a = cli("compare", "side=a");
    assert.equal(a.revision, proposal.revision);
    assert.deepEqual(cli("project").data, original);
    const alternate = await listen(withAudio);
    assert.deepEqual(JSON.parse(alternate.content[0].text).data.variation, { label: "Spark", side: "a" });
    assert.notEqual(alternate.content[1].data, heard.content[1].data);
    await call("compare", { side: "b", if_revision: proposal.revision });
    await call("pause");
    assert(cli("status").data.transport.beat >= at);
    const kept = await call("keep", { if_revision: proposal.revision });
    await assert.rejects(call("undo", { if_revision: proposal.revision }), /stale/i);
    assert.deepEqual(cli("project").data, b);
    const undo = cli("undo", "--if-revision", String(kept.revision));
    assert.deepEqual(cli("project").data, original);
    const redo = await call("redo", { if_revision: undo.revision });
    assert.deepEqual(cli("project").data, b);
    const rejected = await rpc("tools/call", { name: "cadence_edit", arguments: {
      if_revision: redo.revision, edits: [{ op: "tempo", bpm: 80 }, { op: "master", gain: 5 }],
    } });
    assert.equal(rejected.isError, true);
    assert.deepEqual(cli("project").data, b);
    console.log("Duet, A/B at live position, keep, stale rejection, undo/redo and atomic rollback: OK");

    await assert.rejects(call("save", { name: "../outside" }), /not a path/);
    await call("save", { name: "Spark", if_revision: redo.revision });
    await assert.rejects(call("save", { name: "Spark" }), /exist/i);
    await call("export", { name: "Spark", format: "wav", sample_rate: 48000 });
    await call("export", { name: "Spark", format: "midi" });
    const wav = join(home, "exports", "Spark.wav");
    const mid = join(home, "exports", "Spark.mid");
    const stems = { name: "Spark", format: "stems", sample_rate: 48000 };
    const transfer = await call("export", stems);
    assert.equal(transfer.data.path, join(home, "exports", "Spark.zip"));
    assert.equal(transfer.data.rendered_revision, redo.revision);
    const { manifest } = transfer.data;
    assert.equal(manifest.stem_encoding, "float32");
    assert.equal(manifest.reference_encoding, "pcm24");
    assert.equal(manifest.sample_rate, 48000);
    assert.equal(manifest.tracks[0].id, track);
    assert.equal(manifest.frames, checkAudio(readFileSync(wav)).frames);
    assert(!JSON.stringify(manifest).includes(home));
    assert((await call("files")).data.exports.includes("Spark.zip"));
    await assert.rejects(call("export", stems), /exist/i);
    await assert.rejects(call("export", { ...stems, overwrite: true }), /if_revision/);
    await assert.rejects(call("export", { ...stems, overwrite: true, if_revision: proposal.revision }), /stale/i);
    assert.equal(readFileSync(mid).toString("ascii", 0, 4), "MThd");
    console.log("Export:", { ...checkAudio(readFileSync(wav)), midiBytes: readFileSync(mid).length,
      stems: manifest.tracks.length, returns: manifest.returns.length });
    const last = await call("status");
    await stop();
    await assert.rejects(call("status"), /Launch Cadence/);
    const restarted = await start();
    await assert.rejects(call("open", { name: "Spark", if_revision: last.revision }), /stale/i);
    const opened = await call("open", { name: "Spark", if_revision: restarted.revision });
    assert.deepEqual(cli("project").data, b);
    copyFileSync(mid, join(home, "imports", "Spark.mid"));
    copyFileSync(wav, join(home, "imports", "Spark.wav"));
    const midi = await call("import", { name: "Spark.mid", if_revision: opened.revision });
    const audio = await call("import", { name: "Spark.wav", if_revision: midi.revision });
    assert(cli("project").data.tracks.length >= 3);
    assert((await call("files")).data.exports.includes("Spark.wav"));
    console.log("Scoped save, no-clobber, reconnect, reopen and WAV/MIDI import: OK");
    const stretch = await call("stretch", { clip: audio.data.selection.clip, semitones: 3, seconds: 12, if_revision: audio.revision });
    const cancel = await call("cancel_stretch", { job: stretch.data.job, if_revision: audio.revision });
    assert.equal(cancel.data.state, "cancelling");
    let state = await call("status");
    for (let i = 0; i < 100 && state.data.stretch.state === "cancelling"; i++) {
      await sleep(20);
      state = await call("status");
    }
    assert.equal(state.data.stretch.state, "cancelled");
    assert.equal(state.revision, audio.revision);
    assert.equal(state.data.variation, null);
    console.log("Stretch cancellation leaves the original revision and no pending take: OK");
    await checkRegions(call, cli);
    const draft = await call("edit", {
      if_revision: cli("status").revision, edits: [{ op: "rename", name: "Hold that thought" }],
    });
    const intended = cli("project").data;
    const recoveryPath = join(home, "Last session.cadence");
    const drafted = () => existsSync(recoveryPath) && JSON.parse(readFileSync(recoveryPath)).name === "Hold that thought";
    for (let i = 0; i < 80 && !drafted(); i++) await sleep(50);
    assert(drafted());
    await stop();
    const fresh = await start();
    const { recovery, recovery_slots: slots } = (await call("files")).data;
    assert(recovery && slots.length === 1 && slots[0].slot === 1 && slots[0].modified > 0);
    await assert.rejects(call("recover", { slot: 1 }), /if_revision/);
    await assert.rejects(call("recover", { slot: 1, if_revision: draft.revision }), /stale/i);
    await assert.rejects(call("recover", { slot: 0, if_revision: fresh.revision }), /slot/i);
    const recovered = await call("recover", { slot: 1, if_revision: fresh.revision });
    assert.equal(cli("status").data.name, "Hold that thought");
    assert.deepEqual(cli("project").data, intended);
    await call("undo", { if_revision: recovered.revision });
    assert.equal(cli("status").data.name, fresh.data.name);
    console.log("Recovery after forced exit, slot validation, stale guard and Undo: OK");
    await checkChords(call, cli);
    await checkMelody(call, cli, home);
    await checkForm(call, cli);
    await vocabulary(call, index);
    await checkIdeas(call, cli);
    await checkBank(call, cli);
    await checkPatches(call, cli);
    await checkExtensions(call, cli, home);
    await checkPlugins(call);
    await checkPrint(call);
    assert.deepEqual([...covered].sort(), names.sort());
    console.log(`Every advertised tool (${covered.size}) returned a successful result`);
  }, env);
} finally {
  await stop();
  rmSync(root, { recursive: true, force: true });
}
