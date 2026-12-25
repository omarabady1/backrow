# BackRow's copy of librqbit

This is [librqbit](https://github.com/ikatson/rqbit) 9.1.0 by Igor Katson, under the Apache License
2.0, without its examples and web page. BackRow changed one thing, marked with "BackRow" in
`src/piece_tracker.rs`, `src/chunk_tracker.rs` and `src/torrent_state/live/mod.rs`:

A movie can only play once the piece it's at is whole, and one person sends all of a piece. When that
person was slow, the movie waited, however much else arrived. Now someone who'd be at least twice as
quick takes that piece over, and carries on from what's here of it.

`[patch.crates-io]` in `rust/Cargo.toml` puts it in place of the released one. For a newer librqbit,
make the same change there, or drop this folder and that entry if it has something like it by then.
To run its own tests: `cargo test` in this folder.

---

# librqbit

A fully featured, easy to use torrent downloading library used as a backbone of [rqbit](https://github.com/ikatson/rqbit).

## Basic example
See [examples on GitHub](https://github.com/ikatson/rqbit/tree/main/crates/librqbit/examples).

## Documentation
[librqbit at docs.rs](https://docs.rs/librqbit/latest/librqbit/)