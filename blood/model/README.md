# Native project edits

The `host` package stages these files on the serialized control thread. Nothing here belongs in the audio callback. The only I/O dependency is `storage_resource("presets.json")`, once per batch containing a `preset` edit. Graph validation uses `catalog_graph_check` from `blood/catalog`. There is no C ABI, script, generated application code or Rust dependency in the model.

* `model_new(name)` returns a v1 document with track 1 and clip 2. `model_validate(project)` checks a complete document and returns the next global object ID as decimal JSON in `Reply.data`. Errors inside a track name it as `Track 'Name' (ID n): `, then the `clip 'Name' (ID n)` or `insert N (kind)` where relevant; range errors end with `(got VALUE)`, and note errors give the note ID, start, length and clip length.
* `model_apply(project, next_id, edits)` accepts the **array** from an `edit` command, not the command envelope. It returns `ModelChange { data, created, error }`. `data` is the new complete project, `created` is JSON containing arrays `tracks`, `clips` and `notes`. On failure `error` is plain text; neither result should be committed. `model_edit` returns just `Reply`. `model_shift` takes the full `shift_notes` window request including its mask.
* Pass the host's high-water `next_id` even after Undo. Requested IDs in a batch reserve space before automatic allocation. The model never commits or advances a revision. Only the host installs a successful result, making the entire batch a single Undo step.

Example: one change to create a clip on an existing track, add two notes and shape its level:

```json
[
  {"op":"add_clip","track":1,"id":20,"start":16,"length":4},
  {"op":"add_notes","clip":20,"notes":[
    {"start":0,"length":0.5,"pitch":60},
    {"start":1,"length":1.5,"pitch":67,"velocity":0.65}
  ]},
  {"op":"automate","track":1,"param":"gain","points":[
    {"beat":16,"value":0.5},{"beat":20,"value":0.8}
  ]}
]
```

The model separates header, raw media, track properties and clips during a transaction. It writes back only changed properties; layout and ordering of JSON object keys are not guaranteed. The JSON helpers use Blood's streaming parser. Call `j_valid` on untrusted input first: it rejects duplicate keys including escaped equivalents. `j_get` returns a raw value or empty string for missing, distinct from `"null"`. `j_set` replaces/adds raw JSON, or removes the field for empty string. `j_items` and `j_array` operate on raw JSON elements. `j_str` and `j_quote` cross the decoded text boundary. Typed getters fall back to zero, false or empty for missing/wrong types; do not use them alone for validation.

Edit dispatch covers the v1 `Edit` wire tags. Host policy still applies: a valid rack in a file is not approval to load an external plug-in, and a `launch_take` transaction is not live clip launching. Linked media checks here cover metadata, sample windows, picks and the v1 overlap budget; storage/renderer code must independently verify the file. Memory charges in `limits.blood` preserve v1's 32 MiB score, 160 MiB effects at 48 kHz and 128 MiB overlapping stream limits. These are compatibility budgets, not measurements of resident memory.

## Stock devices

Use `production` for device controls, units, ranges, defaults, presets and chains. `preset` replaces a sound. A `patch` with `params` changes just the named controls; changing engines resets engine-specific settings. `sample_source` pins a media item instead of following the first audio region. Switching an imported sampler to Chop keeps the recording. Saving a project stores the values, not a live reference to a factory preset.

`inserts` replaces an entire rack of up to six processors. `chain` replaces it with a named collection or appends when `append:true`. An `insert` with `kind` appends one processor. Use `index` instead of `kind` to change an existing slot, `move_to` to reposition it or `remove:true` to delete it. Slot indexes are zero-based. Omit `track` or use `null` for the master.

`{"op":"track","track":1,"trim_db":-6}` turns down the entire strip by 6 dB without changing any automation points. The Volume lane sets absolute levels in place of the static `gain`; Trim applies to either one. On tracks and buses use −90 to +12 dB. Zero restores unity and removes the optional field. Exactly −90 silences the post-fader path without muting the track or its pre-fader sends and keys. Master has no Trim control.

`mix_curve` is an absolute wet level, not an offset from `mix`. Use up to 4,096 strictly increasing `{beat,value}` points inside the song, values from 0 to 1; pass `[]` to return to the static setting. Moving a slot keeps its curve. An external detector on `bus_comp` or `dynamic_eq` needs a track's `duck` source. Use `depth_db:0` for a key without an additional routing gain change. Removing the key bypasses the dependent processors. The master has no external detector source.

Alongside wet, each insert can ride one control. For example, on a Relay slot set `param_curve` to `{"key":"feedback","points":[{"beat":0,"value":0.2},{"beat":8,"value":0.6}]}`. Points have the same ordering and count limits as wet but use the control's units. Endpoints hold. Relay feedback and Stereo Field width interpolate linearly. Precision EQ low and high cuts interpolate logarithmically in Hz; turn on the corresponding slope before or in the same edit. `production` marks these controls with `automation` and the required slope key with `requires`. The lane overrides the named static setting without changing it. Set `points` to `[]` to remove the lane, leaving wet alone.

## Checks

Run the `*_tests.blood` in a host test workspace with the same `Reply`, `StorageOS`, storage and catalog declarations as the application. The production builder excludes test files. For a built Linux studio, run `python3 blood/model/check/editor.py /path/to/cadence-studio '/path/to/Low Tide.cadence'`. It uses the native studio control fixture's private profile, virtual ALSA file sink and socket pair, operates only on a temporary copy, and checks saved documents after shift, Sketch, Undo, Redo and a rejected feedback route.
