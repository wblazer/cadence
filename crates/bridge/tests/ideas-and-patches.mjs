import assert from "node:assert/strict";

async function stageIdea(call, args) {
  const { data: point } = await call("seek", { beat: 2.5 });
  const take = await call("idea", args);
  const { start, beats, label, side } = take.data;
  assert.equal(side, "b");
  assert(start >= 0 && beats > 0);
  const { data: variation } = await call("variation", { if_revision: take.revision });
  assert.equal(variation.entry.label, label);
  assert.equal(variation.entry.author, "agent");
  assert.equal(variation.side, side);
  assert(variation.edits.length && variation.entry.notes_delta > 0);
  const { data } = await call("listen", { start, beats, if_revision: take.revision });
  assert.equal(data.revision, take.revision);
  assert.deepEqual(data.variation, { label, side });
  assert.equal(data.analysis.silent, false);
  assert.equal((await call("inspect")).data.transport.beat, point.beat);
  console.log(`${label}: ${variation.entry.notes_delta} notes added; beat ${start} + ${beats}, peak ${data.analysis.peak_dbfs} dBFS`);
  return take;
}

export async function checkIdeas(call, cli) {
  const initial = await call("inspect");
  const blank = await call("new", { name: "Sketch", if_revision: initial.revision });
  const original = cli("project").data;
  const args = { kind: "start", style: "pocket", seed: 17 };
  await assert.rejects(call("idea", args), /if_revision/);
  const first = await stageIdea(call, { ...args, if_revision: blank.revision });
  await assert.rejects(call("idea", { ...args, if_revision: first.revision }), /keep or discard/i);
  const sketch = cli("project").data;
  assert(sketch.tracks.some(t => t.clips.some(c => c.notes.length)));
  const discarded = await call("discard", { if_revision: first.revision });
  assert.deepEqual(cli("project").data, original);
  const repeat = cli("idea", "start", "style=pocket", "seed=17", "--if-revision", String(discarded.revision));
  assert.deepEqual(cli("project").data, sketch);
  const kept = await call("keep", { if_revision: repeat.revision });
  const undo = await call("undo", { if_revision: kept.revision });
  assert.deepEqual(cli("project").data, original);
  const song = (await call("library")).data.songs[0].name;
  const { data, revision } = await call("song", { name: song, if_revision: undo.revision });
  const clip = data.selection.clip;
  assert(clip);
  const phrase = { kind: "answer", style: "drift", seed: 73 };
  const answer = await stageIdea(call, { ...phrase, clip, if_revision: revision });
  const explicit = cli("project").data;
  const a = await call("discard", { if_revision: answer.revision });
  const fallback = await call("idea", { ...phrase, if_revision: a.revision });
  assert.deepEqual(cli("project").data, explicit);
  const restored = await call("discard", { if_revision: fallback.revision });
  await assert.rejects(call("idea", { kind: "next", style: "drive", seed: 109, if_revision: revision }), /stale/i);
  const next = await stageIdea(call, { kind: "next", style: "drive", seed: 109, if_revision: restored.revision });
  await call("discard", { if_revision: next.revision });
  console.log("Ideas: Start repeatable across MCP/CLI, Keep/Undo, Answer, Next and stale refusal OK");
}

export async function checkBank(call, cli) {
  const initial = await call("inspect");
  const blank = await call("new", { name: "Clock hands", if_revision: initial.revision });
  const { track, clip } = blank.data.selection;
  const library = (await call("library")).data;
  const { presets } = library;
  assert.deepEqual(presets, cli("library").data.presets);
  assert.equal(new Set(presets.map(p => p.name.toLowerCase())).size, presets.length);
  assert.equal(presets[0].name, "Linen Tines");
  assert.equal(presets[36].name, "Sea Spray");
  const curio = presets.slice(37, 64);
  assert.equal(curio[0].name, "Thumb Harp");
  assert.equal(curio.at(-1).name, "Key Relay");
  assert.equal(curio.length, 27);
  assert.equal(curio.filter(p => p.fx_grid).length, 7);
  const notes = [57, 64].map((pitch, i) => ({ pitch, start: i / 2, length: 3.5, velocity: 0.78 }));
  let { revision } = await call("edit", {
    if_revision: blank.revision, edits: [{ op: "add_notes", clip, notes }],
  });
  const original = cli("project").data;
  for (const { name, instrument, grid_nodes, fx_grid } of curio) {
    const take = await call("propose", {
      label: name, if_revision: revision, edits: [{ op: "preset", name: name.toLowerCase(), track }],
    });
    const { patch, clips } = (await call("track", { track })).data;
    assert.deepEqual(clips, original.tracks[0].clips);
    assert.equal(patch.instrument, instrument);
    assert.equal(patch.graph.name, name);
    assert.equal(patch.graph.nodes.length, grid_nodes);
    assert.equal(patch.fx_graph?.name, fx_grid);
    const { analysis } = (await call("listen", {
      side: "b", beats: 1.5, if_revision: take.revision,
    })).data;
    assert(!analysis.silent && !analysis.clipped_samples, name);
    ({ revision } = await call("discard", { if_revision: take.revision }));
  }
  assert.deepEqual(cli("project").data, original);
  console.log("Curio: 27 audible Grid proposals, seven paired stereo effects, unchanged score, CLI and MCP agree through Key Relay");
}

