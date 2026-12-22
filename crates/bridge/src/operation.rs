use crate::{ipc, schema};
use anyhow::{Context, Result, ensure};
use cadence_core::{Command, Request, Response};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) struct Operation {
    pub request: Request,
    inspect: Option<Inspect>,
}

impl Operation {
    pub fn parse(mut args: Value) -> Result<Self> {
        if args["op"] != "inspect" {
            return Ok(Self {
                request: schema::request(args)?,
                inspect: None,
            });
        }
        args.as_object_mut().unwrap().remove("op");
        let inspect: Inspect = serde_json::from_value(args)?;
        Ok(Self {
            request: inspect.query()?,
            inspect: Some(inspect),
        })
    }

    pub fn run(&self, cancel: &ipc::Cancel) -> Result<Response> {
        let mut response = ipc::send(&self.request, cancel)?;
        if response.ok
            && let Some(inspect) = &self.inspect
        {
            inspect.compact(&mut response.data)?;
        }
        Ok(response)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inspect {
    track: Option<u64>,
    clip: Option<u64>,
    offset: Option<usize>,
    limit: Option<usize>,
    if_revision: Option<u64>,
}

impl Inspect {
    fn query(&self) -> Result<Request> {
        ensure!(
            (1..=256).contains(&self.limit.unwrap_or(48)),
            "limit must be 1–256"
        );
        let command = match (self.track, self.clip) {
            (Some(track), None) => Command::Track { track },
            (None, Some(clip)) => Command::Clip {
                clip,
                offset: Some(self.offset.unwrap_or(0)),
                limit: Some(self.limit.unwrap_or(48)),
            },
            (None, None) => {
                ensure!(
                    self.offset.is_none() && self.limit.is_none(),
                    "Choose a track or clip to page"
                );
                Command::Status
            }
            _ => anyhow::bail!("Choose one track or clip, not both"),
        };
        Ok(Request {
            command,
            if_revision: self.if_revision,
        })
    }

    fn compact(&self, data: &mut Value) -> Result<()> {
        let obj = data.as_object_mut().context("Expected a studio snapshot")?;
        if self.track.is_none() && self.clip.is_none() {
            let tracks = obj.remove("tracks").context("Expected status tracks")?;
            let tracks = tracks.as_array().context("Expected a track list")?;
            obj.insert("track_count".into(), json!(tracks.len()));
            let selection = obj.get("selection").context("Expected a selection")?;
            let track_id = selection["track"].as_u64();
            let clip_id = selection["clip"].as_u64();
            if let Some(t) = tracks.iter().find(|t| t["id"].as_u64() == track_id) {
                obj.insert(
                    "selected_track".into(),
                    json!({"id":t["id"],"name":t["name"],"instrument":t["instrument"]}),
                );
                if let Some(clip) = t["clips"]
                    .as_array()
                    .and_then(|clips| clips.iter().find(|c| c["id"].as_u64() == clip_id))
                {
                    obj.insert("selected_clip".into(), clip.clone());
                }
            }
            if let Some(transport) = obj.get_mut("transport").and_then(Value::as_object_mut) {
                transport.remove("track_peaks");
            }
            return Ok(());
        }
        let offset = self.offset.unwrap_or(0);
        let size = self.limit.unwrap_or(48);
        let key = if self.clip.is_some() {
            "notes"
        } else {
            "clips"
        };
        let items = obj.remove(key).with_context(|| format!("Expected {key}"))?;
        let items = items.as_array().context("Expected a list")?;
        let paged = self.clip.is_some() && obj.contains_key("total");
        let page = items.iter().skip(if paged { 0 } else { offset }).take(size);
        let rows: Vec<_> = if self.clip.is_some() {
            if !paged
                && let Some(mut points) = obj.remove("performance")
                && let Some(points) = points.as_array_mut()
            {
                obj.insert("performance_total".into(), json!(points.len()));
                let next = offset.saturating_add(size);
                obj.insert(
                    "performance_next_offset".into(),
                    json!((next < points.len()).then_some(next)),
                );
                obj.insert(
                    "performance".into(),
                    Value::Array(points.drain(..).skip(offset).take(size).collect()),
                );
            }
            obj.insert(
                "columns".into(),
                json!(["id", "start", "length", "pitch", "velocity"]),
            );
            page.map(|n| json!([n["id"], n["start"], n["length"], n["pitch"], n["velocity"]]))
                .collect()
        } else {
            if let Some(lanes) = obj.get_mut("automation").and_then(Value::as_array_mut) {
                for lane in lanes {
                    lane["points"] = json!(lane["points"].as_array().map(Vec::len));
                }
            }
            page.map(|c| {
                let mut row = json!({"id":c["id"], "name":c["name"], "start":c["start"], "length":c["length"], "muted":c["muted"], "notes":c["notes"].as_array().map(Vec::len)});
                if let Some(audio) = c.get("audio") {
                    row["audio"] = audio.clone();
                }
                if let Some(points) = c.get("performance").and_then(Value::as_array) {
                    row["performance_points"] = points.len().into();
                }
                row
            }).collect()
        };
        if !paged {
            let end = offset + rows.len();
            obj.insert("total".into(), json!(items.len()));
            obj.insert(
                "next_offset".into(),
                json!((end < items.len()).then_some(end)),
            );
        }
        obj.insert(key.into(), Value::Array(rows));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_clip_keeps_pre_paged_rows_and_independent_performance_cursor() {
        let op = Operation::parse(json!({"op":"inspect","clip":9,"offset":45,"limit":2})).unwrap();
        assert_eq!(
            serde_json::to_value(op.request.command).unwrap(),
            json!({"op":"clip","clip":9,"offset":45,"limit":2})
        );
        let mut data = json!({
            "total":46,"next_offset":null,
            "notes":[{"id":55,"start":6,"length":1,"pitch":64,"velocity":0.5}],
            "performance_total":81920,"performance_next_offset":47,
            "performance":[{"beat":0.5,"state":{"bend":100}},{"beat":1,"state":{"bend":0}}]
        });
        let expected = data["performance"].clone();
        op.inspect.unwrap().compact(&mut data).unwrap();
        assert_eq!(data["notes"], json!([[55, 6, 1, 64, 0.5]]));
        assert_eq!(data["total"], 46);
        assert_eq!(data["next_offset"], Value::Null);
        assert_eq!(data["performance"], expected);
        assert_eq!(data["performance_next_offset"], 47);
        assert_eq!(data["performance_total"], 81920);
        let full = Operation::parse(json!({"op":"clip","clip":9})).unwrap();
        assert_eq!(
            serde_json::to_value(full.request.command).unwrap(),
            json!({"op":"clip","clip":9})
        );
    }

    #[test]
    fn inspect_pages_keep_ids_and_omit_unrelated_notes() {
        let mut snapshot = json!({"track":1,"notes":[
            {"start":0,"length":1,"id":3,"pitch":62,"velocity":0.7},
            {"start":1,"length":1,"id":4,"pitch":67,"velocity":0.5}
        ]});
        let op =
            Operation::parse(json!({"op":"inspect","clip":2,"limit":1,"if_revision":4})).unwrap();
        assert!(matches!(
            op.request.command,
            Command::Clip {
                clip: 2,
                offset: Some(0),
                limit: Some(1)
            }
        ));
        assert_eq!(op.request.if_revision, Some(4));
        op.inspect.unwrap().compact(&mut snapshot).unwrap();
        assert_eq!(snapshot["total"], 2);
        assert_eq!(snapshot["next_offset"], 1);
        assert_eq!(snapshot["notes"], json!([[3, 0, 1, 62, 0.7]]));
        assert!(Operation::parse(json!({"op":"inspect","track":1,"clip":2})).is_err());
        assert!(Operation::parse(json!({"op":"inspect","track":1,"limit":999})).is_err());
    }
}
