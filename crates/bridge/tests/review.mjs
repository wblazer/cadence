import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { withCadence } from "../examples/client.mjs";

const exe = resolve(process.argv[2] ?? "./cadence");
const root = mkdtempSync(join(tmpdir(), "cadence-review-"));
const env = { ...process.env, CADENCE_SOCKET: join(root, "live.sock"), CADENCE_HOME: join(root, "studio") };
const host = spawn(exe, ["--serve", "--silent", "--blank"], { env, stdio: "inherit" });

async function check({ call, rpc }) {
  const tool = (await rpc("tools/list")).tools.find(t => t.name === "cadence_variation");
  assert.equal(tool.annotations.readOnlyHint, true);
  assert.deepEqual(Object.keys(tool.inputSchema.properties).sort(), ["clip", "if_revision", "limit", "offset"]);
  assert.equal((await call("variation")).data, null);

  const added = await call("edit", {
    label: "Phrase",
    if_revision: (await call("inspect")).revision,
    edits: [
      { op: "add_notes", clip: 2, notes: [64, 67, 71, 76].map((pitch, start) => ({ start, length: 0.5, pitch })) },
      { op: "performance", clip: 2, points: [{ beat: 0, state: { bend: 0 } }, { beat: 1, state: { bend: 4096 } }] },
    ],
  });
  const original = (await call("project")).data;
  const [first, second] = added.data.created.notes;
  const take = await call("propose", {
    label: "Nothing much",
    if_revision: added.revision,
    edits: [
      { op: "transpose", clip: 2, notes: [first, second], semitones: -12 },
      { op: "track", track: 1, pan: 0.25 },
    ],
  });
  assert.equal(take.data.review.title, "2 notes changed, plus mix");
  assert.equal(take.data.review.clips, undefined);
  const b = await call("variation", { if_revision: take.revision });
  const { review } = b.data;
  assert.equal(b.revision, take.revision);
  assert.deepEqual(review.lines, take.data.review.lines);
  assert.match(review.lines[0], /2 of 4 notes down an octave, same start, length and velocity/);
  assert.deepEqual(review.changed, ["notes", "mix"]);
  assert(review.unchanged.includes("expression") && review.complete);
  const [clip] = review.clips;
  assert.deepEqual(clip.rows.map(r => [r.note, r.pitch, r.text]), [
    [first, [64, 52], "E4 → E3"],
    [second, [67, 55], "G4 → G3"],
  ]);
  assert.deepEqual(clip.expression, { before: 2, after: 2, changed: false });
  assert.deepEqual(review.settings[0].changes, ["pan center → R25"]);

  await call("compare", { side: "a" });
  const a = await call("variation");
  assert.equal(a.data.side, "a");
  assert.deepEqual(a.data.review, review);
  assert.deepEqual((await call("project")).data, original);
  const page = (await call("variation", { clip: 2, offset: 1, limit: 1 })).data;
  assert.deepEqual(page.review.clips[0].rows, [clip.rows[1]]);
  assert.equal(page.review.complete, false);
  assert.equal(page.edits, undefined);
  await assert.rejects(call("variation", { clip: 999 }), /No clip 999/);
  await assert.rejects(call("variation", { limit: 0 }), /limit/);
  await assert.rejects(call("variation", { if_revision: added.revision }), /stale/i);

  const kept = await call("keep", { if_revision: a.revision });
  assert.equal((await call("variation")).data, null);
  const undone = await call("undo", { if_revision: kept.revision });
  assert.deepEqual((await call("project")).data, original);
  const tempo = await call("propose", { label: "Slower", if_revision: undone.revision, edits: [{ op: "tempo", bpm: 90 }] });
  assert.equal(tempo.data.review.lines[0], "Opening tempo 112 → 90 BPM");
  await call("discard", { if_revision: tempo.revision });
  assert.deepEqual((await call("project")).data, original);
  console.log("Proposal review: pairs, both sides, paging, Keep, Undo and Discard: OK");
}

try {
  await once(host, "spawn");
  let ready = false;
  for (let i = 0; i < 100 && !ready; i++) {
    ready = spawnSync(exe, ["ctl", "status"], { env }).status === 0;
    if (!ready) await sleep(50);
  }
  assert(ready, "Silent studio did not become ready");
  await withCadence(exe, check, env);
} finally {
  host.kill();
  rmSync(root, { recursive: true, force: true });
}
