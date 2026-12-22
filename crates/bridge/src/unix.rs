use super::{Call, Cancel, MAX_INPUT};
use anyhow::{Context, Result, bail, ensure};
use cadence_core::{Request, Response};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{self, RecvFlags};
use rustix::process::geteuid;
use std::env;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_CLIENTS: usize = 8;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(180);
const RECONCILE: &str = "Studio reply lost; check the live revision before retrying any edit";

pub struct Server {
    inbox: mpsc::Receiver<Call>,
    stop: UnixStream,
    worker: Option<JoinHandle<()>>,
    _endpoint: Endpoint,
}

pub(super) struct Ticket {
    deadline: Instant,
    client: Arc<UnixStream>,
    accepted: mpsc::SyncSender<()>,
}

impl Ticket {
    fn valid(&self) -> bool {
        let flags = RecvFlags::PEEK | RecvFlags::DONTWAIT;
        Instant::now() < self.deadline
            && matches!(
                net::recv(&self.client, &mut [0u8; 1][..], flags),
                Err(rustix::io::Errno::AGAIN)
            )
    }
}

impl Server {
    pub fn address(&self) -> Option<&Path> {
        Some(&self._endpoint.path)
    }

    pub fn try_recv(&self) -> Option<Call> {
        while let Ok(call) = self.inbox.try_recv() {
            if call.ticket.valid() && call.ticket.accepted.try_send(()).is_ok() {
                return Some(call);
            }
        }
        None
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(std::net::Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn socket_path() -> PathBuf {
    if let Some(path) = env::var_os("CADENCE_SOCKET") {
        return path.into();
    }
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| "/tmp".into());
    root.join(format!("cadence-{}", geteuid().as_raw()))
        .join("studio.sock")
}

fn check_dir(path: &Path, create: bool) -> Result<()> {
    ensure!(
        path.is_absolute() && path.file_name().is_some(),
        "CADENCE_SOCKET must be an absolute socket path"
    );
    let dir = path.parent().unwrap();
    if create {
        match fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            other => other?,
        }
    }
    let meta = dir.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.mode() & 0o077 == 0 && meta.uid() == geteuid().as_raw(),
        "Use a private directory you own (mode 0700) for CADENCE_SOCKET, not {}",
        dir.display()
    );
    Ok(())
}

fn check_socket(path: &Path) -> Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.file_type().is_socket() && meta.uid() == geteuid().as_raw(),
        "Not a socket owned by this user: {}",
        path.display()
    );
    Ok(meta)
}

struct Endpoint {
    path: PathBuf,
    inode: u64,
    _lock: File,
}

impl Endpoint {
    fn bind(path: &Path) -> Result<(Self, UnixListener)> {
        check_dir(path, true)?;
        let mut lock_name = path.as_os_str().to_owned();
        lock_name.push(".lock");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(
                rustix::fs::OFlags::NOFOLLOW.bits() as i32
                    | rustix::fs::OFlags::NONBLOCK.bits() as i32,
            )
            .open(lock_name)?;
        ensure!(
            lock.metadata()?.is_file(),
            "Not a regular Cadence lock file"
        );
        lock.try_lock().context("Another studio controls this socket; set a distinct CADENCE_SOCKET for a second session")?;
        if path.try_exists()? {
            check_socket(path)?;
            match connect(path) {
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => fs::remove_file(path)?,
                _ => bail!("Socket already in use; choose another CADENCE_SOCKET"),
            }
        }
        let listener = UnixListener::bind(path)?;
        let endpoint = Self {
            path: path.into(),
            inode: check_socket(path)?.ino(),
            _lock: lock,
        };
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok((endpoint, listener))
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if check_socket(&self.path).is_ok_and(|meta| meta.ino() == self.inode) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(target_os = "linux")]
fn connect(path: &Path) -> io::Result<UnixStream> {
    use net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
    let flags = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
    let fd = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)?;
    net::connect(&fd, &SocketAddrUnix::new(path)?)?;
    let stream = UnixStream::from(fd);
    stream.set_nonblocking(false)?;
    Ok(stream)
}

#[cfg(not(target_os = "linux"))]
fn connect(path: &Path) -> io::Result<UnixStream> {
    UnixStream::connect(path)
}

pub fn listen(wake: impl Fn() + Send + Sync + 'static) -> Result<Server> {
    listen_at(&socket_path(), wake)
}

