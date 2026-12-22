import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

const phrase = [57, 60, 64, 67, 65, 62];

function guide(path, silent = false) {
  const rate = 24000;
  const step = Math.round(0.37 * rate);
  const frames = step * phrase.length;
  const wav = Buffer.alloc(44 + 2 * frames);
  wav.write("RIFF");
  wav.writeUInt32LE(wav.length - 8, 4);
  wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(2 * rate, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write("data", 36);
  wav.writeUInt32LE(2 * frames, 40);
  for (let i = 0; !silent && i < frames; i++) {
    const t = (i % step) / rate;
    const note = phrase[Math.floor(i / step)];
    const phase = 2 * Math.PI * t * 440 * 2 ** ((note - 69) / 12);
    const envelope = Math.max(0, Math.min(1, (t - 0.025) * 40, (0.315 - t) * 25));
    wav.writeInt16LE(Math.round(16000 * envelope * (Math.sin(phase) + 0.16 * Math.sin(2 * phase))), 44 + i * 2);
  }
  writeFileSync(path, wav);
}

export async function checkMelody(call, cli, home) {
  guide(join(home, "imports", "Solo.wav"));
  guide(join(home, "imports", "Silence.wav"), true);
  const blank = await call("new", { name: "Whistle", if_revision: (await call("status")).revision });
  await assert.rejects(call("melody", { if_revision: blank.revision }), /audio clip/i);
  const quiet = await call("import", { name: "Silence.wav", if_revision: blank.revision });
  await assert.rejects(call("melody", { if_revision: quiet.revision }), /silent|pitch|quiet|voice|louder/i);
  assert.equal((await call("status")).revision, quiet.revision);
  assert.equal((await call("variation")).data, null);
  const solo = await call("import", { name: "Solo.wav", beat: 4.125, if_revision: quiet.revision });
  const { clip, track } = solo.data.selection;
  const second = await call("edit", {
    edits: [{ op: "duplicate_clip", clip, start: 12.125 }], if_revision: solo.revision,
  });
  const sibling = second.data.created.clips[0];
  const before = cli("project").data;
  const digest = await call("describe", { operation: "melody" });
  assert.equal(digest.requires_revision, true);
  await assert.rejects(call("melody", { clip }), /if_revision/);
  await assert.rejects(call("melody", { clip, if_revision: solo.revision }), /stale/i);
  await call("seek", { beat: 14.25 });
  assert.equal((await call("inspect")).data.selection.clip, sibling);
  const natural = await call("melody", { clip, if_revision: second.revision });
  const { analysis, created, start, beats } = natural.data;
  assert.equal(analysis.source_clip, clip);
  assert.equal(analysis.preset, "Sugar Reed");
  assert.equal(analysis.snap, false);
  assert.equal(analysis.before_track_fx, true);
  assert.equal(analysis.notes, phrase.length);
  assert.deepEqual(analysis.pitches, phrase);
  assert(analysis.confidence > 0.5 && analysis.confidence <= 1);
  assert(analysis.voiced_seconds > 1 && analysis.voiced_seconds <= analysis.seconds);
  assert(analysis.uncertain.every(i => Number.isInteger(i) && i >= 0 && i < phrase.length));
  assert(!JSON.stringify(analysis).includes("pcm_f32le"));
  assert.deepEqual((await call("variation")).data.analysis, analysis);
  const src = await call("track", { track });
  assert(src.data.clips.find(c => c.id === clip).muted);
  assert(!src.data.clips.find(c => c.id === sibling).muted);
  const take = (await call("clip", { clip: created.clips[0] })).data;
  assert.deepEqual(take.notes.map(n => n.id), created.notes);
  assert.deepEqual(take.notes.map(n => n.pitch), phrase);
  assert.equal(take.start, start);
  assert.equal(take.length, beats);
  const measure = async side => (await call("listen", {
    start, beats, side, if_revision: natural.revision,
  })).data.analysis;
  const a = await measure("a");
  const b = await measure("b");
  assert(!a.silent && !b.silent);
  assert.notEqual(a.rms_dbfs, b.rms_dbfs);
  const current = await call("status");
  assert.equal(current.data.transport.beat, 14.25);
  assert(!current.data.transport.playing && !current.data.melody_busy);
  assert.equal(current.data.variation.side, "b");
  await assert.rejects(call("melody", { clip, if_revision: natural.revision }), /keep|discard/i);
  const discard = await call("discard", { if_revision: natural.revision });
  assert.deepEqual(cli("project").data, before);
  await call("select", { clip });
  const light = cli("melody", "snap=true", "--if-revision", String(discard.revision));
  assert.equal(light.data.analysis.snap, true);
  const nudged = (await call("clip", { clip: light.data.created.clips[0] })).data.notes;
  assert(nudged.some((n, i) => n.start !== take.notes[i].start));
  for (let i = 0; i < nudged.length; i++) {
    assert(Math.abs(nudged[i].start - take.notes[i].start) * 60 / before.bpm <= 0.025001);
  }
  const kept = await call("keep", { if_revision: light.revision });
  const undo = await call("undo", { if_revision: kept.revision });
  assert.deepEqual(cli("project").data, before);
  const early = await call("import", {
    name: "Silence.wav", track, beat: 0, if_revision: undo.revision,
  });
  const audio = (await call("track", { track })).data;
  const older = audio.clips.find(c => c.id === clip).audio.source;
  const newer = audio.clips[0].audio.source;
  assert.notEqual(older, newer);
  assert.equal(audio.patch.sample.id, older);
  const changed = await call("edit", {
    edits: [{ op: "patch", track, patch: { sample_source: newer } }], if_revision: early.revision,
  });
  assert.equal((await call("track", { track })).data.patch.sample.name, "Silence");
  await call("undo", { if_revision: changed.revision });
  assert.equal((await call("track", { track })).data.patch.sample.id, older);
  console.log("Melody: solo guide, silent refusal, natural/light timing, distinct A/B, scoped mute, Discard and Undo: OK");
}
