mod native;
mod sandbox;

use super::*;
use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::{Read, Write},
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const MAX_PACKET: usize = 8 << 20;
const START: Duration = Duration::from_secs(6);
const PROCESS: Duration = Duration::from_millis(750);

#[derive(Serialize, Deserialize)]
enum Open {
    List(Candidate),
    Probe(Candidate, String),
    Play {
        rate: u32,
        devices: Vec<(Candidate, String, Plugin)>,
    },
}

#[derive(Serialize, Deserialize)]
enum Ready {
    List(Vec<String>),
    Probe(Descriptor),
    Play(usize),
}

fn write_until(socket: &mut UnixStream, mut buf: &[u8], deadline: Instant) -> Result<()> {
    while !buf.is_empty() {
        let left = deadline
            .checked_duration_since(Instant::now())
            .context("Plug-in worker timed out")?;
        socket.set_write_timeout(Some(left))?;
        let n = socket
            .write(buf)
            .context("Plug-in worker stopped reading")?;
        ensure!(n > 0, "Plug-in worker stopped");
        buf = &buf[n..];
    }
    Ok(())
}

fn write_packet(
    socket: &mut UnixStream,
    value: &impl Serialize,
    deadline: Option<Instant>,
) -> Result<()> {
    let buf = serde_json::to_vec(value)?;
    ensure!(buf.len() <= MAX_PACKET, "Plug-in message too large");
    let len = (buf.len() as u32).to_le_bytes();
    if let Some(end) = deadline {
        write_until(socket, &len, end)?;
        write_until(socket, &buf, end)?;
    } else {
        socket.write_all(&len)?;
        socket.write_all(&buf)?;
    }
    Ok(())
}

fn read_until(
    socket: &mut UnixStream,
    mut buf: &mut [u8],
    deadline: Option<Instant>,
) -> Result<()> {
    while !buf.is_empty() {
        if let Some(end) = deadline {
            let left = end
                .checked_duration_since(Instant::now())
                .context("Plug-in worker timed out")?;
            socket.set_read_timeout(Some(left))?;
        }
        let len = socket
            .read(buf)
            .context("Plug-in worker timed out or stopped")?;
        ensure!(len > 0, "Plug-in worker stopped");
        buf = &mut buf[len..];
    }
    Ok(())
}

fn read_packet<T: DeserializeOwned>(
    socket: &mut UnixStream,
    deadline: Option<Instant>,
) -> Result<T> {
    let mut len = [0; 4];
    read_until(socket, &mut len, deadline)?;
    let len = u32::from_le_bytes(len) as usize;
    ensure!(len <= MAX_PACKET, "Invalid plug-in response");
    let mut bytes = vec![0; len];
    read_until(socket, &mut bytes, deadline)?;
    Ok(serde_json::from_slice(&bytes)?)
}

struct Permit;
static CHILDREN: AtomicUsize = AtomicUsize::new(0);

impl Permit {
    fn acquire() -> Result<Self> {
        ensure!(
            CHILDREN
                .try_update(Ordering::AcqRel, Ordering::Relaxed, |n| (n < 64)
                    .then_some(n + 1))
                .is_ok(),
            "Plug-in worker budget in use; print or bypass a track"
        );
        Ok(Self)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        CHILDREN.fetch_sub(1, Ordering::Release);
    }
}

pub struct Worker {
    child: Child,
    socket: UnixStream,
    _permit: Permit,
    data: Vec<u8>,
}

pub(crate) fn probe(binary: &Candidate) -> Result<Vec<Descriptor>> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let (_, Ready::List(ids)) = Worker::start(Open::List(binary.clone()), deadline)? else {
        anyhow::bail!("Invalid plug-in factory");
    };
    ensure!(ids.len() <= 1024, "Too many plug-in descriptors");
    let mut accepted = Vec::new();
    let mut bytes = 0;
    let mut last = None;
    for id in ids {
        if Instant::now() >= deadline {
            break;
        }
        if id.is_empty() || id.len() > 512 {
            continue;
        }
        match Worker::start(Open::Probe(binary.clone(), id.clone()), deadline) {
            Ok((_, Ready::Probe(device))) if id == device.class_id => {
                device.validate()?;
                bytes += serde_json::to_vec(&device)?.len();
                ensure!(
                    bytes <= 32 << 20,
                    "Plug-in descriptors exceed the shelf budget"
                );
                accepted.push(device);
            }
            Ok(_) => anyhow::bail!("Unexpected plug-in device identity"),
            Err(err) => last = Some(err),
        }
    }
    if accepted.is_empty()
        && let Some(err) = last
    {
        return Err(err);
    }
    Ok(accepted)
}

impl Worker {
    fn start(open: Open, end: Instant) -> Result<(Self, Ready)> {
        let permit = Permit::acquire()?;
        let (socket, input) = UnixStream::pair()?;
        socket.set_write_timeout(Some(PROCESS))?;
        let child = Command::new("/proc/self/exe")
            .arg("--clap-worker")
            .env_clear()
            .current_dir("/")
            .stdin(OwnedFd::from(input))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not start plug-in worker")?;
        let mut worker = Self {
            child,
            socket,
            _permit: permit,
            data: Vec::with_capacity(8192),
        };
        let deadline = end.min(Instant::now() + START);
        write_packet(&mut worker.socket, &open, Some(deadline))?;
        let response: Result<Ready, String> = read_packet(&mut worker.socket, Some(deadline))?;
        let list = response.map_err(|text| {
            anyhow::anyhow!(
                "{}",
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(192)
                    .collect::<String>()
            )
        })?;
        Ok((worker, list))
    }

