//! The one place a network client is built (the charter's one-builder law): every call J4n makes by itself —
//! a model, a decider, a feed — goes out through [`Net`]. It does what `ureq` does not do on its own:
//!
//! - the proxy is the **account's** when the account has one (`Proxy::Url`), else the system's, read from
//!   `https_proxy` / `HTTPS_PROXY` (for `https://`), `http_proxy` / `HTTP_PROXY` (for `http://`) and `ALL_PROXY` / `all_proxy`;
//!   an account's proxy beats the system's, which is not tried then (a proxy behind a proxy is not a thing);
//! - loopback and every host named by `no_proxy` / `NO_PROXY` go direct, so a local mock or a local model never detours;
//! - connecting is bounded on its own, and a read that hears nothing for [`IDLE`] fails, so a dead endpoint is told soon and
//!   a long answer is not cut;
//! - a status of 400 or more is a [`Reply`] like any other, not an error: the caller decides what 429 means;
//! - a client made [`Net::kept`] keeps its connections for the next call, one pool per route (a proxy, or none), and a call that
//!   finds its kept connection closed under it is sent once more at once on a new one. Each [`Net`] that is not a clone has its own
//!   pools, so the clients of two connectors (two accounts) never share a connection.
//!
//! The environment is read through a function that can be replaced ([`Net::with_env`]), so tests need not touch the
//! process's own.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long connecting may take.
pub const CONNECT: Duration = Duration::from_secs(10);
/// How long a read may hear nothing before it fails.
pub const IDLE: Duration = Duration::from_secs(120);
/// The most of a body that is read as text.
pub const BODY_MAX: usize = 8 << 20;

/// How many idle connections a kept client keeps to one host: as many as the questions a line puts to a decider at once.
pub const KEPT_PER_HOST: usize = 4;
/// A kept route that carried a call this recently is not warmed again.
pub const WARM_FRESH: Duration = Duration::from_secs(10);

type Env = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

thread_local! {
    /// Whether the call on this thread opened a connection of its own: a name is looked up only for a new one.
    static DIALED: Cell<bool> = const { Cell::new(false) };
}

/// The lookup of a new connection's address, which marks the call on this thread as one that did not reuse a kept connection.
fn dial(netloc: &str) -> std::io::Result<Vec<SocketAddr>> {
    DIALED.with(|d| d.set(true));
    netloc.to_socket_addrs().map(Iterator::collect)
}

/// What one route's agent is built from: where the calls leave from, and the waits and redirects it holds them to.
#[derive(Clone, PartialEq, Eq, Hash)]
struct RouteKey {
    route: Option<String>,
    idle: Duration,
    redirects: u32,
}

struct Route {
    agent: ureq::Agent,
    /// When a call over it last got its reply's head.
    last: Option<Instant>,
    warming: bool,
    /// How many times the route's agent was put in place of an older one.
    renewed: u64,
}

/// The agents of a kept client, one per route.
#[derive(Default)]
struct Pool(Mutex<HashMap<RouteKey, Route>>);

impl Pool {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<RouteKey, Route>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Where a call leaves from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Proxy {
    /// The system's (`https_proxy` …); none if none is set.
    #[default]
    System,
    /// This one, an account's: `http://host:port`, `https://…`, `socks5://…` (`socks5h`, `socks4`).
    Url(String),
}

impl Proxy {
    /// `system`, or a proxy URL. Anything else is refused by name.
    pub fn parse(word: &str) -> Result<Proxy, String> {
        let word = word.trim();
        if word == "system" || word.is_empty() {
            return Ok(Proxy::System);
        }
        let (scheme, rest) = word.split_once("://").ok_or_else(|| format!("`{word}` is neither `system` nor a proxy URL like http://host:port"))?;
        if !["http", "https", "socks5", "socks5h", "socks4"].contains(&scheme) || rest.is_empty() {
            return Err(format!("`{word}` is not a proxy URL: http://host:port or socks5://host:port"));
        }
        Ok(Proxy::Url(word.into()))
    }

