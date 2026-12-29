//! The `pdd` command.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: pdd lint [path]

Commands:
  lint  Check a PDD tree's names and structure. The path defaults to ./pdd.

Exit status: 0 if the tree is valid, 1 if it has violations, 2 on any other error.";

/// Exit status when the command could not do its job.
const EXIT_ERROR: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match args.split_first() {
        Some((command, rest)) if command == "lint" => match rest {
            [] => lint(Path::new("pdd")),
            [path] if !path.to_string_lossy().starts_with('-') => lint(&PathBuf::from(path)),
            _ => usage_error(),
        },
        _ => usage_error(),
    }
}

fn lint(root: &Path) -> ExitCode {
    let violations = match pdd::lint::lint(root) {
        Ok(violations) => violations,
        Err(error) => {
            eprintln!("pdd lint: {error}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    if violations.is_empty() {
        println!("{}: no violations", root.display());
        return ExitCode::SUCCESS;
    }
    for violation in &violations {
        println!("{violation}");
    }
    eprintln!("violations: {}", violations.len());
    ExitCode::FAILURE
}

fn usage_error() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(EXIT_ERROR)
}
