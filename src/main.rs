//! The `pdd` command.

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use pdd::rule::Level;

const USAGE: &str = "\
Usage: pdd lint [--config <path>] [--level <level>] [--jsonl]
       pdd entity [--config <path>] <id>

Commands:
  lint    Check a PDD tree's names, structure and entities.
  entity  Print an entity as JSON, with its current hash. Put its ID in quotes, such as
          'pdd:term:payments/<ulid>-refunds.mdx#refund'.

Options:
  --config <path>  Use this config file. By default, .pdd.pkl is searched for in
                   the current directory and its parents. If there is none, the
                   tree is ./pdd.
  --level <level>  Check the rules that are at least this severe: error, warn,
                   info or debug. The default is warn.
  --jsonl          Print each violation as a JSON object on its own line, and
                   nothing if there are none.

Exit status of lint: 0 if no error rule is violated, 1 if one is, 2 if lint could
not check the tree.

Exit status of entity: 0 if the entity was found, 1 if it was found but its hash is
not the one in the ID, 2 if there is nothing to print.";

/// Exit status when the command could not do its job.
const EXIT_ERROR: u8 = 2;

enum Command {
    Lint(LintOptions),
    Entity(EntityOptions),
}

#[derive(Default)]
struct LintOptions {
    config: Option<PathBuf>,
    level: Option<Level>,
    jsonl: bool,
}

struct EntityOptions {
    config: Option<PathBuf>,
    id: String,
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Some(command) = parse_args(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(EXIT_ERROR);
    };
    let (name, result) = match command {
        Command::Lint(options) => ("lint", lint(options)),
        Command::Entity(options) => ("entity", entity(options)),
    };
    result.unwrap_or_else(|error| {
        eprintln!("pdd {name}: {error}");
        ExitCode::from(EXIT_ERROR)
    })
}

/// Returns `None` if the arguments are not valid.
fn parse_args(args: &[OsString]) -> Option<Command> {
    let (command, args) = args.split_first()?;
    match command.to_str()? {
        "lint" => parse_lint_args(args).map(Command::Lint),
        "entity" => parse_entity_args(args).map(Command::Entity),
        _ => None,
    }
}

fn parse_lint_args(args: &[OsString]) -> Option<LintOptions> {
    let mut parsed = LintOptions::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--config" if parsed.config.is_none() => {
                parsed.config = Some(PathBuf::from(args.next()?));
            }
            "--level" if parsed.level.is_none() => {
                parsed.level = Some(args.next()?.to_str()?.parse().ok()?);
            }
            "--jsonl" if !parsed.jsonl => parsed.jsonl = true,
            _ => return None,
        }
    }
    Some(parsed)
}

fn parse_entity_args(args: &[OsString]) -> Option<EntityOptions> {
    let mut config = None;
    let mut id = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--config" if config.is_none() => config = Some(PathBuf::from(args.next()?)),
            option if option.starts_with('-') => return None,
            text if id.is_none() => id = Some(text.to_string()),
            _ => return None,
        }
    }
    Some(EntityOptions { config, id: id? })
}

fn lint(options: LintOptions) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let project = pdd::config::find_project(&env::current_dir()?, options.config.as_deref())?;
    let threshold = options.level.unwrap_or(Level::Warn);
    let violations = pdd::lint::lint(&project, threshold)?;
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
fn entity(options: EntityOptions) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let project = pdd::config::find_project(&env::current_dir()?, options.config.as_deref())?;
    let entity = pdd::entity::find(&project, &options.id)?;
    writeln!(io::stdout(), "{}", entity.to_json())?;
    Ok(if entity.changed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