    pub fn open(slots: &[Plugin], rate: u32, latency: usize) -> Result<Self> {
        check(slots)?;
        let devices = slots
            .iter()
            .filter(|s| !s.bypass)
            .map(|s| {
                let entry = lookup(&s.id).context("Plug-in approval changed")?;
                Ok((
                    entry.binary.clone(),
                    entry.descriptor.class_id.clone(),
                    s.clone(),
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(!devices.is_empty(), "No active plug-in devices");
        let (worker, Ready::Play(reported)) =
            Self::start(Open::Play { devices, rate }, Instant::now() + START)?
        else {
            anyhow::bail!("Plug-in worker could not activate this chain")
        };
        ensure!(
            reported == latency,
            "Plug-in latency changed at {rate} Hz; try another rate or bypass"
        );
        Ok(worker)
    }

    pub fn update(&mut self, slots: &[Plugin]) -> Result<()> {
        check(slots)?;
        let deadline = Instant::now() + PROCESS;
        write_until(&mut self.socket, b"U", deadline)?;
        write_packet(
            &mut self.socket,
            &slots.iter().filter(|s| !s.bypass).collect::<Vec<_>>(),
            Some(deadline),
        )
    }

    pub fn process(&mut self, block: &Block) -> Result<Frames> {
        let out = &mut self.data;
        out.clear();
        out.push(b'P');
        out.push(block.reset as u8);
        out.push(block.playing as u8);
        out.extend_from_slice(&block.beat.to_le_bytes());
        out.extend_from_slice(&block.bpm.to_le_bytes());
        out.extend_from_slice(&block.motion.to_le_bytes());
        ensure!(block.count <= EVENTS, "Too many events");
        out.extend_from_slice(&(block.count as u16).to_le_bytes());
        out.extend_from_slice(&block.seconds.to_le_bytes());
        for note in &block.notes[..block.count] {
            out.extend_from_slice(&note.time.to_le_bytes());
            out.push(note.pitch);
            out.extend_from_slice(&note.velocity.to_le_bytes());
            out.extend_from_slice(&note.id.to_le_bytes());
        }
        append_frames(out, &block.frames);
        let deadline = Instant::now() + PROCESS;
        write_until(&mut self.socket, out, deadline)?;
        let mut response = [0; BLOCK * 8];
        read_until(&mut self.socket, &mut response, Some(deadline))?;
        let result = frames(&response);
        ensure!(
            result
                .iter()
                .flatten()
                .all(|x| x.is_finite() && x.abs() <= 64.),
            "Plug-in returned unsafe audio"
        );
        Ok(result)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        let end = Instant::now() + Duration::from_millis(20);
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn frames(bytes: &[u8; BLOCK * 8]) -> Frames {
    let mut result = [[0.; 2]; BLOCK];
    for (value, b) in result.iter_mut().flatten().zip(bytes.as_chunks::<4>().0) {
        *value = f32::from_le_bytes(*b);
    }
    result
}

fn append_frames(out: &mut Vec<u8>, input: &Frames) {
    for v in input.iter().flatten() {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn block(input: &mut UnixStream) -> Result<Block> {
    let mut header = [0; 32];
    input.read_exact(&mut header)?;
    let mut block = Block {
        reset: header[0] != 0,
        playing: header[1] != 0,
        beat: f64::from_le_bytes(header[2..10].try_into()?),
        bpm: f64::from_le_bytes(header[10..18].try_into()?),
        motion: f32::from_le_bytes(header[18..22].try_into()?),
        count: u16::from_le_bytes(header[22..24].try_into()?) as usize,
        seconds: f64::from_le_bytes(header[24..32].try_into()?),
        ..Block::default()
    };
    ensure!(block.count <= EVENTS, "Invalid event count");
    for note in &mut block.notes[..block.count] {
        let mut buf = [0; 11];
        input.read_exact(&mut buf)?;
        note.time = u16::from_le_bytes(buf[..2].try_into()?);
        note.pitch = buf[2];
        note.velocity = f32::from_le_bytes(buf[3..7].try_into()?);
        note.id = i32::from_le_bytes(buf[7..].try_into()?);
    }
    let mut buf = [0; BLOCK * 8];
    input.read_exact(&mut buf)?;
    block.frames = frames(&buf);
    Ok(block)
}

pub fn worker_main() -> Result<()> {
    sandbox::prepare()?;
    let mut socket = unsafe { UnixStream::from_raw_fd(0) };
    let request: Open = read_packet(&mut socket, Some(Instant::now() + START))?;
    socket.set_read_timeout(None)?;
    let mut chain = match native::open(request) {
        Ok((list, rack)) => {
            write_packet(&mut socket, &Result::<_, String>::Ok(list), None)?;
            rack
        }
        Err(err) => {
            return write_packet(&mut socket, &Result::<Ready, _>::Err(err.to_string()), None);
        }
    };
    let mut bytes = Vec::with_capacity(BLOCK * 8);
    let mut op = [0];
    while socket.read_exact(&mut op).is_ok() {
        match op[0] {
            b'U' => chain.update(read_packet(&mut socket, None)?)?,
            b'P' => {
                let mut block = block(&mut socket)?;
                chain.process(&mut block)?;
                bytes.clear();
                append_frames(&mut bytes, &block.frames);
                socket.write_all(&bytes)?;
            }
            _ => break,
        }
    }
    Ok(())
}
