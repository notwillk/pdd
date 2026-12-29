//! The `pdd` command.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: pdd lint [--config <path>]

Commands:
  lint  Check a PDD tree's names and structure.

Options:
  --config <path>  Use this config file. By default, .pdd.pkl is searched for in
                   the current directory and its parents. If there is none, the
                   tree is ./pdd.

Exit status: 0 if the tree is valid, 1 if it has violations, 2 on any other error.";

/// Exit status when the command could not do its job.
const EXIT_ERROR: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let config = match args.as_slice() {
        [command] if command == "lint" => None,
        [command, option, path] if command == "lint" && option == "--config" => {
            Some(PathBuf::from(path))
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    match lint(config.as_deref()) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("pdd lint: {error}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn lint(config: Option<&Path>) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let root = pdd::config::find_tree(&env::current_dir()?, config)?;
    let violations = pdd::lint::lint(&root)?;
    if violations.is_empty() {
        println!("{}: no violations", root.display());
        return Ok(ExitCode::SUCCESS);
    }
    for violation in &violations {
        println!("{violation}");
    }
    eprintln!("violations: {}", violations.len());
    Ok(ExitCode::FAILURE)
}
