# Ripcord · from a file to your first take

1. Open **Coin Return.cadence**. Select **Loose change → 01 · Dry** as a whole clip. No individual notes should be selected. There are 43 notes.
2. Drop **ripcord.cadenza** onto the studio. Check the filename, `loosechange.ripcord`, and **Notes / Add notes**. Read the source. The check comes from the compiler; it’s not proof of who wrote the file. **Esc** closes without adding it.
3. Choose **Add & reload**. Ripcord opens on the same 43 notes. Leave **Motion** on **Rush** and choose **Try as B**. The eight new taps lead into the louder snare hits. The ghost stroke blocks a roll; the original 43 notes haven’t moved.
4. **Hear** loops the change. Switch between **A Original** (43) and **B Take** (51). **Keep** commits B as one **Ctrl+Z** step, even if you were listening to A. **Discard** leaves the original. Kept notes travel with the song; the recipient doesn’t need Ripcord.

## When the agent sends you text

Open **Ctrl+P → Extensions → Add tools**. Drop a file here or paste the source, then press **Ctrl+Enter** to check edits. A red line button takes you to the problem line. Change the source and check again. Review what the tool might write, not just its description. Track mix affects the entire track; automation affects the track over the clip’s span, including other clips there.

**Keyboard:** From checked source, Tab to **Add & reload** and press **Space**. From the tool search, **Ctrl+Enter** now tries the selected tool as B. Enter in the source inserts a line; it never installs or runs anything.

Adding a tool never runs it. Only add code you trust. Connected agents can read installed source. Don’t put secrets in it.

## Make your own version

Choose **Source → Make a copy**. A copy gets a fresh `local.` ID and uses your current controls as defaults. Edit `@name`, then try this one-line change to give Trapdoor more silence before a hit:

```diff
-        if shape == 2 { air = min(.5, room * .45); }
+        if shape == 2 { air = min(.75, room * .60); }
```

Press **Ctrl+Enter** to check, **Add & reload**, set **Motion** to **Trapdoor**, then **Try as B**. To start smaller, try **Add tools → Start with a template** and change `+ .5` to `+ .75` for a later answer.

## Updates and recovery

Dropping the same file again offers **Use installed**. If the ID matches but the source differs, choose **Update…**, compare the possible writes and first changed line, then **Back up & update**. **Source → Previous** opens the prior file for review; use the same update controls to restore it. For a side-by-side version instead, choose **Make a copy**.

**Refresh** picks up manual file changes. If two files claim the same ID, neither loads: see **Add tools** for the filenames. Move one out of the listed folder or give it a unique ID and refresh. Remove a file there and refresh to uninstall. Only local, regular UTF‑8 `.cadenza` files are supported, not links. A project can’t install one.
