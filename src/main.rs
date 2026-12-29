//! The `pdd` command.

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use pdd::rule::Level;

const USAGE: &str = "\
Usage: pdd lint [--config <path>] [--level <level>] [--jsonl]

Commands:
  lint  Check a PDD tree's names and structure.

Options:
  --config <path>  Use this config file. By default, .pdd.pkl is searched for in
                   the current directory and its parents. If there is none, the
                   tree is ./pdd.
  --level <level>  Check the rules that are at least this severe: error, warn,
                   info or debug. The default is warn.
  --jsonl          Print each violation as a JSON object on its own line, and
                   nothing if there are none.

Exit status: 0 if no error rule is violated, 1 if one is, 2 if lint could not
check the tree.";

/// Exit status when the command could not do its job.
const EXIT_ERROR: u8 = 2;

#[derive(Default)]
struct LintOptions {
    config: Option<PathBuf>,
    level: Option<Level>,
    jsonl: bool,
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Some(options) = parse_args(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(EXIT_ERROR);
    };
    match lint(options) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("pdd lint: {error}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

/// Returns `None` if the arguments are not valid.
fn parse_args(args: &[OsString]) -> Option<LintOptions> {
    let (command, options) = args.split_first()?;
    if command != "lint" {
        return None;
    }
    let mut parsed = LintOptions::default();
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match option.to_str()? {
            "--config" if parsed.config.is_none() => {
                parsed.config = Some(PathBuf::from(options.next()?));
            }
            "--level" if parsed.level.is_none() => {
                parsed.level = Some(options.next()?.to_str()?.parse().ok()?);
            }
            "--jsonl" if !parsed.jsonl => parsed.jsonl = true,
            _ => return None,
        }
    }
    Some(parsed)
}

fn lint(options: LintOptions) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let project = pdd::config::find_project(&env::current_dir()?, options.config.as_deref())?;
    let threshold = options.level.unwrap_or(Level::Warn);
    let violations = pdd::lint::lint(&project.tree, &project.levels, threshold)?;
    if options.jsonl {
        for violation in &violations {
            println!("{}", violation.to_json());
        }
    } else if violations.is_empty() {
        println!("{}: no violations", project.tree.display());
    } else {
        for violation in &violations {
            println!("{violation}");
        }
        eprintln!("violations: {}", violations.len());
    }
    let failed = violations.iter().any(|v| v.level == Level::Error);
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
