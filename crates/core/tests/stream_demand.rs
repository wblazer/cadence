use cadence_core::*;
use std::sync::Arc;

fn project(count: usize, frames: usize) -> Project {
    let disk = serde_json::from_value(serde_json::json!({
        "id": "0123456789abcdef0123456789abcdef",
        "frames": frames,
        "crc32": 0
    }))
    .unwrap();
    let mut p = Project::blank("Layered tape");
    p.looping = false;
    p.bpm = 120.;
    p.media.push(Media {
        id: 2,
        sample: Arc::new(Sample {
            name: "Reel".into(),
            sample_rate: 48000,
            disk: Some(disk),
            frames: vec![],
        }),
    });
    p.tracks[0].clips = (0..count)
        .map(|i| Clip {
            id: 3 + i as u64,
            name: format!("Pass {i}"),
            length: 0.125,
            audio: Some(AudioRegion {
                source: 2,
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
    p
}

#[test]
fn a_shared_short_file_costs_one_page_even_at_the_clip_limit() {
    let p = project(MAX_CLIPS, STREAM_PAGE);
    p.validate().unwrap();
    assert_eq!(p.stream_demand().pages, 1);
    let mut extra = p.clone();
    let mut clip = extra.tracks[0].clips[0].clone();
    clip.id = extra.next_id();
    extra.tracks[0].clips.push(clip);
    assert!(extra.validate().unwrap_err().to_string().contains("clips"));
}

#[test]
fn unavailable_media_is_charged_before_attachment_and_failed_edits_are_atomic() {
    let count = REGION_CACHE_PAGES / STREAM_ROLLING + 1;
    let mut large = project(count, count * STREAM_ROLLING * STREAM_PAGE);
    for (i, c) in large.tracks[0].clips.iter_mut().enumerate() {
        c.audio.as_mut().unwrap().offset = (i * STREAM_ROLLING * STREAM_PAGE) as f64 / 48000.;
    }
    let mut session = Session::new(Project::blank("Previous")).unwrap();
    let previous = session.project().clone();
    let revision = session.revision();
    let error = session
        .commit("Stack", Author::Agent, Arc::new(large.clone()))
        .unwrap_err();
    assert!(error.to_string().contains("MiB of disk buffers"));
    assert!(Arc::ptr_eq(session.project(), &previous));
    assert_eq!(session.revision(), revision);
    assert!(session.undoable().is_none());
    large.tracks[0].clips.last_mut().unwrap().muted = true;
    large.validate().unwrap();
    for (i, c) in large.tracks[0].clips.iter_mut().enumerate() {
        c.muted = false;
        c.start = (i % 32) as f64 * 0.5;
    }
    large.validate().unwrap();
    assert_eq!(
        large.stream_demand().pages,
        count.div_ceil(32) * STREAM_ROLLING
    );
}
