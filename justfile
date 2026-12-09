# One entry point for every gate; CI calls these recipes, so local = CI (plan §12.5).
set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

# --- PR gate (blocking, plan §12.1) ---------------------------------------------------------

# Full PR gate, in the order CI runs it.
pr: fmt-check toml-check typos lint deny structure targets test coverage fuzz-smoke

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

# Dependency direction, core purity, fuzz lockfile sync, lint-table sync and TODO hygiene,
# then negative tests proving each of those checks fails on a planted violation.
structure:
    python3 tools/rust/check_deps.py
    python3 tools/rust/check_purity.py
    python3 tools/rust/check_fuzz_lock.py
    python3 tools/rust/check_lints.py
    tools/rust/check_todos.sh
    python3 tools/rust/test_checks.py

# Crates compiled for the browser; they may not use a runtime, threads, the filesystem or the
# OS clock (AGENTS.md B§3.9).
# Listed with `wasm = true` in tools/rust/crates.toml.
wasm_crates := `python3 -c 'import tomllib; c = tomllib.load(open("tools/rust/crates.toml", "rb"))["crates"]; print(" ".join("-p " + n for n, v in c.items() if v.get("wasm")))'`

# Every target in rust-toolchain.toml is built (AGENTS.md B§4.2): the wasm crates for
# wasm32, the whole workspace for each Linux target. `check` only, so no cross linker.
# Linux targets build bundled C (SQLCipher, OpenSSL) with the pinned Zig as cross compiler
# (`tools/cross/install-zig.sh`; `zig` must be on PATH).
targets:
    cargo check --locked --all-features --target wasm32-unknown-unknown {{wasm_crates}}
    for t in $(grep -o "\"[a-z0-9_-]*-linux-[a-z0-9_-]*\"" rust-toolchain.toml | tr -d "\""); do \
        case $t in \
            armv7-unknown-linux-gnueabihf) z=arm-linux-gnueabihf ;; \
            *) z=$(echo $t | sed 's/-unknown//') ;; \
        esac; \
        u=$(echo $t | tr - _); \
        env BW_ZIG_TARGET=$z "CC_$u={{justfile_directory()}}/tools/cross/zig-cc" \
            "AR_$u={{justfile_directory()}}/tools/cross/zig-ar" \
            cargo check --workspace --all-targets --all-features --locked --target $t || exit 1; \
    done

# Rewrite crates/<pure crate>/clippy.toml from clippy.toml + tools/rust/pure_clippy.toml.
sync-clippy:
    python3 tools/rust/check_purity.py --sync-clippy

test:
    cargo nextest run --workspace --all-features --locked
    cargo test --workspace --all-features --doc --locked

# Coverage floors from plan §12.1: the workspace as a whole, and per crate from
# tools/rust/coverage_floors.toml. Binaries are thin wiring covered by E2E tests, so they are
# left out. One instrumented test run feeds both reports.
coverage:
    cargo llvm-cov nextest --workspace --all-features --locked --no-report
    cargo llvm-cov report --ignore-filename-regex '^.*/bins/' --fail-under-lines 80
    cargo llvm-cov report --ignore-filename-regex '^.*/bins/' --json --summary-only --output-path target/llvm-cov-summary.json
    python3 tools/rust/check_coverage.py target/llvm-cov-summary.json

# Nightly compiler for cargo-fuzz only (ADR-025); the product builds on rust-toolchain.toml.
fuzz_toolchain := "nightly-2026-12-01"

# Fuzz smoke (plan §12.1): every target for `secs` seconds from its committed seeds.
# Runs all targets until per-touched-target selection is needed. A crash fails the gate
# and its reproducer is left in fuzz/artifacts/.
fuzz-smoke secs="30":
    cd fuzz && cargo +{{fuzz_toolchain}} fetch --locked
    # --target: prebuilt cargo-fuzz binaries default to their own (musl) triple, which
    # cannot link the sanitizer; build for the host instead.
    cd fuzz && host=$(rustc +{{fuzz_toolchain}} -vV | sed -n 's/^host: //p') && \
    for t in $(cargo +{{fuzz_toolchain}} fuzz list); do \
        mkdir -p corpus/$t && \
        cargo +{{fuzz_toolchain}} fuzz run --target "$host" $t corpus/$t seeds/$t -- -max_total_time={{secs}}; \
    done

# Regenerate golden fixtures from Python 2.1 without network (spike S13).
golden:
    tools/golden/run_sandboxed.sh
    git diff --exit-code --stat tests/golden crates/bw-decode/src/classify/tables.rs crates/bw-decode/src/fastpair/models.rs crates/bw-decode/src/lorawan/operators.rs crates/bw-decode/src/printable.rs crates/bw-decode/src/companies.rs

# Reproducible release build (spike S08); prints the sha256.
repro pkg="bluewatch" target="aarch64-unknown-linux-musl":
    tools/repro/build.sh {{pkg}} {{target}}

# --- Developer helpers ---------------------------------------------------------------------

fmt:
    cargo fmt --all
    taplo fmt

# Tools the gate needs, at the exact versions CI uses (keep in step with rust-pr.yml).
tools:
    cargo binstall --no-confirm --locked just@1.59.0 cargo-nextest@0.9.152 cargo-deny@0.19.4 cargo-llvm-cov@0.9.1 taplo-cli@0.10.0 typos-cli@1.53.0 cargo-fuzz@0.13.2
    rustup toolchain install {{fuzz_toolchain}} --profile minimal