    /// Whether a proxy URL accepts a connection now, within `secs`: the host and port are what is tried, a password is never
    /// said. `Ok` for the system's proxy, which is nobody's to try here.
    pub fn answers(&self, secs: u64) -> Result<(), String> {
        use std::net::{TcpStream, ToSocketAddrs};
        let Proxy::Url(url) = self else { return Ok(()) };
        let rest = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
        let host = rest.rsplit('@').next().unwrap_or(rest).split('/').next().unwrap_or(rest);
        let host = if host.contains(':') { host.to_string() } else { format!("{host}:{}", if url.starts_with("socks") { 1080 } else { 80 }) };
        let addr = host.to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or_else(|| format!("the proxy ({host}) is not an address that can be found"))?;
        TcpStream::connect_timeout(&addr, Duration::from_secs(secs)).map(drop).map_err(|e| format!("the proxy ({host}) does not accept a connection: {e}"))
    }
}

/// A call that did not get an answer (the connection, a timeout, a body that broke). A status is not one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetError(pub String);

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NetError {}

/// What came back: the status, the headers (names in lower case) and the body, still to be read.
pub struct Reply {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    /// It came over a connection an earlier call had kept.
    pub reused: bool,
    /// The milliseconds from sending the call to having its reply's head (a call sent once more counts from the first send).
    pub first_byte_ms: u64,
    body: Box<dyn Read + Send + Sync>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The body as text, up to [`BODY_MAX`], a broken character made harmless.
    pub fn text(mut self) -> Result<String, NetError> {
        let mut raw = Vec::new();
        (&mut self.body).take(BODY_MAX as u64).read_to_end(&mut raw).map_err(|e| NetError(format!("the body broke off: {e}")))?;
        Ok(String::from_utf8_lossy(&raw).into_owned())
    }

    /// The body line by line, as it comes.
    pub fn lines(self) -> impl Iterator<Item = Result<String, NetError>> {
        BufReader::new(self.body).lines().map(|l| l.map_err(|e| NetError(format!("the stream broke off: {e}"))))
    }
}

/// The builder.
#[derive(Clone)]
pub struct Net {
    proxy: Proxy,
    env: Env,
    idle: Duration,
    /// How many redirects a call follows by itself; zero hands the 3xx to the caller.
    redirects: u32,
    /// The kept agents, shared by the clones; none: an agent per call, which keeps nothing.
    pool: Option<Arc<Pool>>,
}

impl Default for Net {
    fn default() -> Net {
        Net::new()
    }
}

impl Net {
    /// Behind the system's proxy, read from this process's environment.
    pub fn new() -> Net {
        Net { proxy: Proxy::System, env: Arc::new(|k| std::env::var(k).ok()), idle: IDLE, redirects: 5, pool: None }
    }

    /// Keep the connections for the next call ([`KEPT_PER_HOST`] to a host, per route). A kept call's whole round, the connect
    /// included, is bounded by the idle wait, because a kept connection waits for its reply's head with no bound of its own; so it
    /// is for calls whose answer is short (a decider), not for a stream.
    pub fn kept(mut self) -> Net {
        self.pool.get_or_insert_with(Arc::default);
        self
    }

    /// Behind this proxy (an account's) instead.
    pub fn proxied(mut self, proxy: Proxy) -> Net {
        self.proxy = proxy;
        self
    }

    /// A read that hears nothing for this long fails (a decider is quick; a model that thinks is given [`IDLE`]).
    pub fn idle(mut self, idle: Duration) -> Net {
        self.idle = idle;
        self
    }

    /// Follow no redirect: a 3xx comes back as the reply, for a caller that looks at where it leads.
    pub fn no_redirects(mut self) -> Net {
        self.redirects = 0;
        self
    }

