# tinyasr

Copied from https://github.com/dkaraush/tinyasr at commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (2026-12-29), Apache-2.0 (`LICENSE`).

It is copied because the repository is 2 GB (it holds every model), too much for a Cargo git dependency. Only `src/`, `Cargo.toml` (without its `readme`) and `LICENSE` are here, and the sources are unchanged: work around problems in `crates/langsweet-asr`, not here.

To update, copy the same files from a newer commit, change the commit here and in `crates/langsweet-asr/src/models.rs` (with the sizes and hashes of the models), and try it with that crate's `listen` example.
