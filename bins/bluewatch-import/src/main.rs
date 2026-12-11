//! `bluewatch-import`: one-time import of a Python 2.1 database (removed in v3.3).

use std::io::Write as _;
use std::process::ExitCode;

use bluewatch_import::{Args, ZoneClock, print_report, run};
use clap::Parser as _;
// The library's dependencies, which this binary reaches only through it.
use {bw_model as _, bw_store as _, jiff as _, thiserror as _};
#[cfg(test)]
use {rusqlite as _, serde_json as _, tempfile as _};

fn main() -> ExitCode {
    let args = Args::parse();
    let mut err = std::io::stderr().lock();
    let result = ZoneClock::new(args.tz.as_deref()).and_then(|clock| {
        let report = run(&args.source, &args.target, &args.key_file, &clock, &mut err)?;
        print_report(&report, &mut std::io::stdout().lock())
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // Nothing more can be done if stderr is gone too.
            if writeln!(err, "bluewatch-import: {e}").is_err() {
                return ExitCode::from(2);
            }
            ExitCode::FAILURE
        }
    }
}
