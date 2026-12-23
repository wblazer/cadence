use super::*;
use crate::cue::Cue;
use cadence_core::review::ReviewPage;

pub(super) fn variation(session: &Session, cue: Option<&Cue>, page: ReviewPage) -> Result<Value> {
    let Some(v) = session.variation() else {
        return Ok(Value::Null);
    };
    let review = session.review(page)?;
    if page.clip.is_some() || page.offset.is_some() {
        return Ok(json!({"entry":v.entry,"side":v.side,"review":review}));
    }
    let mut result = json!({
        "entry":v.entry, "side":v.side,"edits":v.edits,"created":v.change.created,
        "cue":cue.map(|c|c.state()),"review":review,
    });
    if let Some(analysis) = cue.and_then(|c| c.melody.as_ref()) {
        result["analysis"] = analysis.clone();
    }
    Ok(result)
}

pub(super) fn clip_page(c: &Clip, offset: Option<usize>, limit: Option<usize>) -> Result<Value> {
    if offset.is_none() && limit.is_none() {
        return Ok(serde_json::to_value(c)?);
    }
    let offset = offset.unwrap_or(0);
    let size = limit.unwrap_or(48);
    ensure!((1..=256).contains(&size), "limit must be 1–256");
    let next = offset.saturating_add(size);
    let range = |n| offset.min(n)..next.min(n);
    let mut page = serde_json::to_value(Clip {
        id: c.id,
        name: c.name.clone(),
        start: c.start,
        length: c.length,
        muted: c.muted,
        audio: c.audio,
        takes: c.takes.as_ref().map(|t| {
            Arc::new(TakeStack {
                lanes: t.lanes[range(t.lanes.len())].to_vec(),
                picks: t.picks[range(t.picks.len())].to_vec(),
                blend: t.blend,
            })
        }),
        notes: c.notes[range(c.notes.len())].to_vec(),
        performance: c.performance[range(c.performance.len())].to_vec(),
    })?;
    page["total"] = c.notes.len().into();
    page["next_offset"] = json!((next < c.notes.len()).then_some(next));
    if let Some(t) = &c.takes {
        page["take_lane_count"] = t.lanes.len().into();
        page["take_phrase_count"] = t.picks.len().into();
        page["takes_next_offset"] =
            json!((next < t.lanes.len().max(t.picks.len())).then_some(next));
    }
    if !c.performance.is_empty() {
        page["performance_total"] = c.performance.len().into();
        page["performance_next_offset"] = json!((next < c.performance.len()).then_some(next));
        if offset >= c.performance.len() {
            page["performance"] = json!([]);
        }
    }
    Ok(page)
}

#[cfg(test)]
#[test]
fn paged_take_phrases_keep_their_original_lane_numbers() {
    let stack = TakeStack {
        lanes: vec![],
        picks: (0..4096)
            .map(|i| TakePick {
                from: i as f64,
                to: (i + 1) as f64,
                lane: 1 + i % 2,
            })
            .collect(),
        blend: 0.012,
    };
    let c = Clip {
        takes: Some(Arc::new(stack)),
        ..Default::default()
    };
    let page = clip_page(&c, Some(4011), Some(2)).unwrap();
    assert_eq!(page["takes"]["picks"][0]["lane"], 2);
    assert_eq!(page["takes"]["picks"][0]["from"], 4011.);
    assert_eq!(page["take_phrase_count"], 4096);
    assert_eq!(page["takes_next_offset"], 4013);
    assert!(page.to_string().len() < 2048);
    let full = clip_page(&c, None, None).unwrap();
    assert_eq!(full["takes"]["picks"].as_array().unwrap().len(), 4096);
}

#[cfg(test)]
#[test]
fn clip_pages_are_small_even_past_the_note_list() {
    let c = Clip {
        performance: (0..81_920)
            .map(|i| PerformancePoint {
                beat: i as f64 / 8192.,
                state: Expression {
                    bend: (i % 8192) as i16,
                    ..Default::default()
                },
            })
            .collect(),
        ..Default::default()
    };
    let page = clip_page(&c, Some(81_900), Some(8)).unwrap();
    assert_eq!(page["total"], 0);
    assert_eq!(page["next_offset"], Value::Null);
    assert_eq!(page["performance_total"], 81_920);
    assert_eq!(page["performance_next_offset"], 81_908);
    assert_eq!(page["performance"], json!(&c.performance[81_900..81_908]));
    assert!(page.to_string().len() < 2048);
    let end = clip_page(&c, Some(usize::MAX), Some(32)).unwrap();
    assert_eq!(end["performance"], json!([]));
    assert_eq!(end["performance_next_offset"], Value::Null);
    assert!(clip_page(&c, None, Some(0)).is_err());
    assert!(clip_page(&c, None, Some(257)).is_err());
}
