import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const [prefix, command, socket] = process.argv.slice(2);
const load = createRequire(resolve(prefix, "package.json"));
const { Client } = load("@modelcontextprotocol/sdk/client/index.js");
const { StdioClientTransport } = load("@modelcontextprotocol/sdk/client/stdio.js");
const env = { CADENCE_SOCKET: socket, HOME: process.env.HOME };
const client = new Client({ name: "cadence-studio-test", version: "1" });
try {
  await client.connect(new StdioClientTransport({ command, args: ["mcp"], env }));
  const { tools } = await client.listTools();
  assert(!tools.some(t => t.name === "cadence_propose"));
  assert(tools.some(t => t.name === "cadence_edit" && !t.annotations.readOnlyHint));
  assert(tools.some(t => t.name === "cadence_listen" && t.annotations.readOnlyHint));
  const inspect = await client.callTool({ name: "cadence_inspect", arguments: {} });
  const { revision, data } = JSON.parse(inspect.content[0].text);
  assert(data.selection.notes.length === 1);
  const preview = await client.callTool({
    name: "cadence_listen", arguments: { start: 0, beats: 4, audio: true, if_revision: revision }
  });
  const [text, audio] = preview.content;
  assert.equal(JSON.parse(text.text).revision, revision);
  assert.equal(audio.type, "audio");
  assert.equal(audio.mimeType, "audio/wav");
  const cli = execFileSync(command, ["ctl", "listen", "start=0", "beats=4", "--wav"], { env });
  assert.deepEqual(Buffer.from(audio.data, "base64"), cli);
  const call = async (op, args) => {
    const result = await client.callTool({ name: `cadence_${op}`, arguments: args });
    assert(!result.isError, result.content[0].text);
    return JSON.parse(result.content[0].text);
  };
  const original = await call("project", { if_revision: revision });
  const bpm = data.bpm === 107 ? 108 : 107;
  const edited = await call("edit", { label: "Lift tempo", edits: [{ op: "tempo", bpm }], if_revision: revision });
  assert(edited.data.committed && edited.data.undo.author === "agent");
  assert.equal((await call("inspect", {})).data.bpm, bpm);
  assert.equal((await call("versions", {})).data.current, edited.data.version);
  const undone = await call("undo", { if_revision: edited.revision });
  assert.deepEqual((await call("project", { if_revision: undone.revision })).data, original.data);
  console.log(`Official SDK over editor socket: ${tools.length} tools, shared selection, edit and exact Undo, ${cli.length}-byte WAV identical to ctl`);
} finally {
  await client.close();
}
