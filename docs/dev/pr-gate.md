# PR gate status

The blocking PR gate from `RUST_PORT_PLAN.md` §12.1, and when each part becomes active.
Run it locally with `just pr` (install tools with `just tools`).

| Check | Recipe | Active from |
|---|---|---|
| rustfmt, taplo, typos | `fmt-check`, `toml-check`, `typos` | P0 (now) |
| clippy `-D warnings` with deny list, rustdoc `-D warnings` | `lint` | P0 (now) |
| cargo-deny | `deny` | P0 (now) |
| dependency direction, fuzz/Cargo.lock versions match Cargo.lock, core purity (no platform `cfg` in core crates; no I/O, runtime or OS clock in bw-model, bw-decode, bw-ui-core), bw-hci lint sync, TODO issue numbers; negative tests for each of these scripts (`tools/rust/test_checks.py`) | `structure` | P0 (now) |
| `cargo check` wasm32 (bw-model, bw-client, bw-ui-core, bw-ui) and every Linux target in `rust-toolchain.toml` | `targets` | P0 (now) |
| golden parity with Python 2.1 (`rpa.jsonl`, `advdecode.jsonl`; classifier shape-only until ported), honouring `tests/golden/exclusions.toml` | `test` | P1 (now) |
| nextest + doctests | `test` | P0 (now) |
| line coverage ≥ 80 % (binaries excluded), and per-crate floors from `tools/rust/coverage_floors.toml` (bw-model, bw-decode, bw-store, bw-ui-core, bw-anchor, bw-evidence, bw-core, bw-radio-ble at 80 %) | `coverage` | P0 (now); a crate's floor applies from its first measured line |
| fuzz smoke 30 s per target (all targets until per-touched selection is needed) | `fuzz-smoke` | P1 (now); targets `model_json`, `rpa_parse`, `adv_state`, `classify`, `fastpair`, `lorawan`, `mesh`; each decoder adds its own |
| every pure crate with code is used by at least one fuzz target (coarse; an explicit parser-to-target list is decided later) | `structure` (`check_purity.py`) | P1 (now) |
| migration tests | — | P2 |
| OpenAPI diff | — | P4, with the first route |
| `leptosfmt`, `wasm-bindgen-test`, Playwright smoke, per-route size budgets | — | U1–U3 |

Note: most workspace crates are still empty stubs, so the dependency-direction and purity
checks have so far only been exercised against planted violations (`tools/rust/test_checks.py`)
and the code in bw-model and bw-decode. Each crate that gains code adds real edges for them.
