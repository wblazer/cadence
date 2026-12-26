# Bring an agent to the session

Select a clip and open **Agent connection…** from the song menu or Ctrl+P. Cadence has no built-in model. A trusted client can read, play and edit this song immediately. The connection is a local Unix socket; your chosen client may send material to a model or charge for use. Copying a command or configuration does not start a client.

## One OpenCode session

1. Select a melodic clip and keep that Cadence window open. Try **Apricot Radio → Call sign**, bars 1–4.
2. In **Bash**, in a trusted folder, run this line **first**:

   ```bash
   (IFS= read -r -p 'Paste Cadence JSON: ' cfg && OPENCODE_CONFIG_CONTENT="$cfg" opencode)
   ```

   At the prompt, copy **OpenCode** from Cadence’s Agent panel. Paste the single JSON line in the terminal and press Enter. This supplies the connection for one launch without editing settings. Your usual OpenCode profile and session storage still apply.
3. Ask: “Load the cadence skill if available, then call `studio_cadence_inspect` with `{}`. Tell me the song, clip ID, bars and revision. Read only.” Match the song and clip to Cadence **before any writes**. If they differ, stop, recopy from the right window and relaunch.
4. Ask: “Add a quiet answer in the rests on a new track. Leave the melody untouched. Name the edit Quiet answer.” Check the new part in the editor. Undo steps back; use History (Ctrl+5) to return to a different branch.

For a model-free adapter check, substitute `opencode mcp list` for `opencode` in step 2. Even the wrong socket can show **connected**. To check the actual song, use the read-only test command from the Agent panel.

## Mix without rewriting the part

Try **Apricot Radio**. Ask: “Keep the notes and takes. Give the kick a shorter tail and let the bass move out of its way on hits. Compare the first eight beats before and after. Do it in one edit called Kick pocket. Leave the transport and files alone.”

**Ctrl+Z** steps back. **Ctrl+5** opens History; make a different edit after Undo and both paths remain available while retained. See [Production](references/production.md) for precise settings, sidechain and sampling examples, and how to check what changed.

## Persistent OpenCode setup (optional)

The OpenCode object uses `mcp.servers.studio` for this window. It differs from the `mcpServers` format used by other clients. Use the absolute executable in the copied object, not an unrelated command named `cadence`.

An example configuration with an optional local skill path follows. Use the executable and exact socket copied from your own window. Keep local machine paths out of shared settings.

```json
{
  "mcp": {
    "servers": {
      "studio": {
        "type": "local",
        "command": ["/path/to/cadence-studio", "mcp"],
        "environment": {"CADENCE_SOCKET": "/path/to/studio.sock"}
      }
    }
  },
  "skills": {"paths": ["/path/to/skills/cadence"]}
}
```

If `skills` was omitted, the server still works. To add the skill separately, use [project discovery](https://opencode.ai/docs/skills/): put the folder at `.opencode/skills/cadence/` with `SKILL.md` directly inside. The skill teaches the agent; the server gives it access.

## Other ways to connect

**Another local client.** Give it `SKILL.md` and its references. Use the Agent panel’s MCP config for `mcpServers` clients; otherwise use stdio, the same executable, argument `mcp` and matching socket.

**CLI instead.** Use the Agent panel’s test command for the exact read-only call. Keep the same socket and executable for `ctl describe`, `ctl versions` and `ctl help`. Guard changes with `--if-revision` and the revision you read.

**Soundcheck.** Keep Cadence open. Ask: “What song and clip have I selected? Read only.” Check against the window. If disconnected, check that user account and socket match. Then try [Five Past](references/five-past.md).
