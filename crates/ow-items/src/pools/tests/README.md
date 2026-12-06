# Why this folder exists

BL2_MMO fork, AI-assisted (Claude Code).

`pools.rs` declares `#[path = "../../pools_gaps_tests.rs"] mod gaps_tests;` inside its inline `tests` module.
Rust resolves that path from this folder (`src/pools/tests/`). Linux only follows `..` through folders that exist,
so without this folder `cargo test` fails there with "couldn't read". Windows resolves the path lexically and
upstream builds fine.

The folder holds no Rust code.
