use crate::{COLOR_COUNT, Effect, EffectKind, Param, Project, Track};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MixSend {
    pub target: u64,
    pub db: f32,
    #[serde(default)]
    pub pre: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Ducker {
    pub source: u64,
    pub pre: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub depth_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl Default for Ducker {
    fn default() -> Self {
        Self {
            source: 0,
            pre: true,
            threshold_db: -30.,
            ratio: 6.,
            depth_db: 9.,
            attack_ms: 3.,
            release_ms: 160.,
        }
    }
}

impl Ducker {
    fn validate(self) -> Result<()> {
        for (value, min, max, label) in [
            (self.threshold_db, -72., 0., "threshold (dB)"),
            (self.ratio, 1., 40., "ratio"),
            (self.depth_db, 0., 48., "depth (dB)"),
            (self.attack_ms, 0.1, 200., "attack (ms)"),
            (self.release_ms, 5., 3000., "release (ms)"),
        ] {
            ensure!(
                (min..=max).contains(&value),
                "Sidechain {label} must be {min} to {max}"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Routing {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<MixSend>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duck: Option<Ducker>,
}

impl Routing {
    pub fn is_empty(&self) -> bool {
        self.output.is_none() && self.sends.is_empty() && self.duck.is_none()
    }

    pub(crate) fn plan_bytes(&self) -> usize {
        96 * (self.sends.len() + usize::from(self.output.is_some()))
            + 192 * usize::from(self.duck.is_some())
    }

    pub(crate) fn remap(&mut self, ids: &HashMap<u64, u64>) {
        for id in self
            .output
            .iter_mut()
            .chain(self.sends.iter_mut().map(|s| &mut s.target))
            .chain(self.duck.iter_mut().map(|d| &mut d.source))
        {
            if let Some(new) = ids.get(id) {
                *id = *new;
            }
        }
    }

    pub(crate) fn disconnect(&mut self, removed: &Track) {
        let member = self.output == Some(removed.id);
        if member {
            self.output = removed.routing.output;
        }
        self.sends
            .retain(|s| s.target != removed.id && !(member && Some(s.target) == self.output));
        if self.duck.is_some_and(|d| d.source == removed.id) {
            self.duck = None;
        }
    }

    pub(crate) fn send(&mut self, target: u64, db: Option<f32>, pre: bool) -> Result<()> {
        let prior = self.sends.iter().position(|s| s.target == target);
        if let Some(db) = db {
            let send = MixSend { target, db, pre };
            if let Some(i) = prior {
                self.sends[i] = send;
            } else {
                self.sends.push(send);
            }
        } else {
            self.sends.remove(prior.context("No send to this track")?);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tap {
    Output,
    Send { pre: bool, db: f32 },
    Key { pre: bool },
}

#[derive(Clone, Copy, Debug)]
pub struct Feed {
    pub to: usize,
    pub tap: Tap,
}

#[derive(Debug, Default)]
pub struct MixNode {
    pub rank: usize,
    pub receives: bool,
    pub local: bool,
    pub heard: bool,
    pub shared: bool,
    pub main: bool,
    pub feeds: Vec<Feed>,
}

#[derive(Debug)]
pub struct MixGraph {
    pub nodes: Vec<MixNode>,
}

impl MixGraph {
    pub fn receives(&self, index: usize) -> bool {
        self.nodes[index].receives
    }
}

fn rank(nodes: &mut [MixNode], degree: &mut [usize]) -> Result<Vec<usize>> {
    let n = nodes.len();
    let mut order: Vec<_> = (0..n).filter(|&i| degree[i] == 0).collect();
    for rank in 0..n {
        let Some(&i) = order.get(rank) else {
            anyhow::bail!(
                "This route would create feedback. Check outputs, sends and sidechain keys."
            );
        };
        nodes[i].rank = rank;
        for feed in &nodes[i].feeds {
            degree[feed.to] -= 1;
            if degree[feed.to] == 0 {
                order.push(feed.to);
            }
        }
    }
    Ok(order)
}

impl Project {
    pub(crate) fn add_bus(
        &mut self,
        id: u64,
        name: Option<&str>,
        tracks: &[u64],
        fx: Option<EffectKind>,
    ) -> Result<()> {
        let mut members: HashSet<_> = tracks.iter().copied().collect();
        ensure!(!members.is_empty(), "Choose at least one track");
        ensure!(members.len() == tracks.len(), "Select each track only once");
        let mut bus = Track {
            id,
            gain: 1.,
            reverb: 0.,
            color: (self.tracks.len() % usize::from(COLOR_COUNT)) as u8,
            name: name.map(str::to_owned).unwrap_or_else(|| {
                fx.map_or_else(|| "Bus".into(), |kind| format!("{} return", kind.name()))
            }),
            ..Track::default()
        };
        if let Some(kind) = fx {
            bus.inserts.push(Effect {
                mix: 1.,
                ..Effect::new(kind)
            });
        }
        let mut parent = None;
        for track in &mut self.tracks {
            if members.remove(&track.id) {
                if fx.is_some() {
                    track.routing.send(id, Some(-12.), false)?;
                } else {
                    let old = track.routing.output.replace(id);
                    if old != *parent.get_or_insert(old) {
                        parent = Some(None);
                    }
                }
            }
        }
        ensure!(
            members.is_empty(),
            "One or more bus members no longer exist"
        );
        bus.routing.output = parent.flatten();
        self.tracks.push(bus);
        Ok(())
    }

    pub fn has_routing(&self) -> bool {
        self.tracks.iter().any(|t| !t.routing.is_empty())
    }

    pub fn audible_tracks(&self) -> Vec<bool> {
        let solo = self.tracks.iter().any(|t| t.solo);
        if !self.has_routing() || !solo && !self.tracks.iter().any(|t| t.muted) {
            return self
                .tracks
                .iter()
                .map(|t| !t.muted && (!solo || t.solo))
                .collect();
        }
        let Ok(graph) = self.mix_graph() else {
            return vec![false; self.tracks.len()];
        };
        let mut order = vec![0; self.tracks.len()];
        let mut audible = vec![false; self.tracks.len()];
        for (i, node) in graph.nodes.iter().enumerate() {
            order[node.rank] = i;
        }
        for i in order.into_iter().rev() {
            let node = &graph.nodes[i];
            let track = &self.tracks[i];
            let shared = node.shared
                && [Param::Delay, Param::Reverb].into_iter().any(|p| {
                    track.curve(p).map_or(track.base(p) > 0., |lane| {
                        lane.points.iter().any(|p| p.value > 0.)
                    })
                });
            audible[i] = node.main
                || shared
                || node
                    .feeds
                    .iter()
                    .any(|f| !matches!(f.tap, Tap::Key { .. }) && audible[f.to]);
        }
        for (local, node) in audible.iter_mut().zip(graph.nodes) {
            *local &= node.local;
        }
        audible
    }

    pub fn audible_parts(&self) -> impl Iterator<Item = &Track> {
        self.tracks
            .iter()
            .zip(self.audible_tracks())
            .filter_map(|(t, enabled)| enabled.then_some(t))
    }

    pub fn mix_graph(&self) -> Result<MixGraph> {
        let tracks = &self.tracks;
        let n = tracks.len();
        let mut nodes: Vec<_> = (0..n).map(|_| MixNode::default()).collect();
        let indices: HashMap<_, _> = tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        ensure!(indices.len() == n, "Duplicate track ID in mixer");
        let index = |id| {
            indices
                .get(&id)
                .copied()
                .with_context(|| format!("No mixer track {id}"))
        };
        let mut degree = vec![0usize; n];
        let mut wire = |from: usize, to: usize, tap| -> Result<()> {
            ensure!(from != to, "A track cannot route to itself");
            nodes[from].feeds.push(Feed { to, tap });
            nodes[to].receives |= !matches!(tap, Tap::Key { .. });
            degree[to] += 1;
            Ok(())
        };
        let mut seen = vec![n; n];
        for (i, track) in tracks.iter().enumerate() {
            let routing = &track.routing;
            if let Some(output) = routing.output {
                let to = index(output)?;
                seen[to] = i;
                wire(i, to, Tap::Output)?;
            }
            for &MixSend { target, db, pre } in &routing.sends {
                ensure!(
                    (-90. ..=12.).contains(&db),
                    "Send level must be −90 to +12 dB"
                );
                let to = index(target)?;
                ensure!(seen[to] != i, "Audio is already routed to track {target}");
                seen[to] = i;
                wire(i, to, Tap::Send { db, pre })?;
            }
            if let Some(duck) = routing.duck {
                duck.validate()?;
                wire(index(duck.source)?, i, Tap::Key { pre: duck.pre })?;
            }
        }

        let mut order = rank(&mut nodes, &mut degree)?;
        let sources = self.print_sources();
        if !sources.is_empty() {
            let parked: Vec<_> = tracks.iter().map(|t| t.parked(&sources)).collect();
            for (i, node) in nodes.iter_mut().enumerate() {
                node.feeds.retain(|feed| !parked[i] && !parked[feed.to]);
                for feed in &node.feeds {
                    degree[feed.to] += 1;
                }
            }
            order = rank(&mut nodes, &mut degree)?;
        }

        let solo = tracks.iter().any(|t| t.solo);
        let mut upstream: Vec<_> = tracks.iter().map(|t| !solo || t.solo).collect();
        let mut downstream = upstream.clone();
        for &i in &order {
            if downstream[i] && !tracks[i].muted {
                for feed in &nodes[i].feeds {
                    if !matches!(feed.tap, Tap::Key { .. }) {
                        downstream[feed.to] = true;
                    }
                }
            }
        }
        let mut detector = vec![false; n];
        for &i in order.iter().rev() {
            let node = &mut nodes[i];
            node.feeds.retain(|&Feed { to, tap }| {
                if tracks[i].muted || tracks[to].muted {
                    return false;
                }
                if matches!(tap, Tap::Key { .. }) {
                    let needed = upstream[to] || downstream[to] || detector[to];
                    detector[i] |= needed;
                    return needed;
                }
                upstream[i] |= upstream[to];
                detector[i] |= detector[to] && !downstream[to];
                downstream[i] || upstream[to] || detector[to] && !downstream[to]
            });
            node.local = !tracks[i].muted && (upstream[i] || detector[i] && !downstream[i]);
            node.shared = !tracks[i].muted && downstream[i];
            node.main = node.shared && tracks[i].routing.output.is_none();
            node.heard = node.shared || !tracks[i].muted && upstream[i];
        }
        Ok(MixGraph { nodes })
    }
}
