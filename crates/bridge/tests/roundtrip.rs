#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
fn main() -> anyhow::Result<()> {
    use std::{env, process::Command};
    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("mcp") => cadence_bridge::run_mcp(),
        Some("ctl") => cadence_bridge::run_ctl(&args[1..]),
        Some("fixture") => fixture::run(),
        _ => {
            let tmp = tempfile::tempdir()?;
            let status = Command::new(env::current_exe()?)
                .arg("fixture")
                .env("CADENCE_SOCKET", tmp.path().join("private/studio.sock"))
                .status()?;
            anyhow::ensure!(status.success(), "Round trip failed: {status}");
            Ok(())
        }
    }
}

#[cfg(unix)]
mod fixture {
    use anyhow::{Result, ensure};
    use cadence_bridge::{Call, listen};
    use cadence_core::{Author, Command, Project, Response, Session, Side};
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command as Process, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    pub fn run() -> Result<()> {
        let exe = std::env::current_exe()?;
        let mut mcp = Process::new(&exe)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = mcp.stdin.take().unwrap();
        let mut output = BufReader::new(mcp.stdout.take().unwrap());
        let mut rpc = |id: u64, name: &str, params: Value| -> Result<()> {
            let mut msg = json!({"jsonrpc":"2.0","id":id,"method":name,"params":params});
            if name.starts_with("notifications/") {
                msg.as_object_mut().unwrap().remove("id");
            }
            writeln!(input, "{msg}")?;
            Ok(())
        };
        let mut read = |id: u64| -> Result<Value> {
            let mut line = String::new();
            output.read_line(&mut line)?;
            let reply: Value = serde_json::from_str(&line)?;
            ensure!(reply["id"] == id && reply.get("error").is_none(), "{reply}");
            Ok(reply["result"].clone())
        };
        rpc(
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}),
        )?;
        assert_eq!(read(1)?["protocolVersion"], "2025-11-25");
        rpc(0, "notifications/initialized", json!({}))?;
        rpc(2, "tools/list", json!({}))?;
        let list = read(2)?;
        let tools = list["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "cadence_propose"));
        println!(
            "Offline MCP: {} tools in {} bytes",
            tools.len(),
            list.to_string().len()
        );

        let (tx, rx) = mpsc::channel();
        let server = listen(move || {
            let _ = tx.send(());
        })?;
        let wait = || -> Result<Call> {
            rx.recv_timeout(Duration::from_secs(5))?;
            Ok(server.try_recv().unwrap())
        };
        let mut song = Session::new(Project::blank("Round trip"))?;
        let first = song.revision();
        let mut tool = |id: u64, name: &str, args: Value| {
            rpc(
                id,
                "tools/call",
                json!({"name":format!("cadence_{name}"),"arguments":args}),
            )
        };
        tool(3, "status", json!({}))?;
        let call = wait()?;
        assert!(matches!(call.request.command, Command::Status));
        call.respond(Response::success(first, json!({"clip":2})));
        let status: Value = serde_json::from_str(read(3)?["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(status["revision"], first);
        tool(
            4,
            "propose",
            json!({
                "if_revision":status["revision"],"label":"Afterglow",
                "edits":[{"op":"patch","track":1,"patch":{"layer":"bell","tone":0.33}},
                    {"op":"add_notes","clip":status["data"]["clip"],"notes":[{"start":1,"pitch":67,"length":0.5}]}]
            }),
        )?;
        let call = wait()?;
        song.check_revision(&call.request)?;
        let Command::Propose { label, edits } = call.request.command.clone() else {
            panic!()
        };
        song.propose(&label, Author::Agent, edits, &[])?;
        call.respond(Response::success(
            song.revision(),
            json!({"notes":song.project().note_count()}),
        ));
        assert_eq!(read(4)?["isError"], false);
        assert_eq!(song.project().note_count(), 1);
        assert_eq!(song.original().note_count(), 0);
        let staged = song.revision();

        let cli = |args: &[&str]| {
            Process::new(&exe)
                .arg("ctl")
                .args(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
        };
        let compare = cli(&["compare", "side=a"])?;
        let call = wait()?;
        assert!(matches!(
            call.request.command,
            Command::Compare { side: Side::A }
        ));
        song.compare(Side::A)?;
        call.respond(Response::success(
            song.revision(),
            json!({"notes":song.project().note_count()}),
        ));
        let output = compare.wait_with_output()?;
        assert!(output.status.success());
        let a: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(a["revision"], staged);
        assert_eq!(a["data"]["notes"], 0);
        let keep = cli(&["keep", "--if-revision", &staged.to_string()])?;
        let call = wait()?;
        assert!(matches!(call.request.command, Command::Keep));
        song.check_revision(&call.request)?;
        song.keep()?;
        call.respond(Response::success(song.revision(), json!(song.undoable())));
        let output = keep.wait_with_output()?;
        assert!(output.status.success());
        let kept: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(kept["data"]["label"], "Afterglow");
        assert_eq!(kept["data"]["author"], "agent");
        assert_eq!(song.project().note_count(), 1);
        tool(5, "undo", json!({"if_revision":staged}))?;
        let call = wait()?;
        let conflict = song.check_revision(&call.request).unwrap_err();
        call.respond(Response::failure(song.revision(), conflict.to_string()));
        assert_eq!(read(5)?["isError"], true);
        tool(6, "undo", json!({"if_revision":kept["revision"]}))?;
        let call = wait()?;
        song.check_revision(&call.request)?;
        assert!(matches!(call.request.command, Command::Undo));
        song.undo()?;
        call.respond(Response::success(song.revision(), json!({})));
        assert_eq!(read(6)?["isError"], false);
        assert!(song.undoable().is_none());
        assert_eq!(*song.project().as_ref(), Project::blank("Round trip"));

        tool(7, "redo", json!({"if_revision":song.revision()}))?;
        rx.recv_timeout(Duration::from_secs(5))?;
        rpc(0, "notifications/cancelled", json!({"requestId":7}))?;
        rpc(8, "ping", json!({}))?;
        assert_eq!(read(8)?, json!({}));
        assert!(server.try_recv().is_none());
        drop(server);
        rpc(9, "tools/call", json!({"name":"cadence_status"}))?;
        let disconnected = read(9)?;
        assert_eq!(disconnected["isError"], true);
        assert!(
            disconnected["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Launch Cadence")
        );
        drop(input);
        assert!(mcp.wait()?.success());
        println!(
            "MCP + CLI shared one session: stage, compare, keep, stale rejection, undo, disconnect OK"
        );
        Ok(())
    }
}
