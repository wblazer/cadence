import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { once } from "node:events";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { withCadence } from "../examples/client.mjs";

function phrase(hz) {
  const rate = 16000;
  const frames = 4 * rate;
  const b = Buffer.alloc(44 + 2 * frames);
  b.write("RIFF");
  b.writeUInt32LE(b.length - 8, 4);
  b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 2, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write("data", 36);
  b.writeUInt32LE(frames * 2, 40);
  for (let i = 0; i < frames; i++) {
    const t = i / rate;
    const note = hz * [1, 1.25, 1.5, 1.125][Math.floor(t)];
    const env = Math.sin(2 * Math.PI * t) ** 2;
    b.writeInt16LE(Math.round(15000 * env * Math.sin(2 * Math.PI * note * t)), 44 + i * 2);
  }
  return b;
}

async function exercise({ call, rpc }) {
  const tools = (await rpc("tools/list")).tools;
  assert(tools.find(t => t.name === "cadence_takes").annotations.readOnlyHint);
  assert(!tools.some(t => /punch|microphone|start_capture/.test(t.name)));
  const inspect = await call("inspect");
  const original = await call("import", { name: "Glass.wav", if_revision: inspect.revision });
  const clip = original.data.selection.clip;
  const alternate = await call("import", { name: "Flame.wav", if_revision: original.revision });
  const take = alternate.data.selection.clip;
  const change = await call("edit", { if_revision: alternate.revision,
    edits: [{ op: "clip", clip: take, muted: true }] });
  const before = (await call("project")).data;
  const ops = [
    { kind: "add", take, mute: true },
    { kind: "pick", lane: 1, start: 2, end: 6 },
    { kind: "pick", lane: 0, start: 3, end: 4 },
    { kind: "blend", ms: 18 },
  ].map(action => ({ op: "comp", clip, action }));
  const args = { label: "Trade phrases", edits: ops };
  await assert.rejects(call("edit", { ...args, if_revision: change.revision }), /propose/);
  await assert.rejects(call("propose", args), /if_revision/);
  await assert.rejects(call("propose", { ...args, if_revision: original.revision }), /stale/i);
  const b = await call("propose", { ...args, if_revision: change.revision });
  assert.equal(b.data.side, "b");
  await assert.rejects(call("propose", { ...args, if_revision: b.revision }), /keep|discard/i);
  const map = await call("takes", { clip, limit: 1, if_revision: b.revision });
  assert.equal(map.data.lane_count, 1);
  assert.equal(map.data.phrase_count, 2);
  assert.equal(map.data.next_offset, 1);
  assert.deepEqual(map.data.phrases[0].visible, [2, 3]);
  assert(!JSON.stringify(map).includes("pcm_f32le"));
  const last = await call("takes", { clip, limit: 1, offset: 1, if_revision: b.revision });
  assert.deepEqual(last.data.phrases[0].visible, [4, 6]);
  const audio = async side => {
    const result = await rpc("tools/call", {
      name: "cadence_listen",
      arguments: { side, start: 2, beats: 4, audio: true },
    });
    assert.equal(result.content[1].mimeType, "audio/wav");
    return result.content[1].data;
  };
  const sideA = await audio("a");
  const sideB = await audio("b");
  assert(sideA && sideB && sideA !== sideB);
  await call("compare", { side: "a" });
  assert.equal((await call("takes", { clip })).data.lane_count, 0);
  assert.deepEqual((await call("project")).data, before);
  const keep = await call("keep", { if_revision: b.revision });
  const after = (await call("project")).data;
  const undo = await call("undo", { if_revision: keep.revision });
  assert.deepEqual((await call("project")).data, before);
  await call("redo", { if_revision: undo.revision });
  const saved = await call("save", { name: "On ice" });
  const fresh = await call("new", { if_revision: saved.revision });
  await call("open", { name: "On ice", if_revision: fresh.revision });
  assert.deepEqual((await call("project")).data, after);
  assert.equal((await call("status")).data.transport.audio_take, null);
  console.log("Comp MCP: revision, proposal-only lanes, pages, listen A/B, keep from A, undo, redo, reopen OK");
}

const executable = resolve(process.argv[2] || "target/debug/cadence");
const dir = await mkdtemp(join(tmpdir(), "cadence-comp-"));
const env = { ...process.env, HOME: dir, CADENCE_HOME: dir, CADENCE_SOCKET: join(dir, "control.sock") };
await mkdir(join(dir, "imports"), { mode: 0o700 });
await writeFile(join(dir, "imports/Glass.wav"), phrase(220));
await writeFile(join(dir, "imports/Flame.wav"), phrase(330));
const server = spawn(executable, ["--serve", "--blank", "--silent"], { env, stdio: "ignore" });
const exit = once(server, "exit");
try {
  await once(server, "spawn");
  for (let i = 0; i < 100; i++) {
    try {
      await withCadence(executable, async ({ call }) => call("status"), env);
      break;
    } catch (e) {
      if (i === 99) throw e;
      await sleep(20);
    }
  }
  await withCadence(executable, exercise, env);
} finally {
  server.kill();
  await exit;
  await rm(dir, { recursive: true, force: true });
}
