import { withCadence } from "./client.mjs";

const [exe = "./cadence", action] = process.argv.slice(2);
if (![undefined, "--propose"].includes(action)) {
  throw Error("Usage: node crates/bridge/examples/duet.mjs ./cadence [--propose]");
}

function moonRelay(clip, trackId) {
  const half = clip.length / 2;
  const notes = clip.notes
    .filter(n => n.start + 1 / 3840 < half && n.velocity > 0)
    .map(n => ({
      start: n.start,
      length: Math.min(n.length, half - n.start),
      pitch: n.pitch <= 103 ? n.pitch + 12 : n.pitch,
      velocity: Math.round(n.velocity * 760) / 1000,
    }));
  if (!notes.length) throw Error("Select a melodic clip with notes in the first half.");
  if (notes.length > 2048) throw Error("Select a shorter phrase (up to 2,048 answering notes).");
  return [
    { op: "add_track", id: trackId, name: "Moon relay", instrument: "bell", color: 5 },
    { op: "patch", track: trackId, patch: {
      layer: "pad", layer_mix: 0.13, layer_semitones: -12,
      attack: 0.012, decay: 0.29, sustain: 0.28, release: 0.72,
      tone: 0.36, width: 0.65,
      mods: [{ source: "velocity", target: "tone", amount: 0.48 }],
    }},
    { op: "track", track: trackId, gain: 0.56, pan: 0.2, reverb: 0.23, delay: 0.08 },
    { op: "add_clip", track: trackId, name: "Afterimage", start: clip.start + half, length: half, notes },
  ];
}

try {
  await withCadence(exe, async ({ call }) => {
    const { revision, data } = await call("inspect");
    const clipId = data.selection?.clip;
    if (!clipId || data.selected_track?.instrument === "kit") {
      throw Error("Select a melodic clip, not a drum kit, in Cadence first.");
    }
    if (data.variation) throw Error("An existing variation is waiting for the human.");
    if (data.dragging || data.transport.recording) throw Error("Wait until the hand edit or recording ends.");
    const { data: clip } = await call("clip", { clip: clipId, if_revision: revision });
    const edits = moonRelay(clip, data.next_id);
    const answer = edits.at(-1);
    console.log(`Moon relay · revision ${revision} · clip ${clipId}`);
    console.log(`${answer.notes.length} notes answer the first half from beat ${answer.start}.`);
    console.log("Softer bell + low pad, velocity opens the tone. Original track untouched.");
    if (action !== "--propose") {
      console.log("Read only. Run again with --propose to stage take B in the studio.");
      return;
    }
    const offset = Math.min(...answer.notes.map(n => n.start));
    const range = { start: answer.start + offset, beats: answer.length - offset };
    const measure = if_revision => call("listen", { ...range, if_revision });
    const before = await measure(revision);
    const take = await call("propose", {
      if_revision: revision,
      label: "Moon relay",
      edits,
    });
    console.log(`Take B staged at revision ${take.revision}. Compare A/B in Cadence; Keep or Discard there.`);
    const after = await measure(take.revision);
    if (after.data.variation?.side === "a") return;
    const a = before.data.analysis;
    const b = after.data.analysis;
    const layer = b.tracks.find(t => t.id === data.next_id);
    console.log(`Offline check · ${b.duration_seconds.toFixed(2)} s · mix RMS ${a.rms_dbfs} → ${b.rms_dbfs} dBFS`);
    if (layer?.peak_dbfs > -100) console.log(`Answer peak ${layer.peak_dbfs} dBFS · clipped samples ${b.clipped_samples}`);
    else console.log("No audible answer in the rendered range. Check solo buttons before keeping.");
  });
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
