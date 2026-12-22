# Bring an agent to the session

Select a clip and open **Agent** (Ctrl+Shift+A). **Copy task** gives you a prompt, not a connection. Cadence has no built-in model. A trusted client can read, play and change this song. The bridge uses a local Unix socket; your chosen model may receive the work and cost money. Prefer no client? Try **Ideas**.

**OpenCode.** For [project discovery](https://opencode.ai/docs/skills/) the folder belongs at `.opencode/skills/cadence/` with `SKILL.md` directly inside. The skill teaches the agent; the server gives it access. Merge **one** matching example into the project’s `opencode.json`. In **Agent → Copy MCP config**, look under `mcpServers.cadence`. Replace both example paths with `command` and `env.CADENCE_SOCKET` from there. Use the absolute launcher, not a system command named `cadence`.

[OpenCode V1 (1.19)](https://github.com/anomalyco/opencode/blob/v1.19.0/packages/web/src/content/docs/mcp-servers.mdx)

```json
{
  "mcp": {
    "studio": {
      "type": "local",
      "command": ["/path/to/cadence", "mcp"],
      "environment": {"CADENCE_SOCKET": "/path/to/studio.sock"}
    }
  }
}
```

[OpenCode V2](https://opencode.ai/docs/mcp-servers/)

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
  }
}
```

**Another local client.** Give it `SKILL.md` and its references. Use the copied config for `mcpServers` clients; otherwise use stdio, the same executable, argument `mcp` and matching socket.

**CLI instead.** With authorized terminal access, use **Agent → Inspect** for the exact read-only command. Keep the same socket and launcher for `ctl describe` and `ctl help`. Guard changes with `--if-revision` and the revision you read.

**Soundcheck.** Keep Cadence open. Ask: “Use the cadence skill. What song and clip have I selected? Read only.” Check against the window. If disconnected, check the user account and socket match. Once they do, paste a fresh task or try [Five Past](references/five-past.md).
