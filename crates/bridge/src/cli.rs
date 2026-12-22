use crate::{ipc, schema};
use anyhow::{Context, Result, bail, ensure};
use cadence_core::Request;
use serde_json::{Map, Value, json};
use std::io::{self, Read, Write};

const HELP: &str = r#"Cadence • play the running studio

  cadence ctl status                     Live revision, transport and IDs
  cadence ctl clip clip=42               Read one phrase; use a real clip ID
  cadence ctl describe                   Commands and batch edit vocabulary
  cadence ctl describe patch             Fields for one edit
  cadence ctl schema                     Full JSON Schema for a request

  cadence ctl propose --if-revision 7 --label "Pocket" humanize clip=42 timing=0.02 velocity=0.05 seed=5
  cadence ctl variation                  Inspect before accepting
  cadence ctl compare side=a             Original; side=b auditions the proposal
  cadence ctl keep --if-revision 8        Commit as one undo (or use discard)

  cadence ctl edit --if-revision 9 --label "Break" '[{"op":"tempo","bpm":108}]'
  cadence ctl '{"command":{"op":"status"}}'
  cadence ctl -                          Read a request as JSON from stdin

Use the actual revision from the latest reply; a conflict means re-read first.
Pass arguments as key=value (JSON or plain strings), or a JSON object. For edit
and propose, pass an array of edits, "-" for stdin, or one edit name and fields.
Add --pretty for multiline JSON. Time is in beats; notes start inside their clip.
The studio must be open. "cadence mcp" starts the stdio server for MCP clients."#;

pub fn run_ctl(args: &[String]) -> Result<()> {
    match action(args, io::stdin().lock())? {
        Action::Help => writeln!(io::stdout().lock(), "{HELP}")?,
        Action::Local(v, pretty) => print(&v, pretty)?,
        Action::Send(req, pretty) => {
            let response = ipc::send(&req, &ipc::Cancel::default())?;
            print(&response, pretty)?;
            if !response.ok {
                bail!(
                    "{}",
                    response
                        .error
                        .as_deref()
                        .unwrap_or("Studio rejected command")
                );
            }
        }
    }
    Ok(())
}

fn print(value: &impl serde::Serialize, pretty: bool) -> Result<()> {
    let mut out = io::stdout().lock();
    if pretty {
        serde_json::to_writer_pretty(&mut out, value)?;
    } else {
        serde_json::to_writer(&mut out, value)?;
    }
    writeln!(out)?;
    Ok(())
}

enum Action {
    Help,
    Local(Value, bool),
    Send(Request, bool),
}

fn action(args: &[String], stdin: impl Read) -> Result<Action> {
    let mut pretty = false;
    let mut flags = Map::new();
    let mut words = Vec::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "-h" | "--help" => return Ok(Action::Help),
            "--pretty" => pretty = true,
            "--if-revision" => {
                let n = args.next().context("--if-revision needs a number")?;
                insert(
                    &mut flags,
                    "if_revision",
                    json!(n.parse::<u64>().context("Invalid revision")?),
                )?;
            }
            "--label" => insert(
                &mut flags,
                "label",
                json!(args.next().context("--label needs a name")?),
            )?,
            opt if opt.starts_with("--") => bail!("Unknown option {opt}; see cadence ctl --help"),
            other => words.push(other),
        }
    }
    let Some((&name, fields)) = words.split_first() else {
        ensure!(flags.is_empty(), "Missing command");
        return Ok(Action::Help);
    };
    match name {
        "help" if fields.is_empty() => return Ok(Action::Help),
        "help" | "describe" | "schema" => {
            ensure!(
                fields.len() <= 1 && flags.is_empty(),
                "Usage: cadence ctl {name} [operation]"
            );
            let value = if name == "schema" && fields.is_empty() {
                schema::full()
            } else {
                let detail = schema::describe(fields.first().copied())?;
                if name == "schema" {
                    detail["schema"].clone()
                } else {
                    detail
                }
            };
            return Ok(Action::Local(value, pretty));
        }
        _ => {}
    }
    let mut command = if name == "-" || name.trim_start().starts_with('{') {
        ensure!(fields.is_empty(), "Unexpected arguments after JSON command");
        read_json(name, stdin)?
    } else {
        let mut obj = Map::new();
        insert(&mut obj, "op", json!(name))?;
        match fields {
            [json] if *json == "-" || json.trim_start().starts_with(['[', '{']) => {
                let v = read_json(json, stdin)?;
                if matches!(name, "edit" | "propose") && v.is_array() {
                    insert(&mut obj, "edits", v)?;
                } else {
                    let Value::Object(map) = v else {
                        bail!("Expected a JSON object of {name} arguments")
                    };
                    for (key, val) in map {
                        insert(&mut obj, &key, val)?;
                    }
                }
            }
            [edit, tail @ ..] if matches!(name, "edit" | "propose") && !edit.contains('=') => {
                let mut batch_item = Map::new();
                insert(&mut batch_item, "op", json!(edit))?;
                parse_fields(&mut batch_item, tail)?;
                insert(&mut obj, "edits", json!([batch_item]))?;
            }
            _ => parse_fields(&mut obj, fields)?,
        }
        Value::Object(obj)
    };
    let obj = command
        .as_object_mut()
        .context("Expected a JSON command object")?;
    for (key, value) in flags {
        insert(obj, &key, value)?;
    }
    Ok(Action::Send(schema::request(command)?, pretty))
}

