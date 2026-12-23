# Studio storage

These files belong to the single `host` control-thread package. Stage `notation/bridge.blood` **once**, inside the `notation` package with `blood/score/*.blood`; depend on `notation` from `host`. The bridge calls the existing Blood parser and rewriter in process. No storage or notation code runs on an audio callback.

`linux.c` binds Linux file descriptors, regular-file/single-link checks, `flock`, `getrandom`, `fsync`, `renameat2` and basic I/O to `StorageOS`. Storage paths, capabilities, validation, temp file lifetime, conflict policy, save operations and recovery are Blood code. The caller supplies a writable private `CADENCE_HOME` (otherwise the XDG data directory plus `cadence-studio`) and an absolute `CADENCE_CATALOG` asset folder.

The active native file is bound to the opened descriptor's device, inode, size and high-resolution modification/change times. New saves use no-replace; ordinary Save requires a matching stamp; explicit Save As can replace another file only on an overwrite request. After exchanging entries, check the displaced file before removing it. If it changed, exchange back or report the retained file. Filesystems without safe exchange must use a new filename. Only a successful, directory-synced write advances the host's native savepoint. This is not a multi-writer transaction: other programs can keep writing through their own open handles. Avoid concurrent editors.

Recovery uses the existing 16 leased `Last session` slots, preferring unused slots, then oldest unlocked. Recovery opens an unbound copy. Library commands take names, not paths. Window commands take absolute paths. Native saves write the host's complete validated UTF-8 JSON directly, never a reconstructed window snapshot.