export async function checkPatches(call, cli) {
  const initial = await call("inspect");
  const blank = await call("new", { name: "Patch lab", if_revision: initial.revision });
  const { track, clip } = blank.data.selection;
  const target = blank.data.next_id;
  const { example: spark } = await call("describe", { operation: "graph" });
  const { processors } = await call("describe", { operation: "effects" });
  const index = new Map(processors.map(p => [p.defaults.kind, p]));
  const added = ["bell_eq", "low_cut", "tape", "pump", "auto_pan", "phaser"];
  for (const kind of added) assert(index.has(kind), `No defaults for ${kind}`);
  const current = await call("edit", { label: "Patch lab", if_revision: blank.revision, edits: [
    { ...spark, track },
    { op: "track", track, gain: 0.81, pan: 0.13, reverb: 0.22, delay: 0.18 },
    { op: "add_notes", clip, notes: [{ pitch: 65, start: 0.5, length: 0.7 }] },
    { op: "inserts", track, effects: added.map(kind => ({ kind })) },
    { op: "add_track", id: target, name: "Keep this phrase", instrument: "keys" },
    { op: "track", track: target, gain: 0.64, pan: -0.37 },
    { op: "add_clip", track: target, start: 0, length: 4, notes: [{ pitch: 72, start: 1, length: 1 }] },
  ] });
  const read = id => cli("track", `track=${id}`).data;
  const sound = read(track);
  const before = read(target);
  assert.deepEqual(sound.inserts.map(fx => fx.kind), added);
  for (const fx of sound.inserts) {
    const { controls, defaults } = index.get(fx.kind);
    assert.equal(controls.length, 3);
    assert.equal(fx.bypass, defaults.bypass);
    for (const field of ["mix", "amount", "tone", "time"]) {
      assert(Math.abs(fx[field] - defaults[field]) < 1e-6, `Wrong ${fx.kind}.${field} default`);
    }
  }
  assert(new Set(sound.inserts.map(fx => fx.mix)).size > 1);
  const name = "Spark return";
  const base = { name, track, if_revision: current.revision };
  await assert.rejects(call("save_patch", { ...base, name: "../outside" }), /not a path/);
  await assert.rejects(call("recall_patch", { ...base, name: "/tmp/other" }), /not a path/);
  await call("save_patch", base);
  assert((await call("files")).data.patches.some(p => p.startsWith(name)));
  await assert.rejects(call("save_patch", base), /exist/i);
  await assert.rejects(call("save_patch", { name, track, overwrite: true }), /if_revision/);
  await assert.rejects(call("save_patch", { ...base, overwrite: true, if_revision: blank.revision }), /stale/i);
  cli("save_patch", `name=${name}`, `track=${track}`, "overwrite=true", "--if-revision", String(current.revision));
  const recalled = await call("recall_patch", { ...base, track: target, propose: true });
  assert.equal((await call("variation")).data.side, "b");
  await assert.rejects(call("save_patch", { ...base, name: "Pending", if_revision: recalled.revision }), /keep or discard/i);
  await assert.rejects(call("recall_patch", { ...base, if_revision: recalled.revision }), /keep or discard/i);
  const after = read(target);
  for (const field of ["patch", "inserts", "delay", "reverb"]) assert.deepEqual(after[field], sound[field]);
  for (const field of ["id", "name", "gain", "pan", "clips"]) assert.deepEqual(after[field], before[field]);
  const heard = await call("listen", { start: 0, beats: 3, if_revision: recalled.revision });
  assert.equal(heard.data.analysis.silent, false);
  const discarded = await call("discard", { if_revision: recalled.revision });
  assert.deepEqual(read(target), before);
  const applied = cli("recall_patch", `name=${name}`, `track=${target}`, "--if-revision", String(discarded.revision));
  assert.deepEqual(read(target), after);
  await call("undo", { if_revision: applied.revision });
  assert.deepEqual(read(target), before);
  console.log("Patch shelf: scoped save, no clobber, A/B recall, direct recall, undo and six processor defaults OK");
}
