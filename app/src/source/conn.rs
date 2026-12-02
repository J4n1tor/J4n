//! A connection the window can end from outside: `j4n_wire::Link` speaks the same lines, but a thread blocked in its read can
//! only be freed by J4n. Here a [`Stop`] (a handle on the same socket) shuts it down, and the read ends at once. The chat
//! feeds use it to drop a thread no tab shows any more, and the sender to read J4n's answers on a thread of their own.

use j4n_wire::{API, Client, Hello, IN_TASK, Server, line};
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// The longest line read from J4n (as `Link` reads it).
const MAX_READ: u64 = 64_000_000;
/// A socket path is at most 108 bytes; a longer one is reached through its folder's descriptor (as `Link` does).
const SHORT: usize = 100;

pub struct Conn {
    read: BufReader<UnixStream>,
    write: UnixStream,
}

/// Ends a [`Conn`] from another thread: its read returns the end of the stream.
#[derive(Debug)]
pub struct Stop(UnixStream);

impl Stop {
    pub fn stop(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// The writing half of a [`Conn`], for a thread other than the one that reads.
pub struct Writer(UnixStream);

impl Writer {
    pub fn send(&mut self, msg: &Client) -> io::Result<()> {
        write_line(&mut self.0, msg)
    }
}

impl Conn {
    /// Connects, says hello with `key`, and reads J4n's hello (as `Link::connect`).
    pub fn connect(sock: &Path, key: &str, client: &str) -> io::Result<(Conn, Hello)> {
        if std::env::var_os(IN_TASK).is_some() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "this program runs inside a task of J4n: J4n's questions are answered where J4n was started"));
        }
        let (path, _held) = reach(sock)?;
        let write = UnixStream::connect(&path)?;
        let mut conn = Conn { read: BufReader::new(write.try_clone()?), write };
        conn.send(&Client::Hello { api: API, client: client.into(), key: key.into() })?;
        match conn.take()? {
            Some(Server::Hello(hello)) if hello.api > API => Err(io::Error::other(format!("J4n speaks api {}, this client {API}: update the app", hello.api))),
            Some(Server::Hello(hello)) => Ok((conn, hello)),
            Some(Server::Error { why, code, .. }) => Err(io::Error::other(format!("{code:?}: {why}"))),
            Some(other) => Err(io::Error::other(format!("J4n answered the hello with {other:?}"))),
            None => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "J4n closed the connection")),
        }
    }

    pub fn send(&mut self, msg: &Client) -> io::Result<()> {
        write_line(&mut self.write, msg)
    }

    /// The next message; none at the end (J4n closed, or a [`Stop`]). A line that is no message is an error.
    pub fn take(&mut self) -> io::Result<Option<Server>> {
        match line(&mut self.read, MAX_READ)? {
            Some(text) => Server::read(&text).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            None => Ok(None),
        }
    }

    pub fn stopper(&self) -> io::Result<Stop> {
        self.write.try_clone().map(Stop)
    }

    pub fn writer(&self) -> io::Result<Writer> {
        self.write.try_clone().map(Writer)
    }
}

fn write_line(to: &mut UnixStream, msg: &Client) -> io::Result<()> {
    let mut text = serde_json::to_string(msg).map_err(io::Error::other)?;
    text.push('\n');
    to.write_all(text.as_bytes())
}

/// A path the socket can be named by, and the folder's descriptor that keeps it good until the connect.
fn reach(sock: &Path) -> io::Result<(PathBuf, Option<File>)> {
    if sock.as_os_str().len() < SHORT {
        return Ok((sock.to_path_buf(), None));
    }
    let (Some(dir), Some(name)) = (sock.parent(), sock.file_name()) else {
        return Ok((sock.to_path_buf(), None));
    };
    let held = File::open(dir)?;
    let path = PathBuf::from(format!("/proc/self/fd/{}", held.as_raw_fd())).join(name);
    Ok((path, Some(held)))
}
