#!/usr/bin/env python3
"""Negative tests for the structure checks in tools/rust/: each must fail on a planted violation.

Every test copies the files the checks read into a temporary repository, plants one violation,
runs the check there and expects a non-zero exit and a specific message. A baseline test first
shows that every check passes on the unmodified copy, so a failure is caused by the violation.
Run by `just structure`; works from any directory. Needs `cargo` on PATH (check_deps.py runs
`cargo metadata`).
"""
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
# What the checks read; `target/` directories are left out.
COPY = [
    "Cargo.toml", "Cargo.lock", "clippy.toml", "crates", "bins", "tools/rust",
    "fuzz/Cargo.toml", "fuzz/Cargo.lock", "fuzz/fuzz_targets", "tests",
]
CHECKS = ["check_deps.py", "check_purity.py", "check_lints.py", "check_fuzz_lock.py"]


class Repo:
    """A throwaway copy of the repository files the checks read."""

    def __init__(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="bw-checks-")
        self.root = pathlib.Path(self._tmp.name)
        for rel in COPY:
            src, dst = REPO / rel, self.root / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            if src.is_dir():
                shutil.copytree(src, dst, ignore=shutil.ignore_patterns("target"))
            else:
                shutil.copy2(src, dst)

    def close(self) -> None:
        self._tmp.cleanup()

    def append(self, rel: str, text: str) -> None:
        with (self.root / rel).open("a") as f:
            f.write(text)

    def replace(self, rel: str, old: str, new: str) -> None:
        path = self.root / rel
        text = path.read_text()
        if text.count(old) != 1:
            raise AssertionError(f"{rel}: expected exactly one {old!r}")
        path.write_text(text.replace(old, new))

    def run(self, *args: str) -> subprocess.CompletedProcess[str]:
        cmd = [sys.executable, *args] if args[0].endswith(".py") else list(args)
        cmd = [str(self.root / "tools/rust" / a) if a.startswith("check_") else a for a in cmd]
        # Run from elsewhere: the checks must find the repo root from their own path.
        return subprocess.run(cmd, cwd=tempfile.gettempdir(), capture_output=True, text=True)


