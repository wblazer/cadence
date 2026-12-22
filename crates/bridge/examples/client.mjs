import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";

export async function withCadence(executable, run, env = process.env) {
  const proc = spawn(executable, ["mcp"], {
    stdio: ["pipe", "pipe", "inherit"],
    env,
  });
  await once(proc, "spawn");
  const finished = once(proc, "close");
  const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
  let seq = 0;
  function send(message) {
    proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
  }
  async function rpc(method, params = {}) {
    const id = ++seq;
    send({ id, method, params });
    const { value, done } = await lines.next();
    if (done) throw Error(`MCP server closed during ${method}`);
    const reply = JSON.parse(value);
    if (reply.id !== id) throw Error(`Unexpected reply ID ${reply.id}`);
    if (reply.error) throw Error(reply.error.message);
    return reply.result;
  }
  async function call(operation, args = {}) {
    const result = await rpc("tools/call", {
      name: `cadence_${operation}`,
      arguments: args,
    });
    const payload = JSON.parse(result.content[0].text);
    if (result.isError) throw Error(`${operation}: ${payload.error}`);
    return payload;
  }
  try {
    const info = await rpc("initialize", {
      protocolVersion: "2025-11-25",
      capabilities: {},
      clientInfo: { name: "cadence-duet", version: "1" },
    });
    send({ method: "notifications/initialized" });
    return await run({ call, rpc, info });
  } finally {
    proc.stdin.end();
    await finished;
  }
}