    /// Read the environment through `env` instead of the process's.
    pub fn with_env(mut self, env: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Net {
        self.env = Arc::new(env);
        self
    }

    fn var(&self, names: &[&str]) -> Option<String> {
        names.iter().find_map(|n| (self.env)(n).filter(|v| !v.trim().is_empty()))
    }

    /// The proxy a call to `url` goes through, if any.
    pub fn route(&self, url: &str) -> Option<String> {
        if self.bypass(&host_of(url)) {
            return None;
        }
        match &self.proxy {
            Proxy::Url(u) => Some(u.clone()),
            Proxy::System if url.starts_with("https://") => self.var(&["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]),
            Proxy::System => self.var(&["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]),
        }
    }

    /// Loopback and the hosts of `no_proxy` (a suffix after a dot, `*`, or the host itself) are reached directly.
    fn bypass(&self, host: &str) -> bool {
        if matches!(host, "localhost" | "127.0.0.1" | "::1") {
            return true;
        }
        let Some(no) = self.var(&["NO_PROXY", "no_proxy"]) else { return false };
        no.split(',').map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase()).any(|e| e == "*" || (!e.is_empty() && (host == e || host.ends_with(&format!(".{e}")))))
    }

    fn build(&self, route: Option<&str>) -> Result<ureq::Agent, NetError> {
        let mut b = ureq::AgentBuilder::new().timeout_connect(CONNECT).timeout_read(self.idle).user_agent("j4n").redirects(self.redirects).resolver(dial);
        if self.pool.is_some() {
            b = b.max_idle_connections_per_host(KEPT_PER_HOST).timeout(self.idle);
        }
        if let Some(p) = route {
            b = b.proxy(ureq::Proxy::new(p).map_err(|e| NetError(format!("the proxy `{}` is not usable: {e}", redact(p))))?);
        }
        Ok(b.build())
    }

    /// The agent for `url`: a new one, or the kept one of its route (and the route's key, and which of its agents it is).
    fn agent(&self, url: &str) -> Result<(ureq::Agent, Option<(RouteKey, u64)>), NetError> {
        let route = self.route(url);
        let Some(pool) = &self.pool else { return Ok((self.build(route.as_deref())?, None)) };
        let key = RouteKey { route, idle: self.idle, redirects: self.redirects };
        let mut map = pool.lock();
        if let Some(r) = map.get(&key) {
            return Ok((r.agent.clone(), Some((key, r.renewed))));
        }
        let agent = self.build(key.route.as_deref())?;
        map.insert(key.clone(), Route { agent: agent.clone(), last: None, warming: false, renewed: 0 });
        Ok((agent, Some((key, 0))))
    }

    /// A new agent in place of the route's `renewed`th, whose connections are not trusted any more; or the one another call put in place
    /// since, so that the asks that find their kept connections closed at once share one new agent, which keeps all they open.
    fn renew(&self, key: &RouteKey, renewed: u64) -> Result<ureq::Agent, NetError> {
        let Some(pool) = &self.pool else { return self.build(key.route.as_deref()) };
        let mut map = pool.lock();
        if let Some(r) = map.get(key).filter(|r| r.renewed != renewed) {
            return Ok(r.agent.clone());
        }
        let agent = self.build(key.route.as_deref())?;
        map.insert(key.clone(), Route { agent: agent.clone(), last: None, warming: false, renewed: renewed + 1 });
        Ok(agent)
    }

    fn call(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> Result<Reply, NetError> {
        let (agent, key) = self.agent(url)?;
        let t = Instant::now();
        let once = |agent: &ureq::Agent| {
            DIALED.with(|d| d.set(false));
            let req = headers.iter().fold(agent.request(method, url), |req, (k, v)| req.set(k, v));
            let got = match body.as_deref() {
                Some(b) => req.set("Content-Type", "application/json").send_bytes(b),
                None => req.call(),
            };
            (got, !DIALED.with(Cell::get))
        };
        let (mut got, mut reused) = once(&agent);
        // a kept connection the server closed as the call went out: once more at once, on a new one (a pause would cost a second)
        if let (Some((key, renewed)), true, Err(ureq::Error::Transport(e))) = (&key, reused, &got)
            && closed_early(e)
        {
            (got, reused) = once(&self.renew(key, *renewed)?);
        }
        let resp = match got {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(t)) => return Err(NetError(redact(&t.to_string()))),
        };
        let first_byte_ms = t.elapsed().as_millis() as u64;
        if let (Some(pool), Some((key, _))) = (&self.pool, &key)
            && let Some(r) = pool.lock().get_mut(key)
        {
            r.last = Some(Instant::now());
        }
        let headers = resp.headers_names().into_iter().filter_map(|n| resp.header(&n).map(|v| (n.to_ascii_lowercase(), v.to_string()))).collect();
        Ok(Reply { status: resp.status(), headers, reused, first_byte_ms, body: resp.into_reader() })
    }

    /// Open up to `n` connections to the host of `url` before the calls that will want them, each by a `HEAD` with no key and no body,
    /// on threads of their own. Only a kept client warms, and not a route that carried a call within [`WARM_FRESH`] or is warming now.
    pub fn warm(&self, url: &str, n: usize) {
        let Some(pool) = self.pool.clone() else { return };
        let Ok((agent, Some((key, _)))) = self.agent(url) else { return };
        {
            let mut map = pool.lock();
            let Some(r) = map.get_mut(&key) else { return };
            if r.warming || r.last.is_some_and(|l| l.elapsed() < WARM_FRESH) {
                return;
            }
            r.warming = true;
        }
        let url = url.to_string();
        std::thread::spawn(move || {
            let each: Vec<_> = (0..n.max(1))
                .map(|_| {
                    let (agent, url) = (agent.clone(), url.clone());
                    std::thread::spawn(move || {
                        // the head of any status leaves the connection kept; the body of a HEAD is empty
                        if let Ok(r) | Err(ureq::Error::Status(_, r)) = agent.head(&url).call() {
                            let _ = r.into_string();
                        }
                    })
                })
                .collect();
            for h in each {
                let _ = h.join();
            }
            if let Some(r) = pool.lock().get_mut(&key) {
                (r.warming, r.last) = (false, Some(Instant::now()));
            }
        });
    }

    /// `GET url` with these headers.
    pub fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Reply, NetError> {
        self.call("GET", url, headers, None)
    }

    /// Any method, with a body when there is one (`content_type` says what it is; JSON when left out).
    pub fn request(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> Result<Reply, NetError> {
        self.call(method, url, headers, body)
    }

    /// `POST url` with a JSON body and these headers.
    pub fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &serde_json::Value) -> Result<Reply, NetError> {
        let bytes = serde_json::to_vec(body).map_err(|e| NetError(format!("the request is not JSON: {e}")))?;
        self.call("POST", url, headers, Some(bytes))
    }
}

/// Whether a call failed because its connection was closed before any reply came: reset, aborted, a broken pipe or an early end. A
/// call that timed out is not one: the server may be working on it.
fn closed_early(e: &ureq::Transport) -> bool {
    use std::io::ErrorKind as K;
    if e.kind() != ureq::ErrorKind::Io {
        return false;
    }
    let mut at = std::error::Error::source(e);
    while let Some(err) = at {
        if err.downcast_ref::<std::io::Error>().is_some_and(|io| matches!(io.kind(), K::ConnectionAborted | K::ConnectionReset | K::BrokenPipe | K::UnexpectedEof)) {
            return true;
        }
        at = err.source();
    }
    false
}

/// A proxy URL without the password a user might have put in it.
fn redact(s: &str) -> String {
    match (s.find("://"), s.find('@')) {
        (Some(a), Some(b)) if b > a => format!("{}***@{}", &s[..a + 3], &s[b + 1..]),
        _ => s.to_string(),
    }
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or("", |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match hostport.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or_default(),
        None => hostport.rsplit_once(':').map_or(hostport, |(h, _)| h),
    };
    host.to_ascii_lowercase()
}
