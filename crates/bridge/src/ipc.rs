#[cfg(not(unix))]
use anyhow::Result;
use cadence_core::{Request, Response};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

pub(crate) const MAX_INPUT: usize = 1024 * 1024;

#[derive(Default)]
pub(crate) struct Cancel {
    stopped: AtomicBool,
    #[cfg(unix)]
    socket: std::sync::Mutex<Option<std::os::unix::net::UnixStream>>,
}

impl Cancel {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        #[cfg(unix)]
        if let Some(socket) = self.socket.lock().unwrap().as_ref() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

pub struct Call {
    pub request: Request,
    reply: mpsc::SyncSender<Response>,
}

impl Call {
    pub fn local(request: Request) -> (Self, mpsc::Receiver<Response>) {
        let (reply, receive) = mpsc::sync_channel(1);
        (Self { request, reply }, receive)
    }

    pub fn respond(self, response: Response) {
        let _ = self.reply.try_send(response);
    }
}

#[cfg(unix)]
#[path = "unix.rs"]
mod local;
#[cfg(unix)]
pub(crate) use local::send;
#[cfg(unix)]
pub use local::{Server, listen};

#[cfg(not(unix))]
const UNSUPPORTED: &str = "Private Cadence IPC currently requires Unix (Linux or macOS)";

#[cfg(not(unix))]
pub struct Server;

#[cfg(not(unix))]
impl Server {
    pub fn address(&self) -> Option<&std::path::Path> {
        None
    }

    pub fn try_recv(&self) -> Option<Call> {
        None
    }
}

#[cfg(not(unix))]
pub fn listen(_: impl Fn() + Send + Sync + 'static) -> Result<Server> {
    anyhow::bail!(UNSUPPORTED)
}

#[cfg(not(unix))]
pub(crate) fn send(_: &Request, _: &Cancel) -> Result<Response> {
    anyhow::bail!(UNSUPPORTED)
}
