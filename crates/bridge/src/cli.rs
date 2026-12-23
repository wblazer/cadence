use crate::{ipc, operation::Operation, schema};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use std::io::{self, IsTerminal, Read, Write};

const HELP: &str = r#"Cadence • play the running studio

  cadence ctl inspect                    Current selection, transport, revision
  cadence ctl status                     Arrangement and IDs
  cadence ctl tracks offset=0 limit=48   Page through channels and meters
  cadence ctl conductor bar=5            Tempo, meter, beats, seconds and samples
  cadence ctl describe add_bus           Group tracks or add a parallel FX return
  cadence ctl describe duck              Sidechain from another track
  cadence ctl launcher                   Scene index, cues, clock and generation
  cadence ctl launch generation=2 'action={"kind":"scene","scene":1}' --if-revision 7
  cadence ctl inspect track=1            Sound, mix and clip index (no notes)
  cadence ctl clip clip=42               Read one phrase; use a real clip ID
  cadence ctl describe                   Commands and batch edit vocabulary
  cadence ctl describe patch             Fields for one edit
  cadence ctl describe graph.osc         Modular oscillator sockets and ranges
  cadence ctl describe effects           Insert controls and defaults by kind
  cadence ctl describe recipes           Example arrangements and sounds
  cadence ctl describe cadenza           Author a sandboxed creative tool
  cadence ctl extensions refresh=true    Discover bundled and local tools
  cadence ctl extension id=cadence.orbit Read source, controls and selection
  cadence ctl check_extension -          Dry-run JSON {source,params?,seed?}
  cadence ctl files                      Project names and available recovery slots
  cadence ctl recover slot=1 --if-revision 7
  cadence ctl schema                     Full JSON Schema for a request

  cadence ctl idea answer clip=42 style=drift seed=73 --if-revision 7
  cadence ctl chord_palette clip=42 key=Bb
  cadence ctl form_chart bars=4          Source sections and suggested order
  cadence ctl form 'order=[{"start":0,"beats":16},{"start":0,"beats":16}]' --if-revision 7
  cadence ctl chords clip=42 key=Bb 'degrees=[1,5,6,4]' feel=ripple --if-revision 7
  cadence ctl melody clip=42 snap=false --if-revision 7
  cadence ctl stretch clip=42 bars=2 semitones=-3 --if-revision 7
  cadence ctl status                     Check stretch.state before A/B
  cadence ctl cancel_stretch job=1 --if-revision 7
  cadence ctl print_track track=1 --if-revision 7
  cadence ctl inspect                    Check print.state and the new revision
  cadence ctl cancel_print job=9 --if-revision 7
  cadence ctl return_to_source track=42 source=1 --if-revision 8
  cadence ctl propose --if-revision 7 --label "Pocket" humanize clip=42 timing=0.02 velocity=0.05 seed=5
  cadence ctl variation                  What the take changes, note by note
  cadence ctl variation clip=42 offset=48 More changed notes in one clip
  cadence ctl listen start=0 beats=4     Analyze the active take without playback
  cadence ctl listen --wav > take.wav    Short offline WAV on stdout
  cadence ctl export range=loop format=stems preview=true
  cadence ctl export range=custom start=4 end=12 tail=exact format=flac name=Lift
  cadence ctl compare side=a             Original; side=b auditions the proposal
  cadence ctl keep --if-revision 8        Commit as one undo (or use discard)

  cadence ctl edit --if-revision 9 --label "Break" '[{"op":"tempo","bpm":108}]'
  cadence ctl propose --if-revision 9 --label "Lift" '[{"op":"tempo_point","beat":16,"bpm":137,"ramp":true},{"op":"meter","beat":16,"numerator":7,"denominator":8}]'
  cadence ctl save_patch track=1 name=Starlight
  cadence ctl recall_patch track=2 name=Starlight propose=true --if-revision 10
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
            let response = req.run(&ipc::Cancel::default())?;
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
        Action::Wav(req) => {
            ensure!(
                !io::stdout().is_terminal(),
                "Redirect listen --wav to a file or a pipe"
            );
            let response = req.run(&ipc::Cancel::default())?;
            if !response.ok {
                bail!("{}", response.error.as_deref().unwrap_or("Listen failed"));
            }
            let audio = response.data["wav_base64"]
                .as_str()
                .context("No WAV in listen response")?;
            let wav = STANDARD.decode(audio)?;
            ensure!(
                wav.starts_with(b"RIFF") && wav.get(8..12) == Some(b"WAVE"),
                "Invalid WAV from studio"
            );
            io::stdout().lock().write_all(&wav)?;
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
    Send(Operation, bool),
    Wav(Operation),
}

