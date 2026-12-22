use crate::{ipc, operation::Operation, schema};
use anyhow::{Context, Result, ensure};
use cadence_core::{Command, Response};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;

const MODERN: &str = "2026-07-28";
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";
const MAX_PENDING: usize = 8;

pub fn run_mcp() -> Result<()> {
    serve(io::stdin().lock(), io::stdout())
}

fn serve(mut input: impl BufRead, out: impl Write + Send) -> Result<()> {
    let output = Mutex::new(out);
    let pending = Mutex::new(HashMap::<String, Arc<ipc::Cancel>>::new());
    let mut legacy = None;
    thread::scope(|scope| {
        let output = &output;
        let pending = &pending;
        let mut line = Vec::new();
        loop {
            line.clear();
            let mut bounded = input.by_ref().take((ipc::MAX_INPUT + 2) as u64);
            if bounded.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            if line.len() > ipc::MAX_INPUT + 1
                || (line.len() > ipc::MAX_INPUT && !line.ends_with(b"\n"))
            {
                if !line.ends_with(b"\n") {
                    input.skip_until(b'\n')?;
                }
                write(output, &error(Value::Null, -32600, "Message exceeds 1 MiB"))?;
                continue;
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let Ok(message) = serde_json::from_slice::<Value>(&line) else {
                write(output, &error(Value::Null, -32700, "Parse error"))?;
                continue;
            };
            let id = message["id"].clone();
            if message["jsonrpc"] != "2.0"
                || !message["method"].is_string()
                || (message.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
            {
                write(output, &error(Value::Null, -32600, "Invalid Request"))?;
                continue;
            }
            if id.is_null() {
                if message["method"] == "notifications/cancelled"
                    && let Some(cancel) = pending
                        .lock()
                        .unwrap()
                        .get(&message["params"]["requestId"].to_string())
                {
                    cancel.stop();
                }
                continue;
            }
            let key = id.to_string();
            if pending.lock().unwrap().contains_key(&key) {
                write(output, &error(id, -32600, "Duplicate in-flight ID"))?;
                continue;
            }
            let modern = message["params"]["_meta"].get(VERSION_KEY).is_some();
            match dispatch(&message, &mut legacy) {
                Dispatch::Now(reply) => write(output, &reply)?,
                Dispatch::Live(req) => {
                    let audio = matches!(req.request.command, Command::Listen { audio: true, .. });
                    if audio && !modern && legacy == Some("2024-11-05") {
                        write(
                            output,
                            &success(
                                id,
                                tool_error(
                                    "Audio content requires MCP 2025-03-26 or later. Omit audio for metrics.",
                                ),
                                false,
                            ),
                        )?;
                        continue;
                    }
                    let cancel = Arc::new(ipc::Cancel::default());
                    {
                        let mut active = pending.lock().unwrap();
                        if active.len() >= MAX_PENDING {
                            write(
                                output,
                                &success(
                                    id,
                                    tool_error("Studio busy; wait for an outstanding call"),
                                    modern,
                                ),
                            )?;
                            continue;
                        }
                        active.insert(key.clone(), cancel.clone());
                    }
                    thread::Builder::new()
                        .name("cadence-mcp".into())
                        .spawn_scoped(scope, move || {
                            let result = match req.run(&cancel) {
                                Ok(response) => tool_response(response, audio),
                                Err(e) => tool_error(&format!("{e:#}")),
                            };
                            let mut active = pending.lock().unwrap();
                            active.remove(&key);
                            if !cancel.stopped() {
                                let _ = write(output, &success(id, result, modern));
                            }
                        })?;
                }
            }
        }
    })
}

fn write(out: &Mutex<impl Write>, reply: &Value) -> Result<()> {
    let mut out = out.lock().unwrap();
    serde_json::to_writer(&mut *out, reply)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn success(id: Value, mut result: Value, modern: bool) -> Value {
    if modern {
        result["resultType"] = json!("complete");
    }
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn tool_text(value: Value, is_error: bool) -> Value {
    json!({"content":[{"type":"text","text":value.to_string()}],"isError":is_error})
}

fn tool_error(message: &str) -> Value {
    tool_text(json!({"ok":false,"error":message}), true)
}

fn tool_response(mut response: Response, audio: bool) -> Value {
    let wav = response
        .data
        .as_object_mut()
        .and_then(|obj| obj.remove("wav_base64"));
    let mut result = tool_text(json!(response), !response.ok);
    if audio && response.ok {
        let Some(Value::String(data)) = wav else {
            return tool_error("Studio did not supply an audio preview");
        };
        result["content"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"audio","mimeType":"audio/wav","data":data}));
    }
    result
}

enum Dispatch {
    Now(Value),
    Live(Operation),
}

fn dispatch(message: &Value, legacy: &mut Option<&'static str>) -> Dispatch {
    let id = &message["id"];
    let method = message["method"].as_str().unwrap();
    let params = &message["params"];
    let version = params["_meta"].get(VERSION_KEY);
    let modern = version.is_some();
    let fail = |code, msg| Dispatch::Now(error(id.clone(), code, msg));
    let ok = |result| Dispatch::Now(success(id.clone(), result, modern));
    if message.get("params").is_some() && !params.is_object() {
        return fail(-32602, "Expected a params object");
    }
    if let Some(requested) = version
        && requested != MODERN
    {
        let mut reply = error(id.clone(), -32022, "Unsupported protocol version");
        reply["error"]["data"] = json!({"supported":[MODERN],"requested":requested});
        return Dispatch::Now(reply);
    }
    let info = json!({"name":"cadence","version":env!("CARGO_PKG_VERSION")});
    let capabilities = json!({"tools":{}});
    match method {
        "ping" => ok(json!({})),
        "server/discover" if modern => ok(json!({
            "supportedVersions":[MODERN],"capabilities":capabilities,
            "_meta":{(SERVER_KEY):info},"instructions":schema::INSTRUCTIONS
        })),
        "initialize" if !modern => {
            let Some(requested) = params["protocolVersion"].as_str() else {
                return fail(-32602, "Expected protocolVersion");
            };
            let negotiated = LEGACY
                .iter()
                .copied()
                .find(|v| *v == requested)
                .unwrap_or(LEGACY[0]);
            *legacy = Some(negotiated);
            ok(json!({
                "protocolVersion":negotiated,"capabilities":capabilities,
                "serverInfo":info,"instructions":schema::INSTRUCTIONS
            }))
        }
        _ if !modern && legacy.is_none() => fail(
            -32600,
            "Initialize first or supply per-request MCP protocol metadata",
        ),
        "tools/list" if params.get("cursor").is_some() => {
            fail(-32602, "No more tools; omit cursor")
        }
        "tools/list" => ok(schema::tools()),
        "tools/call" => {
            let Some(op) = params["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("cadence_"))
            else {
                return fail(-32602, "Expected a Cadence tool name; use tools/list");
            };
            if !matches!(op, "describe" | "inspect") && !schema::commands().contains(&op) {
                return fail(-32602, "Unknown tool; use tools/list");
            }
            match prepare(
                op,
                params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            ) {
                Ok(Dispatch::Now(reference)) => ok(tool_text(reference, false)),
                Ok(call) => call,
                Err(e) => ok(tool_error(&format!("{e:#}"))),
            }
        }
        _ => fail(-32601, "Method not found"),
    }
}

fn prepare(op: &str, mut args: Value) -> Result<Dispatch> {
    let obj = args
        .as_object_mut()
        .context("Expected an arguments object")?;
    if op == "describe" {
        ensure!(
            obj.keys().all(|k| k == "operation"),
            "Only operation is accepted"
        );
        let name = obj
            .get("operation")
            .map(|v| v.as_str().context("Expected operation name"))
            .transpose()?;
        return Ok(Dispatch::Now(schema::describe(name)?));
    }
    ensure!(
        !obj.contains_key("op") && !obj.contains_key("command"),
        "Tool arguments are the fields only, not an op or command envelope"
    );
    obj.insert("op".into(), json!(op));
    Ok(Dispatch::Live(Operation::parse(args)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(text: &str) -> Vec<Value> {
        let mut out = Vec::new();
        serve(text.as_bytes(), &mut out).unwrap();
        std::str::from_utf8(&out)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }

    #[test]
    fn audio_is_separate_and_only_for_explicit_requests() {
        let fixture =
            Response::success(5, json!({"analysis":{"frames":1},"wav_base64":"UklGRg=="}));
        let text = tool_response(fixture.clone(), false);
        assert_eq!(text["content"].as_array().unwrap().len(), 1);
        assert!(!text.to_string().contains("UklGRg"));
        let audio = tool_response(fixture, true);
        assert_eq!(audio["content"][0], text["content"][0]);
        assert_eq!(
            audio["content"][1],
            json!({"type":"audio","mimeType":"audio/wav","data":"UklGRg=="})
        );
    }

    #[test]
    fn old_clients_get_an_actionable_audio_fallback() {
        let lines = transcript(
            r#"
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"cadence_listen","arguments":{"audio":true}}}
"#,
        );
        assert_eq!(lines[1]["result"]["isError"], true);
        assert!(
            lines[1]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Omit audio")
        );
    }

    #[test]
    fn offline_legacy_handshake_tools_and_recovery() {
        let lines = transcript(
            r#"
{"jsonrpc":"2.0","id":0,"method":"tools/list"}
{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"cadence_describe","arguments":{"operation":"tempo"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"cadence_status","arguments":{"op":"undo"}}}
{"jsonrpc":"2.0","method":"tools/call","params":{"name":"cadence_play"}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"unknown"}}
{"jsonrpc":"2.0","id":6,"method":"no/method"}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"cadence_undo"}}
{"jsonrpc":"2.0","id":8,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}
"#,
        );
        assert_eq!(lines.len(), 9);
        assert_eq!(lines[0]["error"]["code"], -32600);
        assert_eq!(lines[1]["id"], "a");
        assert_eq!(lines[1]["result"]["protocolVersion"], "2025-06-18");
        assert!(lines[2]["result"]["tools"].as_array().unwrap().len() > 20);
        assert!(
            lines[3]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("bpm")
        );
        assert_eq!(lines[4]["result"]["isError"], true);
        assert_eq!(lines[5]["error"]["code"], -32602);
        assert_eq!(lines[6]["error"]["code"], -32601);
        assert_eq!(lines[7]["result"]["isError"], true);
        assert_eq!(lines[8]["result"]["protocolVersion"], LEGACY[0]);
    }

    #[test]
    fn modern_discovery_and_inline_calls_are_stateless() {
        let lines = transcript(
            r#"
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"},"name":"cadence_describe"}}
{"jsonrpc":"2.0","id":4,"method":"tools/list"}
"#,
        );
        assert_eq!(lines[0]["result"]["supportedVersions"][0], MODERN);
        assert_eq!(lines[0]["result"]["_meta"][SERVER_KEY]["name"], "cadence");
        assert_eq!(lines[1]["error"]["code"], -32022);
        assert_eq!(lines[1]["error"]["data"]["supported"][0], MODERN);
        assert_eq!(lines[2]["result"]["resultType"], "complete");
        assert_eq!(lines[3]["error"]["code"], -32600);
    }

    #[test]
    fn bad_frames_do_not_desynchronize_stdio() {
        let text = format!(
            "not JSON\n[]\n{}\n{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}}\n",
            "x".repeat(ipc::MAX_INPUT + 40)
        );
        let lines = transcript(&text);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["error"]["code"], -32700);
        assert_eq!(lines[1]["error"]["code"], -32600);
        assert_eq!(lines[2]["error"]["code"], -32600);
        assert_eq!(lines[3]["result"], json!({}));
    }
}