fn listen_at(path: &Path, wake: impl Fn() + Send + Sync + 'static) -> Result<Server> {
    let (endpoint, listener) = Endpoint::bind(path)
        .with_context(|| format!("Could not start Cadence control at {}", path.display()))?;
    let (stop, shutdown) = UnixStream::pair()?;
    let (tx, inbox) = mpsc::sync_channel(MAX_CLIENTS);
    let wake = Arc::new(wake);
    let worker = thread::Builder::new()
        .name("cadence-ipc".into())
        .spawn(move || {
            let mut fds = [
                PollFd::new(&listener, PollFlags::IN),
                PollFd::new(&shutdown, PollFlags::IN),
            ];
            loop {
                match poll(&mut fds, None) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(_) => break,
                    Ok(_) if !fds[1].revents().is_empty() => break,
                    Ok(_) => {}
                }
                let stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => continue,
                    Err(_) => break,
                };
                if Arc::strong_count(&wake) > MAX_CLIENTS {
                    let _ = stream.set_nonblocking(true);
                    let _ = (&stream).write(b"{\"Err\":\"Studio busy; wait for an outstanding call\"}\n");
                    continue;
                }
                let (tx, wake) = (tx.clone(), wake.clone());
                let _ = thread::Builder::new()
                    .name("cadence-call".into())
                    .spawn(move || {
                        if stream.set_nonblocking(false).is_err() {
                            return;
                        }
                        let stream = Arc::new(stream);
                        let reply = forward(&stream, &tx, &*wake).map_err(|e| format!("{e:#}"));
                        let bytes = encode(&reply, MAX_OUTPUT).unwrap_or_else(|_| {
                            br#"{"Err":"Reply exceeds 8 MiB; inspect a smaller section or track"}"#.to_vec()
                        });
                        let _ = write_frame(&stream, bytes);
                    });
            }
        })?;
    Ok(Server {
        inbox,
        stop,
        worker: Some(worker),
        _endpoint: endpoint,
    })
}

fn forward(
    stream: &Arc<UnixStream>,
    tx: &mpsc::SyncSender<Call>,
    wake: &dyn Fn(),
) -> Result<Response> {
    let input = read_frame(stream, MAX_INPUT, IO_TIMEOUT)?;
    let request = crate::schema::parse(serde_json::from_slice(&input)?)?;
    let (reply, rx) = mpsc::sync_channel(1);
    let (accepted, queued) = mpsc::sync_channel(1);
    let ticket = Ticket {
        deadline: Instant::now() + IO_TIMEOUT,
        client: stream.clone(),
        accepted,
    };
    tx.try_send(Call {
        request,
        reply,
        ticket,
    })
    .map_err(|_| anyhow::anyhow!("Studio queue full or closed"))?;
    wake();
    queued
        .recv_timeout(IO_TIMEOUT)
        .context("Studio unavailable; request expired before dispatch")?;
    rx.recv_timeout(RESPONSE_TIMEOUT).context(RECONCILE)
}

pub(crate) fn send(request: &Request, cancel: &Cancel) -> Result<Response> {
    send_to(&socket_path(), request, cancel)
}

fn send_to(path: &Path, request: &Request, cancel: &Cancel) -> Result<Response> {
    let stream = (|| -> Result<_> {
        check_dir(path, false)?;
        check_socket(path)?;
        Ok(connect(path)?)
    })().with_context(|| format!(
        "Cannot reach the live studio at {}. Launch Cadence first and use the same CADENCE_SOCKET in both processes",
        path.display()
    ))?;
    *cancel.socket.lock().unwrap() = Some(stream.try_clone()?);
    ensure!(!cancel.stopped(), "Cancelled");
    write_frame(&stream, encode(request, MAX_INPUT)?)?;
    let bytes =
        read_frame(&stream, MAX_OUTPUT, RESPONSE_TIMEOUT + IO_TIMEOUT).context(RECONCILE)?;
    let reply: Result<Response, String> = serde_json::from_slice(&bytes).context(RECONCILE)?;
    reply.map_err(anyhow::Error::msg)
}

