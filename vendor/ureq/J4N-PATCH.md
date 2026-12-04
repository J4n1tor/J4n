# ureq 2.12.1, patched for J4n

This is ureq 2.12.1 from crates.io (MIT OR Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`; upstream
https://github.com/algesten/ureq), taken in through `[patch.crates-io]` in the workspace's `Cargo.toml`. Only `src/`,
the licences and a trimmed `Cargo.toml` (no examples, tests or dev-dependencies) are kept.

The one change: `connect_http` and `connect_https` (`src/stream.rs`) give a stream back to the agent's pool under a key
that carries the agent's proxy (`PoolKey::from_parts_via`, `src/pool.rs`). Upstream builds that key with `proxy: None`,
while `connect_socket` (`src/unit.rs`) looks a stream up under the agent's proxy, so behind a proxy no connection was ever
reused and every call paid a new TLS handshake through the proxy.

Upstream: no issue for this was found (searched 2026-12-03); ureq 3 rebuilt its pool, and 2.x takes fixes rarely. Drop
this folder and the patch line when J4n moves to a ureq whose returned key carries the proxy.
