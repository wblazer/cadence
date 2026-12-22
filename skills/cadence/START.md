# Bring an agent to the session

Select a clip and open **Agent** (Ctrl+Shift+A). **Copy task** gives you a prompt, not a connection. Cadence has no built-in model. A trusted client can read, play and change this song. The bridge uses a local Unix socket; your chosen model may receive the work and cost money. Prefer no client? Try **Ideas**.

## One OpenCode session

1. Stop playback, select a melodic clip and keep that Cadence window open. Try **Apricot Radio → Call sign**, bars 1–4.
2. In **Bash**, in a trusted folder, run this line **first**:

   ```bash
   (IFS= read -r -p 'Paste Cadence JSON: ' cfg && OPENCODE_CONFIG_CONTENT="$cfg" opencode)
   ```

   At the prompt, choose **Agent → Copy OpenCode** in Cadence. Paste the single JSON line in the terminal and press Enter. This supplies the connection for one launch without editing settings. Your usual OpenCode profile and session storage still apply.
3. Ask: “Load the cadence skill if available, then call `studio_cadence_inspect` with `{}`. Tell me the song, clip ID, bars and revision. Read only.” Match the song and clip to Cadence **before any writes**. If they differ, stop, recopy from the right window and relaunch.
4. In **Agent**, choose **Answer → Copy task**. Paste the task into that OpenCode session. Get a fresh task if you change the selection or edit the song. Compare **A** (original) and **B** (answer) in Cadence. **Discard** drops B; **Keep** commits B even if you’re hearing A.

For a model-free adapter check, substitute `opencode mcp list` for `opencode` in step 2. Even the wrong socket can show **connected**. To check the live song without a model, paste **Agent → Inspect** into a terminal.

## Persistent OpenCode setup (optional)

**Copy OpenCode** uses `mcp.servers.studio` for this window, not the `mcpServers` format from **Copy MCP config**. With the bundled skill beside the launcher it also includes `skills.paths`. Use the absolute launcher in that object, not a system command named `cadence`. Copying changes no settings and starts no client.

Merge the copied fields into your trusted project's `opencode.json`, preserving any other servers or skill paths. Use local, untracked settings for machine-specific paths. Keep Cadence running. This is the shape of the [server configuration](https://opencode.ai/docs/mcp-servers/); use the paths from your own copy:

```json
{
  "mcp": {
    "servers": {
      "studio": {
        "type": "local",
        "command": ["/path/to/cadence", "mcp"],
        "environment": {"CADENCE_SOCKET": "/path/to/studio.sock"}
      }
    }
  },
  "skills": {"paths": ["/path/to/skills/cadence"]}
}
```

If `skills` was omitted, the server still works. To add the skill separately, use [project discovery](https://opencode.ai/docs/skills/): put the folder at `.opencode/skills/cadence/` with `SKILL.md` directly inside. The skill teaches the agent; the server gives it access.

## Other ways to connect

**Another local client.** Give it `SKILL.md` and its references. Use **Copy MCP config** for `mcpServers` clients; otherwise use stdio, the same executable, argument `mcp` and matching socket.

**CLI instead.** With authorized terminal access, use **Agent → Inspect** for the exact read-only command. Keep the same socket and launcher for `ctl describe` and `ctl help`. Guard changes with `--if-revision` and the revision you read.

**Soundcheck.** Keep Cadence open. Ask: “Use the cadence skill. What song and clip have I selected? Read only.” Check against the window. If disconnected, check the user account and socket match. Once they do, paste a fresh task or try [Five Past](references/five-past.md).
