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
dependency direction check (check_deps.py) covers internal crates.

Two compiler-checked backstops are also required of every pure crate, and checked here:
- `#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]` in `src/lib.rs`;
- `clippy.toml` equal to the root clippy.toml followed by tools/rust/pure_clippy.toml
  (disallowed I/O, thread and clock APIs). `just sync-clippy` rewrites it.

And every pure crate with code (any `fn` in `src/`) is used by at least one cargo-fuzz target in
fuzz/fuzz_targets/ (AGENTS.md B§6.3). This is the coarse form; which parser each target covers
is left to review.
"""
import os
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
os.chdir(ROOT)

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

PARSER_LINTS = re.compile(
    r"#!\[deny\((?=[^\]]*\bclippy::indexing_slicing\b)(?=[^\]]*\bclippy::arithmetic_side_effects\b)[^\]]*\)\]"
)


def pure_clippy_toml() -> str:
    """The clippy.toml every pure crate must carry."""
    root = pathlib.Path("clippy.toml").read_text()
    return root.rstrip("\n") + "\n\n" + pathlib.Path("tools/rust/pure_clippy.toml").read_text()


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
            lib = root / crate / "src" / "lib.rs"
            if not PARSER_LINTS.search(lib.read_text()):
                errors.append(f"{lib}: pure crate must deny clippy::indexing_slicing and clippy::arithmetic_side_effects")
            clippy = root / crate / "clippy.toml"
            if not clippy.is_file() or clippy.read_text() != pure_clippy_toml():
                errors.append(f"{clippy}: missing or out of date; run `just sync-clippy`")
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
    fuzz_sources = "\n".join(
        COMMENT.sub("", p.read_text()) for p in sorted(pathlib.Path("fuzz/fuzz_targets").glob("*.rs"))
    )
    for crate in sorted(PURE):
        code = "\n".join(COMMENT.sub("", p.read_text()) for p in (root / crate / "src").rglob("*.rs"))
        ident = crate.replace("-", "_")
        if re.search(r"\bfn\b", code) and not re.search(rf"\b{ident}::", fuzz_sources):
            errors.append(f"{crate}: has code but no fuzz target in fuzz/fuzz_targets/ uses `{ident}::`")
    for e in errors:
        print(f"check_purity: {e}", file=sys.stderr)
    return 1 if errors else 0


def sync_clippy() -> int:
    """Write the clippy.toml of every pure crate."""
    for crate in sorted(PURE):
        (pathlib.Path("crates") / crate / "clippy.toml").write_text(pure_clippy_toml())
    return 0


if __name__ == "__main__":
    sys.exit(sync_clippy() if sys.argv[1:] == ["--sync-clippy"] else main())
