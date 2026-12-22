import assert from "node:assert/strict";
import { readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export async function checkExtensions(call, cli, home) {
  const guide = await call("describe", { operation: "cadenza" });
  assert.equal(guide.api, 1);
  const initial = await call("extensions");
  const orbit = initial.data.extensions.find(e => e.id === "cadence.orbit");
  assert(orbit.builtin && orbit.target === "clip");
  const fresh = await call("new", { name: "Extension test", if_revision: initial.revision });
  const track = fresh.data.next_id;
  const clip = track + 1;
  const note = track + 2;
  const song = await call("edit", {
    if_revision: fresh.revision, edits: [
      { op: "add_track", id: track, name: "Answer" },
      { op: "add_clip", track, id: clip, length: 4, start: 0, notes: [
        { id: note, start: 0, pitch: 60, length: 0.4 },
        { id: note + 1, start: 1, pitch: 67, length: 0.4 },
      ] },
    ],
  });
  const select = notes => call("select", { track, clip, notes });
  await select([note]);
  const source = readFileSync(new URL("../../extensions/examples/afterglow.cadenza", import.meta.url), "utf8");
  const check = await call("check_extension", { source });
  assert.equal(check.data.summary.added, 1);
  assert.equal(check.revision, song.revision);
  assert.equal((await call("variation")).data, null);
  const id = check.data.manifest.id;
  const path = join(home, "extensions", "jam.cadenza");
  const reload = () => call("extensions", { refresh: true });
  const read = () => call("extension", { id });
  await assert.rejects(read(), /not found/);
  writeFileSync(path, source);
  await reload();
  const loaded = await read();
  assert.equal(loaded.data.source, source);
  assert.deepEqual(loaded.data.writes, ["add_notes"]);
  assert.equal(loaded.data.uses_seed, false);
  const args = {
    id, generation: loaded.data.generation, clip, notes: [note],
    if_revision: loaded.revision, params: { shift: 5 },
  };
  const run = overrides => call("run_extension", { ...args, ...overrides });
  await assert.rejects(run({ if_revision: undefined }), /if_revision/);
  await assert.rejects(run({ params: { shift: 5.5 } }), /step/);
  await assert.rejects(run({ params: { shoft: 5 } }), /unknown parameter/i);
  await select([]);
  await assert.rejects(run(), /stale.*selection/i);
  await select([note]);
  const edited = source.replace(".5;", ".25;");
  writeFileSync(path, edited);
  await reload();
  await assert.rejects(run(), /catalog changed/i);
  const revised = await read();
  assert.equal(revised.data.source, edited);
  args.generation = revised.data.generation;
  const b = await run();
  assert.equal(b.data.side, "b");
  assert.equal(b.data.summary.added, 1);
  const notes = () => cli("clip", "clip=" + clip).data.notes;
  const after = notes();
  assert.equal(after.length, 3);
  assert.equal(after[1].pitch, 65);
  assert.equal(after[1].start, 0.25);
  assert.equal((await call("variation")).data.entry.author, "agent");
  const kept = await call("keep", { if_revision: b.revision });
  assert.deepEqual(notes(), after);
  const undone = await call("undo", { if_revision: kept.revision });
  assert.equal(notes().length, 2);
  await assert.rejects(run(), /stale revision/i);
  writeFileSync(path, edited.replace("pitch(i)", "shell(i)"));
  assert.match((await reload()).data.issues[0].error, /unknown function/i);
  await assert.rejects(read(), /not found/);
  unlinkSync(path);
  assert.equal((await reload()).data.issues.length, 0);
  assert.equal((await call("inspect")).revision, undone.revision);
  console.log("Cadenza MCP: dry-run, local install, scoped reload, guards, stage, keep, undo and removal: OK");
}
