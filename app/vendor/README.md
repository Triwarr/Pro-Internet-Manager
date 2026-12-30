`librqbit-tracker-comms` 9.1.0 (Apache-2.0, https://github.com/ikatson/rqbit) with two changes:

- `src/tracker_comms_udp.rs` falls back to IPv4 when the computer has no IPv6. Without it the torrent
  engine does not start there.
- `NO_UDP` (`src/lib.rs`, `src/tracker_comms.rs`) skips the trackers that need UDP. The app sets it when
  a proxy is used, because UDP does not go through the proxy; nothing is sent while it is set.

Remove this folder and `[patch.crates-io]` in `Cargo.toml` when a newer version of the crate can do this.

`librqbit` 9.1.0 (Apache-2.0, same source) with one change: `src/stream_connect.rs` decodes the login
of a SOCKS5 proxy address, so a password with `@` or a space reaches the proxy as typed. The examples
and the web interface are left out. Remove it in the same way when upstream does this.
