# One entry point for every gate; CI calls these recipes, so local = CI (plan §12.5).
set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

# --- PR gate (blocking, plan §12.1) ---------------------------------------------------------

# Full PR gate, in the order CI runs it.
pr: fmt-check toml-check typos lint deny structure test coverage

fmt-check:
    cargo fmt --all --check

toml-check:
    taplo fmt --check

typos:
    typos

lint:
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --locked

deny:
    cargo deny --all-features check

# Dependency direction, lint-table sync and TODO hygiene.
structure:
    python3 tools/rust/check_deps.py
    python3 tools/rust/check_lints.py
    tools/rust/check_todos.sh

test:
    cargo nextest run --workspace --all-features --locked
    cargo test --workspace --all-features --doc --locked

# Floor from plan §12.1; per-crate floors are added as those crates gain code. Binaries are
# thin wiring covered by E2E tests, so they are left out of the line floor.
coverage:
    cargo llvm-cov nextest --workspace --all-features --locked --ignore-filename-regex '^.*/bins/' --fail-under-lines 80

# Regenerate golden fixtures from Python 2.1 without network (spike S13).
golden:
    tools/golden/run_sandboxed.sh
    git diff --exit-code --stat tests/golden crates/bw-decode/src/classify/tables.rs crates/bw-decode/src/fastpair/models.rs crates/bw-decode/src/lorawan/operators.rs crates/bw-decode/src/printable.rs crates/bw-decode/src/companies.rs

# Reproducible release build (spike S08); prints the sha256.
repro pkg="bluewatch" target="aarch64-unknown-linux-musl":
    tools/repro/build.sh {{pkg}} {{target}}

# Fuzz smoke from the PR gate: every target for `secs` seconds (nightly + cargo-fuzz).
fuzz-smoke secs="30":
    # Explicit host target: prebuilt cargo-fuzz binaries default to musl, where ASan cannot run.
    cd fuzz && host="$(rustc +nightly -vV | sed -n 's/^host: //p')" && for t in $(cargo +nightly fuzz list); do cargo +nightly fuzz run --target "$host" "$t" -- -max_total_time={{secs}}; done

# --- Developer helpers ---------------------------------------------------------------------

fmt:
    cargo fmt --all
    taplo fmt

# Tools the gate needs, at the versions CI uses.
tools:
    cargo binstall --no-confirm --locked cargo-nextest@0.9 cargo-deny@0.18 cargo-llvm-cov@0.6 taplo-cli@0.10 typos-cli@1
