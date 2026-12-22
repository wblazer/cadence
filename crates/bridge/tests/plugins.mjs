import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export function calibration(home) {
  const root = fileURLToPath(new URL("../../../", import.meta.url));
  const example = resolve(process.env.CARGO_TARGET_DIR || join(root, "target"), "debug/examples/libcalibration.so");
  mkdirSync(home, { mode: 0o700 });
  const path = join(home, "Calibration.clap");
  copyFileSync(example, path);
  const sha256 = createHash("sha256").update(readFileSync(path)).digest("hex");
  const clap_id = "dev.cadence.test.calibration";
  const id = createHash("sha256").update(sha256).update(clap_id).digest("hex");
  const descriptor = {
    clap_id, name: "Calibration", vendor: "Cadence test fixture", version: "1", kind: "effect",
    params: [
      { id: 7, name: "Gain", module: "", min: 0, max: 2, default: 1, stepped: false, automatable: true },
      { id: 8, name: "Test failure", module: "", min: 0, max: 3, default: 0, stepped: true, automatable: false },
    ],
  };
  writeFileSync(join(home, "approved-clap.json"), JSON.stringify([{ id, binary: { path, sha256 }, descriptor }]), { flag: "wx" });
}

export async function checkPlugins(call) {
  const shelf = await call("plugins");
  assert.equal(shelf.data.total, 1);
  const { data: { slot, params } } = await call("plugins", { id: shelf.data.devices[0].id });
  assert.equal(params[0].name, "Gain");
  const blank = await call("new", { if_revision: shelf.revision, name: "Mapped print" });
  const { track, clip } = blank.data.selection;
  const live = await call("edit", { if_revision: blank.revision, edits: [
    { op: "clip", clip, length: 8 },
    { op: "loop", start: 0, end: 8 },
    { op: "length", beats: 8 },
    { op: "time_map", bpm: 110, map: { tempos: [{ beat: 6, bpm: 167, ramp: true }], meters: [] } },
    { op: "add_notes", clip, notes: [{ start: 0, length: 1, pitch: 62 }, { start: 7, length: 0.7, pitch: 69 }] },
    { op: "plugin_rack", track, plugins: [{ ...slot, params: [{ id: 7, value: 0.5 }] }] },
  ] });
  const source = (await call("project")).data;
  const { data: clock } = await call("conductor", { beat: 8 });
  await assert.rejects(call("print_plugins", { track, if_revision: blank.revision }), /stale/i);
  const printed = await call("print_plugins", { track, if_revision: live.revision });
  assert(printed.data.tracks[0].muted);
  const result = (await call("clip", { clip: printed.data.selection.clip })).data;
  assert.equal(result.length, 8);
  assert.equal(result.media.frame_count, Math.ceil(clock.seconds * result.media.sample_rate));
  await call("undo", { if_revision: printed.revision });
  assert.deepEqual((await call("project")).data, source);
  console.log("CLAP: private calibration rack, mapped print duration, stale rejection and one Undo OK");
}
