import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { once } from "node:events";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { withCadence } from "../examples/client.mjs";

const exe = resolve(process.argv[2] ?? "./cadence");
const root = mkdtempSync(join(tmpdir(), "cadence-stretch-"));
const home = join(root, "music");
const env = { ...process.env, CADENCE_SOCKET: join(root, "test.sock"), CADENCE_HOME: home };
const cli = (...args) => JSON.parse(execFileSync(exe, ["ctl", ...args], { env }));
const host = spawn(exe, ["--serve", "--silent", "--blank"], { env, stdio: "inherit" });
try {
  mkdirSync(join(home, "imports"), { recursive: true });
  copyFileSync(new URL("../../../examples/Pocket%20Finch.wav", import.meta.url), join(home, "imports", "Bird.wav"));
  for (let i = 0; i < 100 && !existsSync(env.CADENCE_SOCKET); i++) await sleep(40);
  await withCadence(exe, async ({ call, rpc }) => {
    const speech = (await rpc("tools/list")).tools.find(t => t.name === "cadence_stretch");
    assert(speech.inputSchema.required.includes("if_revision"));
    assert(speech.inputSchema.properties.anchors.items.properties.seconds);
    const rev = () => cli("inspect").revision;
    const write = (op, args) => call(op, { ...args, if_revision: rev() });
    const wait = async job => {
      for (let i = 0; i < 300; i++) {
        const { data, revision } = await call("inspect");
        assert.equal(data.stretch?.job, job);
        if (data.stretch.state === "rendering") {
          await sleep(25);
          continue;
        }
        assert.equal(data.stretch.state, "ready", JSON.stringify(data.stretch));
        assert.equal(data.stretch.revision, revision);
        assert.equal(data.variation.side, "b");
        assert(!data.transport.playing);
        return data.stretch;
      }
      throw Error("No stretch result");
    };
    await write("edit", { edits: [{ op: "tempo", bpm: 120 }] });
    const imported = await write("import", { name: "Bird.wav" });
    const clip = imported.data.selection.clip;
    const inspect = async () => (await call("inspect", { clip })).data;
    const original = await inspect();
    await assert.rejects(call("stretch", { bars: 2 }), /if_revision/);
    await assert.rejects(write("stretch", { beats: 4, bars: 1 }), /one target/);
    await assert.rejects(write("stretch", { seconds: 60 }), /duration/);
    const job = cli("stretch", "bars=2", "semitones=3.5", "--if-revision", String(rev())).data.job;
    assert.equal((await wait(job)).seconds, 4);
    const take = await inspect();
    assert.equal(take.media.frame_count, 4 * original.media.sample_rate);
    assert.equal(take.audio.original.source, original.audio.source);
    assert.equal(take.length, 8);
    assert.equal(take.audio.speed, 1);
    const a = await call("listen", { side: "a", start: 0, beats: 4 });
    const b = await call("listen", { side: "b", start: 0, beats: 4 });
    assert.notDeepEqual(a.data, b.data);
    await call("compare", { side: "a" });
    assert.deepEqual(await inspect(), original);
    await write("keep");
    assert.deepEqual(await inspect(), take);
    await write("undo");
    assert.deepEqual(await inspect(), original);
    await write("redo");
    await call("save", { name: "Stretched" });
    const bounce = async name => readFileSync((await call("export", { name, sample_rate: 12000 })).data.path);
    const before = await bounce("First");
    await write("new");
    await write("open", { name: "Stretched" });
    assert.deepEqual(await inspect(), take);
    assert.deepEqual(await bounce("Reopened"), before);
    await write("stretch", { clip, restore: true });
    assert.deepEqual(await inspect(), original);
    await write("discard");
    await write("edit", { edits: [
      { op: "tempo_point", beat: 4, bpm: 150, ramp: true },
      { op: "tempo_point", beat: 6, bpm: 100 },
      { op: "meter", beat: 4, numerator: 7, denominator: 8 },
    ] });
    const fit = await wait((await write("stretch", {
      clip, bars: 2, anchors: [{ seconds: 1.2, beat: 2 }], mode: "drums",
    })).data.job);
    const target = 8 * Math.log(150 / 120) + 2 * 60 / 150 + 1.5 * 60 / 100;
    assert(Math.abs(fit.seconds - target) < 1e-9);
    assert.equal((await inspect()).length, 7.5);
    assert.equal(fit.anchors, 1);
    assert(fit.attacks > 0);
    await write("discard");
    await write("edit", { edits: [{ op: "clip", clip, audio: { speed: 1.5, reverse: true } }] });
    const tape = await inspect();
    const tuned = await wait((await write("stretch", { clip, semitones: -2 })).data.job);
    assert.equal(tuned.beats, tape.length);
    assert.equal((await inspect()).audio.speed, 1.5);
    await write("discard");
    assert.deepEqual(await inspect(), tape);
    console.log("MCP + CLI: A/B, restore, undo, byte-identical export after reopen, ramps, meter, pins and varispeed OK");
  }, env);
} finally {
  if (host.exitCode === null) {
    const stopped = once(host, "exit");
    host.kill();
    await stopped;
  }
  rmSync(root, { recursive: true, force: true });
}
