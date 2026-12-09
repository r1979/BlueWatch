#!/usr/bin/env python3
"""Keep platform code and I/O out of the pure-core crates (AGENTS.md B§3.3, B§3.4, B§3.9).

Roles come from tools/rust/crates.toml.

- PURE crates are sans-IO and portable to wasm: no filesystem, network, process, thread,
  environment or OS-clock access, no async runtime or I/O dependency, no platform `cfg`.
- PLATFORM_FREE crates may do I/O through injected traits but contain no platform `cfg`.
- Platform `cfg` keys: target_os, target_family, target_arch, target_vendor, target_env,
  unix, windows.
- Every other crate is an adapter (or a binary) and may use both.

A text scan, not a type check: it reads every `.rs` file under the crate's `src/` (comments
stripped) and the crate's `[dependencies]`. It cannot see through macros or re-exports; the
dependency direction check (check_deps.py) covers internal crates. Run from the repo root.
"""
import pathlib
import re
import sys
import tomllib

CRATES = tomllib.loads(pathlib.Path("tools/rust/crates.toml").read_text())["crates"]
PURE = {n for n, c in CRATES.items() if c["role"] == "pure"}
PLATFORM_FREE = PURE | {n for n, c in CRATES.items() if c["role"] == "platform-free"}

# `#[cfg(...)]`, `#[cfg_attr(...)]` and `cfg!(...)`, without crossing the attribute's `]` or `;`.
PLATFORM_CFG = re.compile(r"\b(?:cfg_attr|cfg!?)\s*\([^\];]*?\b(?:target_os|target_family|target_arch|target_vendor|target_env|unix|windows)\b")
IO_USE = re.compile(
    r"\bstd::(?:fs|net|process|thread|env)\b"
    r"|\bstd::time::(?:SystemTime|Instant)\b"
    r"|\b(?:SystemTime|Instant)::now\b"
    r"|\b(?:tokio|async_std|smol|mio|reqwest|rusqlite)::"
)
IO_DEPS = {"tokio", "async-std", "smol", "mio", "reqwest", "rusqlite", "hyper", "axum"}

COMMENT = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)


def line_of(text: str, pos: int) -> int:
    return text.count("\n", 0, pos) + 1


def main() -> int:
    root = pathlib.Path("crates")
    errors: list[str] = []
    for crate in sorted(PLATFORM_FREE):
        manifest = root / crate / "Cargo.toml"
        if not manifest.is_file():
            errors.append(f"{crate}: in crates.toml but crates/{crate} does not exist")
            continue
        if crate in PURE:
            deps = tomllib.loads(manifest.read_text()).get("dependencies", {})
            errors += [f"{manifest}: I/O dependency `{d}` in a pure crate" for d in sorted(IO_DEPS & deps.keys())]
        for src in sorted((root / crate / "src").rglob("*.rs")):
            # Blank out comments but keep newlines so reported line numbers stay right.
            text = COMMENT.sub(lambda m: re.sub(r"[^\n]", " ", m.group()), src.read_text())
            for m in PLATFORM_CFG.finditer(text):
                errors.append(f"{src}:{line_of(text, m.start())}: platform cfg in a platform-free crate")
            if crate in PURE:
                for m in IO_USE.finditer(text):
                    errors.append(f"{src}:{line_of(text, m.start())}: `{m.group()}` in a pure crate")
    for e in errors:
        print(f"check_purity: {e}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
