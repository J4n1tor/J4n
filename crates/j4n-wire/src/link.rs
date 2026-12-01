//! A small blocking client: connect to a socket, say hello, send lines, read lines.

use crate::{API, Client, Hello, Server};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A socket path is at most 108 bytes; a longer one is reached through its folder's descriptor.
const SHORT: usize = 100;

/// The variable J4n sets in the environment of a task's shell (its `.j4n`, as the kit's socket names it).
pub const IN_TASK: &str = "J4N_IN_TASK";

/// The longest line read from J4n: its lines are bounded by the topics' caps, far below this.
const MAX_READ: u64 = 64_000_000;

/// One `\n`-ended line of at most `cap` bytes, without its end; none at the end of the stream. A longer line is an
/// [`io::ErrorKind::InvalidData`] error.
pub fn line(read: &mut impl BufRead, cap: u64) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let n = read.take(cap + 1).read_until(b'\n', &mut bytes)?;
    if n == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    } else if n as u64 > cap {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("a line is longer than {cap} bytes")));
    }
    String::from_utf8(bytes).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// A connection to a running J4n.
pub struct Link {
    read: BufReader<UnixStream>,
    write: UnixStream,
}

impl Link {
    /// Connects, sends the hello with `key` and `client` (`name version`), and reads J4n's hello. An error line, a J4n that speaks a
    /// newer api, or a closed socket is an error whose text the operator can read. A program inside a task of a J4n (its environment
    /// names [`IN_TASK`]) does not connect: J4n refuses such a peer anyway, and a client that knows it says why first.
    pub fn connect(sock: &Path, key: &str, client: &str) -> io::Result<(Link, Hello)> {
        if std::env::var_os(IN_TASK).is_some() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "this program runs inside a task of J4n: J4n's questions are answered where J4n was started"));
        }
        let (path, _held) = reach(sock)?;
        let write = UnixStream::connect(&path)?;
        let mut link = Link { read: BufReader::new(write.try_clone()?), write };
        link.send(&Client::Hello { api: API, client: client.into(), key: key.into() })?;
        match link.take()? {
            Some(Server::Hello(hello)) if hello.api > API => {
                Err(io::Error::other(format!("J4n speaks api {}, this client {API}: update the app", hello.api)))
            }
            Some(Server::Hello(hello)) => Ok((link, hello)),
            Some(Server::Error { why, code, .. }) => Err(io::Error::other(format!("{code:?}: {why}"))),
            Some(other) => Err(io::Error::other(format!("J4n answered the hello with {other:?}"))),
            None => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "J4n closed the connection")),
        }
    }

    pub fn send(&mut self, msg: &Client) -> io::Result<()> {
        let mut text = serde_json::to_string(msg).map_err(io::Error::other)?;
        text.push('\n');
        self.write.write_all(text.as_bytes())
    }

    /// The next message; none when J4n closed the connection. A line that is no message is an error.
    pub fn take(&mut self) -> io::Result<Option<Server>> {
        match line(&mut self.read, MAX_READ)? {
            Some(text) => Server::read(&text).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            None => Ok(None),
        }
    }

    /// How long [`Link::take`] waits before it is a [`io::ErrorKind::WouldBlock`] or [`io::ErrorKind::TimedOut`] error; none
    /// waits for ever.
    pub fn wait(&self, limit: Option<Duration>) -> io::Result<()> {
        self.write.set_read_timeout(limit)
    }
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
