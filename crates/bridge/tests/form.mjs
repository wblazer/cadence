import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

export async function checkForm(call, cli) {
  const current = await call("inspect");
  const blank = await call("new", { name: "Transit", if_revision: current.revision });
  const start = await call("idea", {
    kind: "start", style: "pocket", seed: 22, if_revision: blank.revision,
  });
  const base = await call("keep", { if_revision: start.revision });
  const source = cli("project").data;
  assert.equal(source.length, 16);
  const history = (await call("history")).data;
  const originalMidi = await call("export", { name: "Source song", format: "midi" });
  const chart = await call("form_chart");
  assert.equal(chart.revision, base.revision);
  const { original, suggested: order, layers, sections, roles } = chart.data;
  assert.deepEqual(chart.data, cli("form_chart").data);
  assert.deepEqual(original, [{ start: 0, beats: 16 }]);
  assert.equal(roles.length, 7);
  assert.equal(layers.length, 4);
  assert.equal(sections[0].layers.length, layers.length);
  assert.equal(order[0].mute.length, 3);
  assert.equal((await call("form_chart", { bars: 2 })).data.sections.length, 2);
  assert.deepEqual((await call("history")).data, history);
  const rev = chart.revision;
  const form = (order, if_revision = rev) => call("form", { order, if_revision });
  await assert.rejects(call("form", { order }), /if_revision/);
  await assert.rejects(form(order, blank.revision), /stale/i);
  await assert.rejects(form([]), /sections|order/i);
  await assert.rejects(form(original), /original/i);
  await assert.rejects(form([{ start: 18, beats: 4 }]), /section/i);
  await assert.rejects(form([{ start: 0, beats: 4, mute: sections[0].layers }]), /layer/i);
  assert.deepEqual(cli("project").data, source);

  const late = 96.125;
  await call("seek", { beat: 7.375 });
  const take = await form(order);
  assert.equal(take.data.length, 112);
  assert.equal(take.data.cue.timeline_beats, 112);
  assert.equal(take.data.cue.active, false);
  assert.equal(take.data.side, "b");
  const state = (await call("status")).data;
  assert.equal(state.transport.beat, 7.375);
  assert(!state.transport.playing);
  const proposed = cli("project").data;
  assert.equal(proposed.loop_end, 112);
  assert.equal(proposed.looping, source.looping);
  for (const track of proposed.tracks) {
    assert.equal(track.clips[0].muted, order[0].mute.includes(track.id));
  }
  await assert.rejects(form(order, take.revision), /keep|discard/i);
  await call("seek", { beat: late });
  const compare = async side => {
    const answer = await call("compare", { side });
    assert.equal(answer.data.beat, late);
    const status = await call("status");
    assert.equal(status.revision, take.revision);
    assert.equal(status.data.transport.beat, late);
    assert.equal(status.data.view.beats, 112);
    assert(!status.data.transport.comparison.active);
    assert.equal(status.data.length, side === "a" ? 16 : 112);
  };
  await compare("a");
  assert.deepEqual(cli("project").data, source);
  const copy = await call("export", { name: "Original during B", format: "midi" });
  assert.deepEqual(readFileSync(copy.data.path), readFileSync(originalMidi.data.path));
  const hear = async side => (await call("listen", { side, start: late, beats: 8 })).data.analysis;
  const [a, b] = [await hear("a"), await hear("b")];
  assert(a.silent && !b.silent && a.frames === b.frames);
  assert.equal((await call("status")).data.transport.beat, late);
  await compare("b");
  assert.deepEqual(cli("project").data, proposed);
  const discarded = await call("discard", { if_revision: take.revision });
  assert.deepEqual(cli("project").data, source);
  const again = cli("form", `order=${JSON.stringify(order)}`, "--if-revision", String(discarded.revision));
  const kept = await call("keep", { if_revision: again.revision });
  assert.equal(cli("project").data.length, 112);
  assert.equal((await call("history")).data.edits.length, history.edits.length + 1);
  await call("undo", { if_revision: kept.revision });
  assert.deepEqual(cli("project").data, source);
  console.log("Form: 4 → 28 bars, per-section mutes, uncued A/B at 96.125, unpadded MIDI export, Discard and one Undo: OK");
}
