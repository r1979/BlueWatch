# Deferred follow-ups

Findings from the PR #6 code quality assessments that were deliberately left for later. Pick
items from here when their trigger arrives; remove an item in the same commit that does it.

## Small fixes, ready any time

- **Golden test hex helper:** `crates/bw-decode/tests/golden_fixtures.rs` decodes hex itself;
  reuse `bw_model::hex_byte`, keeping the `file:line` context in panic messages.
- **`Irk::from_bytes` wipe claim:** `Self(*bytes)` copies the key onto the stack first, so the
  doc's "no plain copy is left behind" overstates it. Fill `Irk([0; 16])` in place from
  `&*bytes` (as `parse_hex` does) and correct the comment.
- **`hex_byte` comment:** say why it goes through `from_str_radix` (no arithmetic, which the
  pure-crate lints deny) and that its `.ok()?` steps cannot fail after the hex-digit check.
- **Docker workflow trigger:** `.github/workflows/docker.yml` builds on pushes to `master` and
  tags `latest` only for `refs/heads/master`; the repo's branch is `main`, so neither happens.
  Change to `main` (this changes what gets published).

## When the trigger arrives

| Item | Trigger |
| ---- | ------- |
| 2.1 defect to list in plan §11: `sigtypes._short` raises `ValueError` (uncaught) for a SIG-base service key with a non-hex short part (`0000zzzz-0000-1000-8000-00805f9b34fb`), crashing `classify_device_detail`; the port gives the key no short form | next plan revision |
| Pin the exporter's Python: `mesh.jsonl` depends on the interpreter's Unicode version (`str.isprintable`); regenerating with Python 3.12 (Unicode 15.0) changes cases the committed file was made with a newer Python | next fixture regeneration |
| Port `classifier`, moving it into `PORTED` in the golden test (extend its corpus first, as for advdecode) | next decoder work (largest parity risk) |
| One end-to-end slice (adapter trait + fake → bw-decode → bw-store) to exercise dependency, purity and async rules on real code | first adapter/store work |
| Redacted form for `BdAddr` in logs (e.g. `addr.redacted()`); `Debug` stays full by decision | before `tracing` lands |
| Per-IRK cached AES key schedule in a resolver, with a benchmark against 2.1 | scan/resolve loop port |
| Non-allocating `Serialize` for `BdAddr` | a high-rate serialization path |
| Strict `BdAddr` parser for API/config input (lenient one stays for 2.1 parity) | first API/config input of addresses |
| `UtcMs::checked_sub(DurationMs)` | first caller |
| Richer `BdAddrParseError` / `IrkParseError` (position, reason) | a UI or API that shows them |
| `wasm = true` for bw-decode in `tools/rust/crates.toml` | the ADR that lets the UI use decoders |
| LE address type (public vs random) instead of top-bit `is_rpa` alone | HCI decoding |
| Move `hex_byte` to its own crate/module | when more text helpers appear |
