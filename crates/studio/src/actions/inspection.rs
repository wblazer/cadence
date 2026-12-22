use super::*;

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
        notes: c.notes[range(c.notes.len())].to_vec(),
        performance: c.performance[range(c.performance.len())].to_vec(),
    })?;
    page["total"] = c.notes.len().into();
    page["next_offset"] = json!((next < c.notes.len()).then_some(next));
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
