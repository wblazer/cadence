import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";

const exe = resolve(process.argv[2] ?? "./cadence");
const root = mkdtempSync(join(tmpdir(), "cadence-blood-"));
const home = join(root, "studio");
const env = { ...process.env, CADENCE_SOCKET: join(root, "live.sock"), CADENCE_HOME: home };
delete env.CADENCE_BLOOD_PROJECT;
const ctl = (...args) => spawnSync(exe, ["ctl", ...args], { env, encoding: "utf8", timeout: 20000 });

function tone(seconds, rate = 48000) {
  const wav = Buffer.alloc(44 + seconds * rate * 2);
  wav.write("RIFF");
  wav.writeUInt32LE(wav.length - 8, 4);
  wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(rate * 2, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write("data", 36);
  wav.writeUInt32LE(wav.length - 44, 40);
  for (let i = 0; i < seconds * rate; i++) wav.writeInt16LE(9000 * Math.sin(i * 0.03), 44 + i * 2);
  return wav;
}

class Desk {
  constructor(args = [], extra = {}) {
    this.replies = new Map();
    this.notices = [];
    this.answered = new Set();
    this.snapshots = 0;
    this.id = 0;
    this.host = spawn(exe, ["--blood", "--silent", ...args], {
      env: { ...env, ...extra }, stdio: ["pipe", "pipe", "inherit"],
    });
    createInterface({ input: this.host.stdout, crlfDelay: Infinity }).on("line", (line) => {
      const message = JSON.parse(line);
      if (message.kind === "snapshot") {
        this.song = message;
        this.snapshots++;
      } else if (message.kind === "pulse") this.live = message;
      else if (message.kind === "comp") this.sheet = message;
      else {
        if (message.id) {
          assert(!this.answered.has(message.id), "Answered twice: " + JSON.stringify(message));
          this.answered.add(message.id);
          this.replies.set(message.id, message);
        }
        if (message.kind === "notice" && message.text) this.notices.push(message);
      }
    });
  }

  async until(test, limit = 20000) {
    const end = Date.now() + limit;
    while (Date.now() < end) {
      const value = test();
      if (value) return value;
      await sleep(2);
    }
    throw Error("Timed out: " + test + " " + JSON.stringify(this.notices.slice(-3)));
  }

  raw(message) {
    this.host.stdin.write(JSON.stringify(message) + "\n");
  }

  async send(action, fields = {}, ok = true) {
    const id = ++this.id;
    this.raw({ action, id, generation: this.song.generation, ...fields });
    const reply = await this.until(() => this.replies.get(id), 60000);
    this.replies.delete(id);
    assert.equal(reply.ok, ok, JSON.stringify(reply));
    if (ok) await this.until(() => this.song.generation >= reply.generation);
    return reply;
  }

  async command(op, fields = {}) {
    const reply = await this.send("command", { command: { op, ...fields } });
    assert.equal(reply.kind, "result");
    return reply.data;
  }

  async close() {
    const exit = once(this.host, "exit");
    this.host.stdin.end();
    assert.equal((await exit)[0], 0);
  }
}

const track = (desk, id) => desk.song.tracks.find((t) => t.id === id);

try {
  let desk = new Desk();
  await desk.until(() => desk.song && desk.live);
  assert.equal(statSync(desk.song.socket).isSocket(), true);
  assert.equal(desk.song.projects, join(home, "projects"));
  const id = desk.song.tracks[1].id;
  const level = track(desk, id).gain;

  await desk.send("play");
  await desk.until(() => desk.live.playing && desk.live.beat > 0.5 && desk.live.left > 0.001);
  assert.equal(desk.live.peaks.length, desk.song.track_count);
  assert.equal(desk.live.stereo.length, desk.song.track_count * 2);
  assert(desk.live.peaks.every((peak, i) => peak === Math.max(...desk.live.stereo.slice(i * 2, i * 2 + 2))));
  await desk.send("edit", { edits: [{ op: "track", track: id, pan: -1, muted: false, gain: 0.8, reverb: 0, delay: 0 }] });
  const strip = desk.song.tracks.findIndex((t) => t.id === id);
  await sleep(1500);
  await desk.until(() => desk.live.stereo[strip * 2] > 0.01 && desk.live.stereo[strip * 2 + 1] < 0.001);
  await desk.send("undo");
  await desk.send("pause", { generation: 1 });
  console.log("Transport and meters over the feed: OK");

  const first = desk.song.generation;
  await desk.send("edit", { label: "Mute", edits: [{ op: "track", track: id, muted: true }] });
  assert.equal(track(desk, id).muted, true);
  assert.equal(desk.song.undo, "Mute");
  const late = await desk.send("edit", { generation: first, edits: [{ op: "track", track: id, gain: 0 }] }, false);
  assert.equal(late.stale, true);
  await desk.send("edit", { generation: undefined, edits: [{ op: "track", track: id, gain: 0 }] }, false);
  await desk.send("undo");
  assert.equal(track(desk, id).muted, false);
  assert.equal(track(desk, id).gain, level);

  const race = desk.song.generation;
  const pan = (value) => ctl("edit", "--if-revision", String(race), "track", "track=" + id, "pan=" + value);
  assert.equal(pan(0.25).status, 0);
  await desk.send("edit", { generation: race, edits: [{ op: "track", track: id, pan: -1 }] }, false);
  await desk.until(() => track(desk, id).pan === 0.25);
  assert.notEqual(pan(0.5).status, 0);
  assert.equal(track(desk, id).pan, 0.25);
  await desk.send("undo");
  console.log("Stale hand and agent edits both refused: OK");

  const base = desk.song.generation;
  const drawn = desk.snapshots;
  for (let i = 0; i < 20; i++) desk.raw({ action: "preview", generation: base, edits: [{ op: "track", track: id, gain: i / 20 }] });
  await desk.until(() => desk.live.preview);
  assert.equal(desk.snapshots, drawn);
  assert.match(ctl("edit", "--if-revision", String(base), "tempo", "bpm=99").stderr, /hand edit/);
  await desk.send("preview_end");
  await desk.until(() => !desk.live.preview);
  assert.equal(desk.song.generation, base);
  desk.raw({ action: "preview", generation: base, edits: [{ op: "track", track: id, gain: 0.3 }] });
  await desk.send("edit", { label: "Level", edits: [{ op: "track", track: id, gain: 0.4 }] });
  await desk.until(() => !desk.live.preview);
  assert.equal(desk.song.undo, "Level");
  await desk.send("undo");
  assert.equal(track(desk, id).gain, level);
  await desk.send("preview", { edits: [{ op: "remove_track", track: id }] }, false);
  console.log("Drag previews hold agents and make one Undo step: OK");

  assert.equal(ctl("propose", "--if-revision", String(desk.song.generation), "--label", "Wide", "track", "track=" + id, "pan=1").status, 0);
  await desk.until(() => desk.song.proposal === "Wide" && desk.song.side === "b");
  const { review } = await desk.command("variation");
  assert.deepEqual(review.changed, ["mix"]);
  assert.ok(review.complete && review.lines.length);
  await desk.send("hear", { side: "a" });
  assert.equal(desk.song.side, "a");
  assert.notEqual(track(desk, id).pan, 1);
  await desk.send("keep");
  assert.equal(track(desk, id).pan, 1);
  assert.equal(desk.song.side, "");
  console.log("Agent proposal compared and kept by hand: OK");

  assert.equal(desk.live.view_serial, 0);
  assert.equal(ctl("view", "start=8", "beats=16").status, 0);
  await desk.until(() => desk.live.view_serial === 1 && desk.live.view.start === 8 && desk.live.view.beats === 16);

  const songs = join(root, "songs");
  mkdirSync(songs);
  const path = join(songs, "One.cadence");
  await desk.send("save_as", { path });
  assert.equal(desk.song.path, path);
  assert.equal(desk.song.dirty, false);
  const saved = readFileSync(path);
  await desk.send("open", { path });
  await desk.send("save");
  assert.deepEqual(readFileSync(path), saved);
  await desk.send("save_as", { path }, false);
  await desk.send("open", { path: "One.cadence" }, false);
  await desk.send("open", { path: join(songs, "None.cadence") }, false);
  writeFileSync(path, saved.toString().replace('"muted":false', '"muted":true'));
  await desk.send("save", {}, false);
  assert.notDeepEqual(readFileSync(path), saved);
  for (const ext of ["wav", "flac", "mid", "zip"]) {
    const out = join(songs, "Out." + ext);
    await desk.send("export", { path: out, range: "custom", start: 0, end: 4 });
    assert(statSync(out).size > 40);
    await desk.send("export", { path: out, range: "custom", start: 0, end: 4 }, false);
  }
  await desk.send("export", { path: join(songs, "Out.txt") }, false);
  const stems = { path: join(songs, "Big.zip"), range: "custom", start: 0, end: 4 };
  await desk.send("export", { ...stems, max_zip_bytes: 1000 }, false);
  assert.equal(existsSync(stems.path), false);
  const { bounce } = await desk.command("export", { format: "stems", range: "custom", start: 0, end: 4, preview: true });
  await desk.send("export", { ...stems, max_zip_bytes: bounce.zip_upper_bytes });
  await desk.send("export", { path: join(songs, "Cap.wav"), max_zip_bytes: 1e9 }, false);
  await desk.send("import", { path: join(songs, "Out.wav"), beat: 4 });
  const sound = desk.song.tracks.flatMap((t) => t.clips).find((c) => c.audio);
  assert.equal(sound.peaks.length, 128);
  assert(Math.max(...sound.peaks) > 0.01);
  assert(!JSON.stringify(desk.song).includes("pcm_f32le"));
  const { data: whole } = await desk.send("wave", { clip: sound.id, bins: 300 });
  assert.equal(whole.source, sound.region.source);
  assert.equal(whole.peaks.length, 300);
  assert(Math.max(...whole.peaks) > 0.01 && Math.max(...whole.peaks) <= 1);
  await desk.send("edit", { edits: [{ op: "clip", clip: sound.id, audio: { ...sound.region, gain: 0.1, fade_in: 0.5, reverse: true } }] });
  assert.deepEqual((await desk.send("wave", { clip: sound.id, bins: 300 })).data, whole);
  const { data: part } = await desk.send("wave", { source: whole.source, start: 0.5, end: 1, bins: 8 });
  assert.deepEqual([part.start, part.end, part.peaks.length], [0.5, 1, 8]);
  await desk.send("undo");
  await desk.send("wave", { clip: sound.id, bins: 0 }, false);
  await desk.send("wave", { clip: sound.id, start: 1e6 }, false);
  await desk.send("wave", { clip: 1e9 }, false);
  console.log("Path open, save, changed-file guard, export and import: OK");

  await desk.send("command", { command: { op: "print_track", track: id } });
  await desk.until(() => desk.song.tracks.some((t) => t.clips.some((c) => c.audio) && t.id !== id && desk.song.undo.startsWith("Print")), 120000);
  assert(desk.song.tracks.some((t) => t.print_source === id));
  const found = await desk.send("plugin", { do: "find" });
  assert.equal(found.data.folder, join(home, "plugins"));
  assert.deepEqual(found.data.files, []);
  const fake = join(home, "plugins", "Fake.clap");
  writeFileSync(fake, "not a plug-in");
  assert.deepEqual((await desk.send("plugin", { do: "find" })).data.files, [fake]);
  const { data: reviewed } = await desk.send("plugin", { do: "inspect", path: fake });
  assert.equal(reviewed.sha256.length, 64);
  await desk.send("plugin", { do: "trust", path: reviewed.path, sha256: "0".repeat(64) }, false);
  await desk.send("plugin", { do: "trust", path: reviewed.path, sha256: reviewed.sha256 }, false);
  assert.equal((await desk.command("plugins")).total, 0);
  const gone = await desk.send("plugin", { do: "forget", device: "a".repeat(64) }, false);
  assert.doesNotMatch(gone.text, /expected|unknown field/);
  const slot = { id: "a".repeat(64), kind: "effect", name: "Unapproved" };
  const unknown = await desk.send("preview", { edits: [{ op: "plugin_rack", track: id, plugins: [slot] }] }, false);
  assert.match(unknown.text, /approved plug-in shelf/);
  await desk.send("preview", { edits: [{ op: "plugin_rack", track: id, plugins: [{ ...slot, bypass: true }] }] });
  await desk.send("preview_end");
  const tools = await desk.command("extensions", { refresh: true });
  assert.equal(tools.folder, join(home, "extensions"));
  const shelf = (step, fields, ok = true) => desk.send("tool", { do: step, ...fields }, ok);
  await shelf("review", {}, false);
  await shelf("review", { source: "", fork: tools.extensions[0].id }, false);
  const { data: copy } = await shelf("review", { fork: tools.extensions[0].id });
  assert.deepEqual([copy.error, copy.installed, copy.blocked], ["", null, ""]);
  assert.match(copy.manifest.id, /^local\./);
  const mine = copy.manifest.id;
  assert.equal((await shelf("review", { source: copy.source.replace(mine, "cadence.mine") })).data.blocked, "builtin");
  await shelf("install", { source: copy.source.replace(mine, "cadence.mine") }, false);
  const bad = (await shelf("review", { source: copy.source.replace("@api", "@nope") })).data;
  assert.match(bad.error, /^Line 1:/);
  assert.equal(bad.manifest, null);
  assert.match((await shelf("review", { path: join(home, "none.cadenza") })).data.error, /./);
  const { data: added } = await shelf("install", { source: copy.source });
  assert.equal(added.id, mine);
  assert.equal(readFileSync(join(home, "extensions", added.file), "utf8"), copy.source);
  const newer = copy.source.replace("@about ", "@about Really. ");
  assert.equal((await shelf("review", { path: join(home, "extensions", added.file) })).data.installed.same, true);
  assert.equal((await shelf("review", { source: newer })).data.installed.same, false);
  await shelf("install", { source: newer }, false);
  assert.equal(readFileSync(join(home, "extensions", added.file), "utf8"), copy.source);
  await shelf("install", { source: newer, replace: true });
  assert.equal((await shelf("review", { previous: mine })).data.source, copy.source);
  Object.assign(tools, await desk.command("extensions"));
  assert(tools.extensions.some((t) => t.id === mine && !t.builtin));
  const tool = tools.extensions[0].id;
  const clip = desk.song.tracks.flatMap((t) => t.clips).find((c) => c.notes.length > 3);
  await desk.send("select", { clip: clip.id, notes: [] });
  await desk.command("run_extension", { id: tool, generation: tools.generation, clip: clip.id, notes: [] });
  await desk.until(() => desk.song.proposal);
  await desk.send("discard");
  console.log("Prints and extensions finish without a window: OK");

  await desk.send("new");
  const empty = desk.song.tracks[0].id;
  await desk.send("play");
  await desk.send("record", { enabled: true });
  await desk.until(() => desk.live.recording);
  await desk.send("audition", { track: empty, pitch: 64, velocity: 0.7 });
  await sleep(150);
  await desk.send("audition", { track: empty, pitch: 64, velocity: 0 });
  await desk.send("record", { enabled: false, generation: 1 });
  assert.equal(desk.song.tracks[0].clips.flatMap((c) => c.notes).length, 1);
  await desk.send("device", { do: "output", port: 0 }, false);
  for (const line of ["[1]", "{", '{"action":"nope"}', '{"action":"open","path":"/etc/passwd","generation":1}']) {
    const before = desk.notices.length;
    desk.host.stdin.write(line + "\n");
    await desk.until(() => desk.notices.length > before);
  }
  await desk.close();
  assert.equal(existsSync(env.CADENCE_SOCKET), false);
  console.log("Note take, rejected requests and clean exit: OK");

  mkdirSync(join(home, "imports"), { recursive: true });
  writeFileSync(join(home, "imports", "Voice.wav"), tone(12));
  desk = new Desk(["--blank", "--input-fixture", "Voice.wav"]);
  await desk.until(() => desk.song);
  await desk.send("import", { path: join(home, "imports", "Voice.wav"), beat: 0 });
  const lead = desk.song.tracks.flatMap((t) => t.clips).find((c) => c.audio);
  const comp = (step, fields = {}, ok = true) => desk.send("comp", { do: step, ...fields }, ok);
  await comp("hear", {}, false);
  await comp("open", { clip: lead.id });
  await desk.until(() => desk.sheet?.open);
  assert.equal(desk.sheet.lead.peaks.length, 256);
  await comp("set", { range: [0, 1000] }, false);
  await comp("set", { range: [2, 4], lead_in: "off", cycle: true });
  await comp("hear", { lane: 0 });
  await desk.until(() => desk.live.playing && desk.live.beat >= 2 && desk.live.beat < 4 && desk.sheet.listening === 0);
  assert.notEqual(ctl("edit", "--if-revision", String(desk.song.generation), "tempo", "bpm=99").status, 0);
  assert.match((await desk.send("edit", { edits: [{ op: "tempo", bpm: 99 }] }, false)).text, /open takes/);
  await comp("punch");
  await desk.until(() => desk.live.comp?.pass >= 3);
  assert.equal(desk.live.take, null);
  await comp("keep", {}, false);
  await comp("stop");
  await desk.until(() => desk.sheet.lane_count >= 2 && !desk.live.comp.phase);
  assert.match(desk.sheet.note, /WAV in Imports/);
  assert.equal(desk.sheet.lanes.length, desk.sheet.lane_count);
  assert.deepEqual([desk.sheet.lanes[0].start, desk.sheet.lanes[0].end], [2, 4]);
  assert(Math.max(...desk.sheet.lanes[0].peaks) > 0.1);
  await comp("revise", { edit: { kind: "pick", lane: 1, start: 2.5, end: 3.5 } });
  await desk.until(() => desk.sheet.regions.length === 3);
  assert.deepEqual(desk.sheet.regions[1], { lane: 1, start: 2.5, end: 3.5 });
  await comp("undo");
  await desk.until(() => desk.sheet.regions.length === 1);
  await comp("revise", { edit: { kind: "pick", lane: 2, start: 2, end: 3 } });
  await comp("revise", { edit: { kind: "blend", ms: 20 } });
  assert.match((await comp("close", {}, false)).text, /Keep or discard/);
  await comp("keep");
  assert.equal(desk.song.undo, "Comp takes");
  await desk.until(() => !desk.sheet.open && desk.live.comp === null);
  assert.equal((await desk.command("takes", { clip: lead.id })).phrase_count, 1);
  await comp("open", { clip: lead.id });
  await comp("print");
  await desk.until(() => desk.song.tracks.some((t) => t.clips.some((c) => c.name.endsWith("Print"))));
  await comp("open", { clip: lead.id });
  await comp("revise", { edit: { kind: "pick", lane: 1, start: 2, end: 4 } });
  await comp("close", { discard: true });
  assert.equal((await desk.command("takes", { clip: lead.id })).phrases[0].lane, 2);
  await desk.close();
  console.log("Punch passes, comp, blend, keep and print: OK");

  if (process.env.CADENCE_NOTATION) {
    const text = join(songs, "Live.score");
    const read = () => readFileSync(text, "utf8");
    desk = new Desk(["--blank"]);
    await desk.until(() => desk.song);
    await desk.send("edit", { edits: [{ op: "tempo", bpm: 101 }] });
    await desk.send("link_score", { path: text });
    assert.equal(desk.song.score_path, text);
    assert.equal(desk.song.dirty, false);
    await desk.send("save");
    await desk.send("play");
    await desk.until(() => desk.live.playing);
    writeFileSync(text, read().replace(" 101", " 102"));
    await desk.until(() => desk.song.bpm === 102);
    assert(desk.live.playing);
    await desk.send("edit", { edits: [{ op: "tempo", bpm: 103 }] });
    await desk.until(() => desk.notices.some((n) => n.text === "Saved to Live.score"));
    assert(read().includes(" 103"));
    await desk.send("comp", { do: "open" }, false);
    desk.raw({ action: "gesture", active: true });
    writeFileSync(text, read().replace(" 103", " 104"));
    await sleep(500);
    assert.equal(desk.song.bpm, 103);
    desk.raw({ action: "gesture", active: false });
    await desk.until(() => desk.song.score_conflict);
    assert.equal(desk.song.bpm, 103);
    assert.match(desk.song.score_status, /103 in Cadence, 104 in the file/);
    await desk.send("resolve_score", { keep: "file" });
    await desk.until(() => desk.song.bpm === 104);
    assert(!desk.song.score_trouble && !desk.song.score_conflict);
    writeFileSync(text, read() + "\nnonsense here\n");
    await desk.until(() => desk.song.score_trouble);
    assert.equal(desk.song.score_conflict, false);
    assert.equal(desk.song.bpm, 104);
    assert.match((await desk.send("save", {}, false)).text, /Not saved/);
    writeFileSync(text, read().replace("\nnonsense here\n", ""));
    await desk.until(() => !desk.song.score_trouble);
    await desk.send("link_score", { path: text }, false);
    await desk.send("unlink_score");
    await desk.until(() => desk.song.score_path === "");
    assert.equal(desk.song.dirty, true);
    await desk.send("open", { path: text });
    assert.deepEqual([desk.song.score_path, desk.song.bpm], [text, 104]);
    assert.equal(desk.song.dirty, false);
    await desk.send("unlink_score");
    await desk.until(() => desk.song.score_path === "");
    assert.equal(desk.song.dirty, true);
    const native = join(songs, "Original.cadence");
    const linked = join(songs, "New.score");
    const copy = join(songs, "Copy.cadence");
    const dirty = async (expected) => {
      assert.equal(desk.song.dirty, expected);
      assert.equal((await desk.command("status")).dirty, expected);
    };
    await desk.send("save_as", { path: native });
    await desk.until(() => desk.song.path === native);
    await dirty(false);
    await desk.send("edit", { edits: [{ op: "tempo", bpm: 105 }] });
    await desk.send("link_score", { path: linked });
    await desk.until(() => desk.song.score_path === linked);
    await dirty(true);
    await desk.send("undo");
    await dirty(false);
    await desk.send("redo");
    await dirty(true);
    await desk.send("save");
    await desk.until(() => !desk.song.dirty);
    assert.equal(JSON.parse(readFileSync(native)).bpm, 105);
    const beforeEdit = desk.notices.length;
    await desk.send("edit", { edits: [{ op: "tempo", bpm: 106 }] });
    await desk.until(() => desk.notices.slice(beforeEdit).some((n) => n.text === "Saved to New.score"));
    assert(readFileSync(linked, "utf8").includes(" 106"));
    await dirty(true);
    assert.equal(JSON.parse(readFileSync(native)).bpm, 105);
    await desk.send("save_as", { path: copy });
    await desk.until(() => desk.song.path === copy);
    await dirty(false);
    writeFileSync(linked, readFileSync(linked, "utf8").replace(" 106", " 107"));
    await desk.until(() => desk.song.score_conflict);
    assert.equal(desk.song.bpm, 106);
    await dirty(false);
    await desk.send("resolve_score", { keep: "file" });
    await desk.until(() => desk.song.bpm === 107);
    await dirty(true);
    await desk.send("unlink_score");
    await desk.until(() => desk.song.score_path === "");
    await dirty(true);
    await desk.send("undo");
    await dirty(false);
    await desk.send("redo");
    await dirty(true);
    await desk.send("save");
    await desk.until(() => !desk.song.dirty);
    assert.equal(JSON.parse(readFileSync(copy)).bpm, 107);
    assert.equal(JSON.parse(readFileSync(native)).bpm, 105);
    await desk.send("open", { path: native });
    await desk.until(() => desk.song.path === native);
    await dirty(false);
    await desk.send("link_score", { path: join(songs, "Again.score") });
    await desk.send("new");
    assert.equal(desk.song.score_path, "");
    await dirty(false);
    await desk.close();
    console.log("Live score follows both ways and survives a broken file: OK");
  }

  {
    const path = join(songs, "Group.cadence");
    const project = JSON.parse(saved);
    const clip = 800001;
    const notes = Array.from({ length: 8192 }, (_, i) => ({
      id: 900000 + i, pitch: 60 + i % 12, start: i / 2048, length: 0.5, velocity: 0.75,
    }));
    project.tracks[0].clips = [{ id: clip, name: "Group", start: 0, length: 8, notes }];
    writeFileSync(path, JSON.stringify(project));
    desk = new Desk([], { CADENCE_BLOOD_PROJECT: path });
    await desk.until(() => desk.song);
    const ordered = () => desk.song.tracks[0].clips[0].notes;
    const current = () => [...ordered()].sort((a, b) => a.id - b.id);
    const original = current();
    function checkGroup(expected) {
      const actual = current();
      assert.equal(actual.length, expected.length);
      expected.forEach((note, i) => assert.deepEqual(actual[i], note));
    }
    const generation = desk.song.generation;
    const move = { label: "Move notes", clip, mask: "10".repeat(4096), start: 0.25, length: 0, pitch: 1 };
    await desk.send("shift_notes", { ...move, mask: "1" }, false);
    await desk.send("shift_notes", { ...move, mask: "1x".repeat(4096) }, false);
    await desk.send("shift_notes", { ...move, length: -1 }, false);
    assert.equal(desk.song.generation, generation);
    await desk.send("shift_notes", move);
    const moved = original.map((note, i) => i % 2 ? note : { ...note, start: note.start + 0.25, pitch: note.pitch + 1 });
    checkGroup(moved);
    assert((await desk.send("shift_notes", { ...move, generation }, false)).stale);
    const mask = ordered().map((n) => n.id % 2 ? "0" : "1").join("");
    await desk.send("shift_notes", { ...move, mask, start: 0, length: 0.25, pitch: 0 });
    checkGroup(moved.map((note, i) => i % 2 ? note : { ...note, length: 0.75 }));
    await desk.send("undo");
    checkGroup(moved);
    await desk.send("undo");
    checkGroup(original);
    await desk.close();
    console.log("Large group moves and resizes use one bounded edit apiece: OK");
  }

  {
    const dense = join(songs, "Controllers.cadence");
    const project = JSON.parse(saved);
    const performance = Array.from({ length: 22000 }, (_, i) => ({
      beat: i / 4096, state: { bend: i % 1000, modulation: i % 128 },
    }));
    project.tracks[0].clips = [0, 1].map((i) => ({
      id: 800001 + i, name: "Touch", start: i * 8, length: 8, performance, notes: [],
    }));
    writeFileSync(dense, JSON.stringify(project));
    desk = new Desk([], { CADENCE_BLOOD_PROJECT: dense });
    await desk.until(() => desk.song);
    assert.equal(desk.song.partial, "notes");
    for (const i of [1, 0]) {
      await desk.send("select", { clip: 800001 + i });
      await desk.until(() => desk.song.tracks[0].clips[i].performance.length === performance.length);
      assert.equal(desk.song.tracks[0].clips[1 - i].performance.length, 0);
    }
    await desk.close();
    console.log("Selected clip refreshes when performance points fill a frame: OK");
  }

  writeFileSync(path, saved);
  desk = new Desk([], { CADENCE_BLOOD_PROJECT: path });
  await desk.until(() => desk.song);
  assert.equal(desk.snapshots, 1);
  assert.equal(desk.song.path, path);
  await desk.close();
  console.log("Startup straight into a project: OK");

  desk = new Desk([], { CADENCE_BLOOD_PROJECT: path });
  await desk.until(() => desk.song);
  await desk.send("edit", { label: "Precious", edits: [{ op: "tempo", bpm: 77 }] });
  const ended = once(desk.host, "exit");
  desk.host.stdout.destroy();
  desk.host.stdin.destroy();
  assert.equal((await ended)[0], 0);
  desk = new Desk();
  await desk.until(() => desk.song);
  const { recovery_slots } = await desk.command("files");
  await desk.command("recover", { slot: recovery_slots[0].slot });
  assert.equal(desk.song.bpm, 77);
  await desk.close();
  console.log("Edits survive a window crash: OK");
} finally {
  rmSync(root, { recursive: true, force: true });
}