fn action(args: &[String], stdin: impl Read) -> Result<Action> {
    let mut pretty = false;
    let mut wav = false;
    let mut flags = Map::new();
    let mut words = Vec::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "-h" | "--help" => return Ok(Action::Help),
            "--pretty" => pretty = true,
            "--wav" => wav = true,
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
        ensure!(flags.is_empty() && !wav, "Missing command");
        return Ok(Action::Help);
    };
    if wav {
        ensure!(
            name == "listen" && !pretty,
            "Use --wav only with listen and without --pretty"
        );
        insert(&mut flags, "audio", json!(true))?;
    }
    match name {
        "help" if fields.is_empty() => return Ok(Action::Help),
        "help" | "describe" | "schema" => {
            ensure!(
                fields.len() <= 1 && flags.is_empty(),
                "Usage: cadence ctl {name} [operation]"
            );
            let value = match (name, fields.first().copied()) {
                ("schema", None) => schema::full(),
                ("schema", Some(op)) => schema::exact(op)?,
                (_, op) => schema::describe(op)?,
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
            [kind, tail @ ..] if name == "idea" && !kind.contains('=') => {
                insert(&mut obj, "kind", json!(kind))?;
                parse_fields(&mut obj, tail)?;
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
    let op = Operation::parse(command)?;
    Ok(if wav {
        Action::Wav(op)
    } else {
        Action::Send(op, pretty)
    })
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
            Action::Send(op, _) | Action::Wav(op) => Ok(json!(op.request)),
            Action::Local(v, _) => Ok(v),
            Action::Help => Ok(json!(HELP)),
        }
    }

    #[test]
    fn quickstart_shorthand_and_json_agree() {
        let status = parse(&["status"], "").unwrap();
        assert_eq!(status, parse(&[r#"{"op":"status"}"#], "").unwrap());
        assert_eq!(
            status,
            parse(&["-"], r#"{"command":{"op":"status"}}"#).unwrap()
        );
        let batch = parse(
            &[
                "propose",
                "--label",
                "Loop",
                "--if-revision",
                "8",
                "tempo",
                "bpm=105",
            ],
            "",
        )
        .unwrap();
        assert_eq!(batch["if_revision"], 8);
        assert_eq!(batch["command"]["label"], "Loop");
        assert_eq!(batch["command"]["edits"][0]["bpm"], 105.0);
        assert_eq!(
            batch,
            parse(
                &["propose", "--if-revision", "8", "-", "--label", "Loop"],
                r#"[{"op":"tempo","bpm":105}]"#
            )
            .unwrap()
        );
        assert_eq!(
            parse(&["compare", "side=b"], "").unwrap()["command"]["side"],
            "b"
        );
        assert_eq!(parse(&["describe", "clip"], "").unwrap()["kind"], "edit");
        assert_eq!(
            parse(&["describe", "cadence_clip"], "").unwrap()["kind"],
            "command"
        );
    }

    #[test]
    fn idea_shortcut_and_patch_recall_preserve_typed_defaults() {
        let answer = parse(&["idea", "answer", "clip=8", "--if-revision", "42"], "").unwrap();
        assert_eq!(
            answer["command"],
            json!({"op":"idea","kind":"answer","clip":8,"style":"pocket","seed":0})
        );
        assert_eq!(
            answer,
            parse(
                &["idea", "kind=answer", "clip=8", "--if-revision", "42"],
                ""
            )
            .unwrap()
        );
        let recall = parse(
            &[
                "recall_patch",
                "track=1",
                "name=Moon relay",
                "propose=true",
                "--if-revision",
                "43",
            ],
            "",
        )
        .unwrap();
        assert_eq!(recall["command"]["propose"], true);
        assert_eq!(recall["command"]["name"], "Moon relay");
    }

    #[test]
    fn malformed_or_ambiguous_flags_fail() {
        for args in [
            vec!["status", "op=undo"],
            vec!["-", "oops"],
            vec!["undo", "--if-revision", "7", "if_revision=9"],
            vec!["edit", "tempo", "bpm=110"],
            vec!["edit", "--if-revision", "1", "tempo", "bad=108"],
            vec!["edit", "--if-revision", "1", "--label"],
        ] {
            assert!(parse(&args, "").is_err(), "{args:?}");
        }
        assert!(parse(&["-"], &" ".repeat(ipc::MAX_INPUT + 1)).is_err());
    }
}
