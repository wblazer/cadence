import assert from "node:assert/strict";

export async function checkRegions(call, cli) {
  const { revision, data: { selection: { track, clip } } } = await call("inspect");
  const before = cli("project").data;
  assert.equal(before.media.length, 1);
  assert(!JSON.stringify(before).includes("pcm_f32le"));
  const source = await call("inspect", { clip });
  const a = source.data.audio;
  assert.equal(source.data.media.id, a.source);
  assert.equal(source.data.media.sample_rate, 48000);
  assert.equal(source.data.notes.length, 0);
  const lane = (await call("inspect", { track })).data;
  assert.deepEqual(lane.clips.find(c => c.id === clip).audio, a);
  await assert.rejects(call("edit", {
    if_revision: revision,
    edits: [{ op: "clip", clip, audio: { offset: 1e9 } }],
  }), /inside the source/);
  const proposal = await call("propose", {
    if_revision: revision, label: "Tape answer",
    edits: [
      { op: "clip", clip, length: 2, audio: { offset: 0.1, speed: 1.25, reverse: true, gain: 0.8, fade_out: 0.1 } },
      { op: "split", clip, beat: 1 },
    ],
  });
  assert.equal(proposal.data.side, "b");
  const right = proposal.data.created.clips[0];
  const clips = (await call("inspect", { track })).data.clips;
  assert.equal(clips.length, 2);
  assert.equal(clips[0].audio.source, clips[1].audio.source);
  assert(clips[0].audio.offset > clips[1].audio.offset);
  assert.equal(clips[1].id, right);
  const kept = await call("keep", { if_revision: proposal.revision });
  const undone = await call("undo", { if_revision: kept.revision });
  assert.deepEqual(cli("project").data, before);
  const previous = (await call("track", { track })).data;
  const again = await call("import", {
    name: "Spark.wav", beat: 0.5, track, if_revision: undone.revision,
  });
  assert.notEqual(again.data.selection.clip, clip);
  const updated = (await call("track", { track })).data;
  assert.deepEqual(updated.patch, previous.patch);
  assert.deepEqual(updated.clips[0], previous.clips[0]);
  assert.notEqual(updated.clips[1].audio.source, a.source);
  assert.equal(cli("project").data.media.length, 2);
  console.log("Audio: independent WAVs, compact metadata, trim/reverse/split in B and lossless Undo OK");
}

export async function checkChords(call, cli) {
  const prior = await call("inspect");
  const blank = await call("new", { name: "Chord study", if_revision: prior.revision });
  const { clip } = blank.data.selection;
  const original = cli("project").data;
  const palette = await call("chord_palette", { key: "F#m" });
  assert.equal(palette.revision, blank.revision);
  assert.equal(palette.data.clip, clip);
  assert.equal(palette.data.chords.length, 7);
  assert.deepEqual(palette.data.chords[0].notes, ["F#", "A", "C#"]);
  assert.deepEqual(palette.data, cli("chord_palette", `clip=${clip}`, "key=F#m").data);
  const degrees = [1, 6, 3, 7];
  const args = { key: "F#m", degrees, clip, feel: "ripple" };
  await assert.rejects(call("chords", args), /if_revision/);
  await assert.rejects(call("chords", {
    ...args, degrees: [8], if_revision: blank.revision,
  }), /degree|1–7/);
  const { data: seek } = await call("seek", { beat: 7.625 });
  const staged = await call("chords", { ...args, if_revision: blank.revision });
  assert.equal(staged.data.side, "b");
  const { data: inspect } = await call("inspect");
  assert.equal(inspect.transport.beat, seek.beat);
  assert.equal(inspect.transport.playing, false);
  assert.equal(inspect.selection.track, staged.data.created.tracks[0]);
  const song = cli("project").data;
  assert.deepEqual(song.tracks[0], original.tracks[0]);
  assert.equal(song.tracks.length, 2);
  assert(song.tracks[1].clips[0].notes.length >= 12);
  const heard = await call("listen", { start: staged.data.start, beats: 4, if_revision: staged.revision });
  assert(!heard.data.analysis.silent);
  const baseline = await call("listen", { side: "a", beats: 4, if_revision: staged.revision });
  assert(baseline.data.analysis.silent);
  assert.equal(baseline.data.variation.side, "a");
  assert.equal((await call("variation")).data.side, "b");
  assert.equal((await call("inspect")).data.transport.beat, seek.beat);
  const cue = await call("cue", { enabled: true, if_revision: staged.revision });
  assert.equal(cue.revision, staged.revision);
  assert(cue.data.comparison.active && cue.data.playing);
  assert.equal(cue.data.comparison.start, staged.data.start);
  assert.deepEqual(cli("project").data, song);
  await call("compare", { side: "a" });
  assert.equal((await call("inspect")).data.transport.comparison.active, true);
  assert.deepEqual(cli("project").data, original);
  await call("compare", { side: "b" });
  const resumed = await call("cue", { enabled: false, if_revision: staged.revision });
  assert.equal(resumed.data.beat, seek.beat);
  assert(!resumed.data.playing && !resumed.data.comparison.active);
  const discarded = await call("discard", { if_revision: staged.revision });
  assert.deepEqual(cli("project").data, original);
  await assert.rejects(call("chords", { ...args, if_revision: blank.revision }), /stale/i);
  const repeat = cli("chords", "key=F#m", "degrees=[1,6,3,7]", "feel=ripple", "--if-revision", String(discarded.revision));
  assert.deepEqual(cli("project").data, song);
  const kept = await call("keep", { if_revision: repeat.revision });
  await call("undo", { if_revision: kept.revision });
  assert.deepEqual(cli("project").data, original);
  console.log("Chords: read-only palette, Ripple on B without moving playback, CLI parity, stale refusal and Undo OK");
}
