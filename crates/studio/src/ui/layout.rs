use crate::studio::Studio;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Layout {
    pub w: f32,
    pub h: f32,
    pub header: f32,
    pub take: f32,
    pub footer: f32,
    pub rail: f32,
    pub ruler: f32,
    pub tracks_h: f32,
    pub navigator: f32,
    pub track_h: f32,
    pub visible: usize,
    pub dock_y: f32,
    pub dock_h: f32,
    pub tabs: f32,
    pub compact: bool,
    pub tiny: bool,
}

impl Layout {
    pub fn new(s: &Studio, (w, h): (f32, f32)) -> Self {
        let w = w.round().max(480.);
        let h = h.round().max(360.);
        let compact = w < 970.;
        let tiny = w < 720.;
        let short = h < 650.;
        let header = if compact || short { 52. } else { 62. };
        let footer = if h < 480. && !s.missing_output() {
            0.
        } else if short {
            24.
        } else {
            30.
        };
        let take = if s.session.variation().is_some() {
            if compact { 40. } else { 46. }
        } else {
            0.
        };
        let rail = if tiny {
            134.
        } else if compact {
            160.
        } else {
            (w * 0.171).round().clamp(190., 250.)
        };
        let ruler = if short { 34. } else { 40. };
        let tabs = if short { 38. } else { 44. };
        let workspace = h - header - take - footer;
        let min_dock = match s.selection.panel {
            cadence_core::Panel::Notes if s.audio_clip() => tabs + 144.,
            cadence_core::Panel::Mix => tabs + 158.,
            cadence_core::Panel::Sound => tabs + 237.,
            _ => 138.,
        };
        let top_h = (workspace * s.ui.split)
            .round()
            .clamp(108., (workspace - min_dock).max(108.));
        let navigator = if short { 22. } else { 27. };
        let tracks_h = (top_h - ruler - navigator).max(40.);
        let ideal = if short {
            37.
        } else if h < 760. {
            42.
        } else {
            46.
        };
        let visible =
            ((tracks_h / ideal).floor().max(1.) as usize).min(s.project().tracks.len().max(1));
        let track_h = (tracks_h / visible as f32)
            .floor()
            .min(if short { 50. } else { 65. });
        let dock_y = header + take + top_h;
        Self {
            w,
            h,
            header,
            take,
            footer,
            rail,
            ruler,
            tracks_h,
            navigator,
            track_h,
            visible,
            dock_y,
            dock_h: h - footer - dock_y,
            tabs,
            compact,
            tiny,
        }
    }

    pub fn timeline(&self) -> f32 {
        self.w - self.rail - 10.
    }
    pub fn rack_w(&self) -> f32 {
        if self.w < 900. || self.dock_h - self.tabs < 208. {
            0.
        } else {
            self.rail.max(214.)
        }
    }
    pub fn dock_body(&self) -> f32 {
        self.dock_h - self.tabs
    }
    pub fn top(&self) -> f32 {
        self.header + self.take
    }
    pub fn offset(&self, s: &Studio) -> usize {
        s.ui.track_offset
            .get()
            .min(s.project().tracks.len().saturating_sub(self.visible))
    }

    pub(super) fn reframe_tracks(&self, s: &Studio) {
        let old = s.ui.live.layout.get();
        if old.visible == self.visible {
            return;
        }
        let first = old.offset(s);
        let tracks = &s.project().tracks;
        let mut start = first;
        if self.visible < old.visible {
            let end = (first + old.visible).min(tracks.len());
            if let Some(relative) = tracks[first..end]
                .iter()
                .position(|t| Some(t.id) == s.selection.track)
            {
                start += (relative + 1).saturating_sub(self.visible);
            }
        }
        s.ui.track_offset
            .set(start.min(tracks.len().saturating_sub(self.visible)));
    }
}