class StructureChecks(unittest.TestCase):
    def setUp(self) -> None:
        self.repo = Repo()

    def tearDown(self) -> None:
        self.repo.close()

    def assert_fails(self, check: str, message: str, *extra: str) -> None:
        result = self.repo.run(check, *extra)
        self.assertNotEqual(result.returncode, 0, f"{check} passed:\n{result.stdout}{result.stderr}")
        self.assertIn(message, result.stdout + result.stderr)

    def test_baseline_passes(self) -> None:
        for check in CHECKS:
            result = self.repo.run(check)
            self.assertEqual(result.returncode, 0, f"{check}:\n{result.stdout}{result.stderr}")
        result = self.repo.run("bash", str(self.repo.root / "tools/rust/check_todos.sh"))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    # check_deps.py

    def test_deps_rejects_forbidden_edge(self) -> None:
        self.repo.append("crates/bw-evidence/Cargo.toml", "\n[dependencies]\nbw-hci.workspace = true\n")
        # Record the edge in Cargo.lock by hand so `cargo metadata --locked` accepts it without
        # touching the registry (CI's static job has no registry cache).
        lock = self.repo.root / "Cargo.lock"
        text = lock.read_text()
        start = text.index('name = "bw-evidence"\nversion = "')
        end = text.index("\n", text.index("version", start)) + 1
        lock.write_text(text[:end] + 'dependencies = [\n "bw-hci",\n]\n' + text[end:])
        self.assert_fails("check_deps.py", "bw-evidence -> bw-hci: not an allowed direction")

    def test_deps_rejects_unknown_role(self) -> None:
        self.repo.replace("tools/rust/crates.toml", '[crates.bw-net]\nrole = "adapter"', '[crates.bw-net]\nrole = "core"')
        self.assert_fails("check_deps.py", "bw-net: role 'core' is not one of")

    def test_deps_rejects_member_missing_from_crates_toml(self) -> None:
        self.repo.replace("tools/rust/crates.toml", '[crates.bw-net]\nrole = "adapter"\ndeps = ["bw-model"]\n', "")
        self.assert_fails("check_deps.py", "bw-net: workspace member missing from crates.toml")

    # check_purity.py

    def test_purity_rejects_platform_cfg_in_platform_free_crate(self) -> None:
        self.repo.append("crates/bw-core/src/lib.rs", '\n#[cfg(target_os = "linux")]\nfn a() {}\n')
        self.assert_fails("check_purity.py", "bw-core/src/lib.rs:")

    def test_purity_rejects_io_in_pure_crate(self) -> None:
        self.repo.append("crates/bw-model/src/lib.rs", '\nfn b() { let _ = std::fs::read("x"); }\n')
        self.assert_fails("check_purity.py", "`std::fs` in a pure crate")

    def test_purity_ignores_comments(self) -> None:
        self.repo.append("crates/bw-model/src/lib.rs", "\n// std::net and #[cfg(unix)] in a comment\n")
        result = self.repo.run("check_purity.py")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_purity_rejects_io_dependency_in_pure_crate(self) -> None:
        self.repo.append("crates/bw-ui-core/Cargo.toml", '\n[dependencies.tokio]\nversion = "1"\n')
        self.assert_fails("check_purity.py", "I/O dependency `tokio` in a pure crate")

    def test_purity_requires_parser_lints(self) -> None:
        self.repo.replace(
            "crates/bw-model/src/lib.rs",
            "#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]\n", "",
        )
        self.assert_fails("check_purity.py", "pure crate must deny clippy::indexing_slicing")

    def test_purity_rejects_stale_clippy_toml(self) -> None:
        self.repo.append("tools/rust/pure_clippy.toml", "\n# changed\n")
        self.assert_fails("check_purity.py", "clippy.toml: missing or out of date")

    def test_purity_requires_fuzz_target_for_pure_crate_with_code(self) -> None:
        for target in (self.repo.root / "fuzz/fuzz_targets").glob("*.rs"):
            if "bw_decode::" in target.read_text():
                target.unlink()
        self.assert_fails("check_purity.py", "bw-decode: has code but no fuzz target")

    # check_lints.py

    def test_lints_rejects_bw_hci_drift(self) -> None:
        self.repo.replace("crates/bw-hci/Cargo.toml", 'panic = "deny"', 'panic = "warn"')
        self.assert_fails("check_lints.py", "drifted from [workspace.lints]")

    # check_fuzz_lock.py

    def test_fuzz_lock_rejects_version_drift(self) -> None:
        lock = self.repo.root / "fuzz/Cargo.lock"
        text = lock.read_text()
        marker = 'name = "serde_json"\nversion = "'
        start = text.index(marker) + len(marker)
        lock.write_text(text[:start] + "0.0.1" + text[text.index('"', start):])
        self.assert_fails("check_fuzz_lock.py", "serde_json: Cargo.lock has")

    # check_todos.sh

    def test_todos_rejects_todo_without_issue_in_fuzz_target(self) -> None:
        self.repo.append("fuzz/fuzz_targets/model_json.rs", "\n// TODO tidy\n")
        result = self.repo.run("bash", str(self.repo.root / "tools/rust/check_todos.sh"))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("without an issue number", result.stderr)

    # check_coverage.py

    def _coverage(self, covered: int, count: int) -> str:
        report = {"data": [{"files": [{
            "filename": str(self.repo.root / "crates/bw-model/src/time.rs"),
            "summary": {"lines": {"covered": covered, "count": count}},
        }]}]}
        path = self.repo.root / "cov.json"
        path.write_text(json.dumps(report))
        return str(path)

    def test_coverage_passes_at_floor(self) -> None:
        result = self.repo.run("check_coverage.py", self._coverage(80, 100))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_coverage_rejects_below_floor(self) -> None:
        self.assert_fails("check_coverage.py", "bw-model: 79.00% of 100 lines (floor 80%) BELOW FLOOR", self._coverage(79, 100))

    def test_coverage_rejects_unknown_crate(self) -> None:
        self.repo.append("tools/rust/coverage_floors.toml", "bw-nonexistent = 80\n")
        self.assert_fails("check_coverage.py", "bw-nonexistent: no such crate", self._coverage(100, 100))


if __name__ == "__main__":
    unittest.main(verbosity=1)
