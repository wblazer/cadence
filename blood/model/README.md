# Native project edits

The `host` package stages these files on the serialized control thread. Nothing here belongs in the audio callback. The only I/O dependency is `storage_resource("presets.json")`, once per batch containing a `preset` edit. Graph validation uses `catalog_graph_check` from `blood/catalog`. There is no C ABI, script, generated application code or Rust dependency in the model.

* `model_new(name)` returns a v1 document with track 1 and clip 2. `model_validate(project)` checks a complete document and returns the next global object ID as decimal JSON in `Reply.data`.
* `model_apply(project, next_id, edits)` accepts the **array** from an `edit` or `propose` command, not the command envelope. It returns `ModelChange { data, created, error }`. `data` is the new complete project, `created` is JSON containing arrays `tracks`, `clips` and `notes`. On failure `error` is plain text; neither result should be committed. `model_edit` returns just `Reply`. `model_shift` takes the full `shift_notes` window request including its mask.
* Pass the host's high-water `next_id` even after Undo. Requested IDs in a batch reserve space before automatic allocation. The model never commits or advances a revision. Only the host installs a successful result, making the entire batch a single Undo step. The same function builds a proposal without modifying A.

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

## Checks

Run the `*_tests.blood` in a host test workspace with the same `Reply`, `StorageOS`, storage and catalog declarations as the application. The production builder excludes test files. For a built Linux studio, run `python3 blood/model/check/editor.py /path/to/cadence-studio '/path/to/Low Tide.cadence'`. It uses the native studio control fixture's private profile, virtual ALSA file sink and socket pair, operates only on a temporary copy, and checks saved documents after shift, Sketch, Undo, Redo and a rejected feedback route.
