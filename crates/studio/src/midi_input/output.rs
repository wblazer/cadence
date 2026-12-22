mod timeline;

use super::device::{self, Port, Updates};
use crate::studio::Studio;
use cadence_core::Expression;
use midir::MidiOutput;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    },
    time::{Duration, Instant},
};
use timeline::{Clock, Command, Player};

#[derive(Default)]
pub(crate) struct Hardware {
    ports: Vec<Port>,
    scan: Option<Updates<Vec<Port>>>,
    link: Option<Link>,
    pub scanned: bool,
    pub error: Option<String>,
    pub channel: u8,
    pub thru: bool,
}

struct Link {
    port: Port,
    track: u64,
    ready: bool,
    updates: Updates<()>,
    sender: SyncSender<Command>,
    done: Receiver<()>,
    stop: Arc<AtomicBool>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.sender.try_send(Command::Close);
        let _ = self.done.recv_timeout(Duration::from_millis(90));
    }
}

fn client() -> Result<MidiOutput, String> {
    MidiOutput::new("Cadence")
        .map_err(|_| "MIDI output unavailable. Check device permissions.".into())
}

fn run(
    port: Port,
    mut player: Player,
    stop: Arc<AtomicBool>,
    incoming: Receiver<Command>,
    ready: &dyn Fn(()),
) -> Result<(), String> {
    let output = client()?;
    let monitor = client()?;
    let destination = output
        .find_port_by_id(&port.id)
        .filter(|p| output.port_name(p).ok().as_ref() == Some(&port.name))
        .ok_or("MIDI output changed. Refresh and choose it again.")?;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut connection = output
        .connect(&destination, "Cadence notes")
        .map_err(|e| format!("Couldn't connect MIDI output: {e}"))?;
    let mut send = |bytes: &[u8]| {
        connection
            .send(bytes)
            .map_err(|e| format!("MIDI output failed: {e}"))
    };
    ready(());
    let mut checked = Instant::now();
    let result = loop {
        if stop.load(Ordering::Acquire) {
            break Ok(());
        }
        if checked.elapsed() >= Duration::from_millis(250) {
            if monitor.port_name(&destination).ok().as_ref() != Some(&port.name) {
                break Err("MIDI output disconnected. Refresh to reconnect.".into());
            }
            checked = Instant::now();
        }
        let delay = player.advance(Instant::now());
        if let Err(error) = player.flush(&mut send) {
            break Err(error);
        }
        match incoming.recv_timeout(delay) {
            Ok(Command::Close) | Err(RecvTimeoutError::Disconnected) => break Ok(()),
            Ok(command) => player.accept(command),
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    player.accept(Command::Close);
    let _ = player.flush(send);
    result
}

impl Hardware {
    pub fn channel(&self) -> u8 {
        self.channel + 1
    }

    pub fn track(&self) -> Option<u64> {
        self.link.as_ref().map(|l| l.track)
    }

    pub fn connected(&self) -> Option<&str> {
        self.link
            .as_ref()
            .filter(|l| l.ready)
            .map(|l| l.port.label())
    }

    pub fn busy(&self) -> bool {
        self.scan.is_some() || self.link.as_ref().is_some_and(|l| !l.ready)
    }

    pub fn status(&self) -> Value {
        json!({"port":self.connected(),"track":self.track(),"channel":self.channel(),"live":self.thru,
            "busy":self.busy(),"error":self.error})
    }

    pub fn ports(&self) -> impl Iterator<Item = &str> {
        self.ports.iter().map(Port::label)
    }

    pub fn disconnect(&mut self) {
        self.link = None;
        self.thru = false;
    }

    fn send(&mut self, command: Command) {
        if let Some(link) = &self.link
            && link.sender.try_send(command).is_err()
        {
            self.disconnect();
            self.error = Some("MIDI output stopped or overloaded. Refresh to reconnect.".into());
        }
    }

    pub fn key(&mut self, track: u64, pitch: u8, velocity: u8) {
        if self.thru && self.track() == Some(track) {
            self.send(Command::Key(pitch, velocity));
        }
    }

    pub fn expression(&mut self, track: u64, state: Expression) {
        if self.thru && self.track() == Some(track) {
            self.send(Command::Wheel(state));
        }
    }

    pub fn panic(&mut self) {
        self.send(Command::Panic);
    }
    pub fn stop(&mut self) {
        self.send(Command::Stop);
    }

    fn poll(&mut self) -> Result<bool, String> {
        let mut changed = false;
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(result) => {
                    self.scan = None;
                    self.scanned = true;
                    self.ports.clear();
                    self.ports = result?;
                    changed = true;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.scan = None;
                    return Err("MIDI output scan stopped. Refresh to retry.".into());
                }
            }
        }
        if let Some(link) = &mut self.link {
            loop {
                match link.updates.try_recv() {
                    Ok(Ok(())) => {
                        link.ready = true;
                        changed = true;
                    }
                    Ok(Err(error)) => return Err(error),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        return Err("MIDI output stopped. Refresh to retry.".into());
                    }
                }
            }
        }
        Ok(changed)
    }
}

