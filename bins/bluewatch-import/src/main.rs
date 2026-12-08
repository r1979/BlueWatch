//! Importer from the Python 2.1 database to the v1 schema (removed in v3.3).
//!
//! Skeleton: prints its name and version. Functionality arrives in the phase that owns it
//! (`RUST_PORT_PLAN.md` §14).

use std::io::Write as _;

fn main() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "{} {}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    )
}