fn encode(value: &impl serde::Serialize, size: usize) -> Result<Vec<u8>> {
    struct Bounded(Vec<u8>, usize);
    impl Write for Bounded {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > self.1 - self.0.len() {
                return Err(io::Error::other(format!(
                    "Message exceeds {} bytes",
                    self.1
                )));
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Bounded(Vec::new(), size);
    serde_json::to_writer(&mut writer, value)?;
    Ok(writer.0)
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| ErrorKind::TimedOut.into())
}

fn write_frame(mut socket: &UnixStream, mut bytes: Vec<u8>) -> io::Result<()> {
    let deadline = Instant::now() + IO_TIMEOUT;
    bytes.push(b'\n');
    let mut data = bytes.as_slice();
    while !data.is_empty() {
        socket.set_write_timeout(Some(remaining(deadline)?))?;
        match socket.write(data)? {
            0 => return Err(ErrorKind::WriteZero.into()),
            n => data = &data[n..],
        }
    }
    Ok(())
}

fn read_frame(mut socket: &UnixStream, max: usize, timeout: Duration) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut buf = [0; 8192];
    let mut bytes = Vec::new();
    loop {
        socket.set_read_timeout(Some(remaining(deadline)?))?;
        let n = socket.read(&mut buf)?;
        ensure!(n != 0, "Connection closed");
        let newline = buf[..n].iter().position(|b| *b == b'\n');
        let end = newline.unwrap_or(n);
        ensure!(bytes.len() + end <= max, "Message exceeds {max} bytes");
        bytes.extend_from_slice(&buf[..end]);
        if newline.is_some() {
            ensure!(end + 1 == n, "Only one request per connection");
            return Ok(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::Command;
    use serde_json::json;
    use tempfile::tempdir;

    fn status() -> Request {
        Request {
            command: Command::Status,
            if_revision: None,
        }
    }

    #[test]
    fn private_endpoint_exclusive_and_restartable() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("private/studio.sock");
        let server = listen_at(&path, || {}).unwrap();
        assert_eq!(
            path.parent().unwrap().metadata().unwrap().mode() & 0o777,
            0o700
        );
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        assert!(listen_at(&path, || {}).is_err());
        drop(server);
        assert!(!path.exists());
        assert!(send_to(&path, &status(), &Cancel::default()).is_err());
        drop(UnixListener::bind(&path).unwrap());
        drop(listen_at(&path, || {}).unwrap());
        assert!(!path.exists());
        fs::write(&path, b"do not erase").unwrap();
        assert!(listen_at(&path, || {}).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"do not erase");
    }

    #[test]
    fn refuses_public_and_symlink_endpoints() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join("public");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.join("studio.sock");
        assert!(listen_at(&path, || {}).is_err());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(&dir, &alias).unwrap();
        assert!(listen_at(&alias.join("studio.sock"), || {}).is_err());
        let _other = UnixListener::bind(dir.join("other")).unwrap();
        std::os::unix::fs::symlink(dir.join("other"), &path).unwrap();
        assert!(listen_at(&path, || {}).is_err());
        assert!(send_to(&path, &status(), &Cancel::default()).is_err());
    }

    #[test]
    fn wake_respond_cancel_and_reject_bad_frames() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("private/studio.sock");
        let (wake, rx) = mpsc::channel();
        let server = listen_at(&path, move || wake.send(()).unwrap()).unwrap();
        let wait = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        thread::scope(|scope| {
            let task = scope.spawn(|| send_to(&path, &status(), &Cancel::default()));
            wait();
            let call = server.try_recv().unwrap();
            assert!(matches!(call.request.command, Command::Status));
            call.respond(Response::success(12, json!({"beat":4})));
            let reply = task.join().unwrap().unwrap();
            assert_eq!(reply.revision, 12);
            assert_eq!(reply.data["beat"], 4);
        });
        let cancel = Cancel::default();
        thread::scope(|scope| {
            let task = scope.spawn(|| send_to(&path, &status(), &cancel));
            wait();
            cancel.stop();
            assert!(task.join().unwrap().is_err());
            assert!(
                server.try_recv().is_none(),
                "a cancelled call must not be applied"
            );
        });
        let stream = connect(&path).unwrap();
        write_frame(&stream, br#"{"command":{"op":"undo"}}"#.to_vec()).unwrap();
        let bytes = read_frame(&stream, 2048, IO_TIMEOUT).unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("if_revision"));
        assert!(server.try_recv().is_none());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn bounded_io_and_expired_ticket() {
        let (left, right) = UnixStream::pair().unwrap();
        write_frame(&left, vec![0; 12]).unwrap();
        assert!(read_frame(&right, 10, IO_TIMEOUT).is_err());
        assert!(encode(&vec![42; 10], 20).is_err());
        let mut ticket = Ticket {
            deadline: Instant::now() + IO_TIMEOUT,
            client: Arc::new(right),
            accepted: mpsc::sync_channel(1).0,
        };
        assert!(ticket.valid());
        ticket.deadline = Instant::now();
        assert!(!ticket.valid());
        ticket.deadline = Instant::now() + IO_TIMEOUT;
        drop(left);
        assert!(!ticket.valid());
    }
}