impl Studio {
    pub fn scan_outputs(&mut self) {
        let Some(wake) = self.midi_waker() else {
            return;
        };
        let hardware = &mut self.midi_input.output;
        if hardware.busy() || hardware.track().is_some() {
            return;
        }
        hardware.error = None;
        match device::worker(wake, |ready| {
            let output = client()?;
            ready(
                output
                    .ports()
                    .into_iter()
                    .filter_map(|p| {
                        Some(Port {
                            name: output.port_name(&p).ok()?,
                            id: p.id(),
                        })
                    })
                    .collect(),
            );
            Ok(())
        }) {
            Ok(updates) => hardware.scan = Some(updates),
            Err(error) => hardware.error = Some(error),
        }
    }

    fn output_clock(&self) -> Clock {
        Clock {
            project: self
                .recording
                .as_ref()
                .and_then(|r| r.monitored.clone())
                .unwrap_or_else(|| self.playback_document().clone()),
            beat: self.status.beat,
            playing: self.status.playing && !self.launcher.active(),
            at: Instant::now(),
        }
    }

    pub fn connect_output(&mut self, index: usize, track: u64) {
        let Some(wake) = self.midi_waker() else {
            return;
        };
        if self.session.project().track(track).is_none() {
            return;
        }
        let clock = self.output_clock();
        let hardware = &mut self.midi_input.output;
        let Some(port) = hardware.ports.get(index).cloned() else {
            return;
        };
        if hardware.busy() || hardware.track().is_some() {
            return;
        }
        let channel = hardware.channel();
        let (sender, incoming) = mpsc::sync_channel(512);
        let (ack, done) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let selected = port.clone();
        hardware.error = None;
        match device::worker(wake, move |ready| {
            let result = run(
                selected,
                Player::new(track, channel, clock),
                cancelled,
                incoming,
                ready,
            );
            let _ = ack.send(());
            result
        }) {
            Ok(updates) => {
                hardware.link = Some(Link {
                    port,
                    track,
                    ready: false,
                    updates,
                    sender,
                    done,
                    stop,
                })
            }
            Err(error) => hardware.error = Some(error),
        }
    }

    pub fn sync_output(&mut self) {
        if let Some(id) = self.midi_input.output.track() {
            if self.session.project().track(id).is_none() {
                self.midi_input.output.disconnect();
                self.message("MIDI output disconnected · Track removed");
                return;
            }
            self.midi_input
                .output
                .send(Command::Sync(self.output_clock()));
        }
    }

    pub fn pump_output(&mut self) -> bool {
        match self.midi_input.output.poll() {
            Ok(changed) => {
                self.sync_output();
                changed
            }
            Err(error) => {
                self.midi_input.output.disconnect();
                self.midi_input.output.error = Some(error.clone());
                self.error(error);
                true
            }
        }
    }
}