fn read_json(token: &str, stdin: impl Read) -> Result<Value> {
    let mut data = Vec::new();
    let bytes = if token == "-" {
        stdin
            .take((ipc::MAX_INPUT + 1) as u64)
            .read_to_end(&mut data)?;
        data.as_slice()
    } else {
        token.as_bytes()
    };
    ensure!(bytes.len() <= ipc::MAX_INPUT, "Request exceeds 1 MiB");
    serde_json::from_slice(bytes).context("Invalid command JSON")
}

fn insert(obj: &mut Map<String, Value>, key: &str, value: Value) -> Result<()> {
    ensure!(
        obj.insert(key.into(), value).is_none(),
        "Duplicate argument {key}"
    );
    Ok(())
}

fn parse_fields(obj: &mut Map<String, Value>, args: &[&str]) -> Result<()> {
    for arg in args {
        let (key, raw) = arg
            .split_once('=')
            .with_context(|| format!("Expected key=value, got {arg:?}"))?;
        let value = match serde_json::from_str(raw) {
            Ok(value) => value,
            Err(e) if raw.trim_start().starts_with(['[', '{', '"']) => {
                bail!("Invalid JSON for {key}: {e}")
            }
            Err(_) => json!(raw),
        };
        insert(obj, key, value)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str], stdin: &str) -> Result<Value> {
        let args = args.iter().map(ToString::to_string).collect::<Vec<_>>();
        match action(&args, stdin.as_bytes())? {
            Action::Send(req, _) => Ok(json!(req)),
            Action::Local(v, _) => Ok(v),
            Action::Help => Ok(json!(HELP)),
        }
    }

    #[test]
    fn quickstart_shorthand_and_json_agree() {
        let status = parse(&["status"], "").unwrap();
        assert_eq!(status, parse(&[r#"{"op":"status"}"#], "").unwrap());
        assert_eq!(status, parse(&["-"], r#"{"command":{"op":"status"}}"#).unwrap());
        let batch = parse(&["propose", "--label", "Loop", "--if-revision", "8", "tempo", "bpm=105"], "").unwrap();
        assert_eq!(batch["if_revision"], 8);
        assert_eq!(batch["command"]["label"], "Loop");
        assert_eq!(batch["command"]["edits"][0]["bpm"], 105.0);
        assert_eq!(batch, parse(&["propose","--if-revision","8","-","--label","Loop"], r#"[{"op":"tempo","bpm":105}]"#).unwrap());
        assert_eq!(parse(&["compare","side=b"], "").unwrap()["command"]["side"], "b");
        assert_eq!(parse(&["describe","clip"], "").unwrap()["kind"], "edit");
        assert_eq!(parse(&["describe","cadence_clip"], "").unwrap()["kind"], "command");
    }

    #[test]
    fn malformed_or_ambiguous_flags_fail() {
        for args in [
            vec!["status","op=undo"],
            vec!["-","oops"],
            vec!["undo","--if-revision","7","if_revision=9"],
            vec!["edit","tempo","bpm=110"],
            vec!["edit","--if-revision","1","tempo","bad=108"],
            vec!["edit","--if-revision","1","--label"],
        ] {
            assert!(parse(&args, "").is_err(), "{args:?}");
        }
        assert!(parse(&["-"], &" ".repeat(ipc::MAX_INPUT + 1)).is_err());
    }
}
