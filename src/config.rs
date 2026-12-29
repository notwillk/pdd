//! Finds and evaluates `.pdd.pkl`, and locates the tree it configures.
//!
//! A config file is a program that may come from an untrusted repository, so it is
//! evaluated in a [`Sandbox`].

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use pklr::{EvalCapabilities, GlobAccess, NativeGlobAccess};
use serde_json::Value;

use crate::rule::{Level, RuleLevels};

pub const CONFIG_FILENAME: &str = ".pdd.pkl";
const DEFAULT_BASE_DIRECTORY: &str = "pdd";
const BASE_DIRECTORY: &str = "baseDirectory";
const RULES: &str = "rules";

/// Far longer than a real config needs. Stops one that never finishes.
const TIME_LIMIT: Duration = Duration::from_secs(2);

/// As much as a main thread usually has, for deeply nested config files.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// What the config file, or its absence, says about a repository.
#[derive(Debug)]
pub struct Project {
    /// The directory containing the config file, or the current directory. Relative
    /// to the current directory if it is inside it.
    pub directory: PathBuf,
    /// The root node of the tree, relative to the current directory if the tree is
    /// inside it.
    pub tree: PathBuf,
    /// The path from `directory` to `tree`, with symlinks resolved.
    pub tree_in_directory: PathBuf,
    pub levels: RuleLevels,
}

/// The config file's options.
struct Options {
    base_directory: String,
    levels: RuleLevels,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            base_directory: DEFAULT_BASE_DIRECTORY.to_string(),
            levels: RuleLevels::default(),
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    /// A path could not be read.
    Read { path: PathBuf, source: io::Error },
    /// The config file does not evaluate, or its options are wrong.
    Invalid { path: PathBuf, message: String },
    /// The tree is not inside the directory it is relative to.
    Outside { tree: PathBuf, directory: PathBuf },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Read { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
            ConfigError::Invalid { path, message } => {
                write!(f, "invalid config file {}: {message}", path.display())
            }
            ConfigError::Outside { tree, directory } => write!(
                f,
                "the base directory {} is outside {}",
                tree.display(),
                directory.display()
            ),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Read { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Finds the project to work on. `config` is a specific config file; without one,
/// the config file is searched for from `current_dir` up.
pub fn find_project(current_dir: &Path, config: Option<&Path>) -> Result<Project, ConfigError> {
    let config = match config {
        Some(path) => Some(current_dir.join(path)),
        None => search(current_dir)?,
    };
    let (directory, options) = match &config {
        Some(path) => (parent(path), read_options(path)?),
        None => (current_dir, Options::default()),
    };

    let tree = directory.join(options.base_directory);
    // A config file or a symlink from an untrusted repository must not point the
    // tool at the rest of the disk.
    let real_tree = canonicalize(&tree)?;
    let Ok(tree_in_directory) = real_tree.strip_prefix(canonicalize(directory)?) else {
        return Err(ConfigError::Outside {
            tree,
            directory: directory.to_path_buf(),
        });
    };
    let tree = match tree.strip_prefix(current_dir) {
        Ok(relative) if relative.as_os_str().is_empty() => PathBuf::from("."),
        Ok(relative) => relative.to_path_buf(),
        Err(_) => tree,
    };
    let directory = directory.strip_prefix(current_dir).unwrap_or(directory);
    Ok(Project {
        directory: directory.to_path_buf(),
        tree,
        tree_in_directory: tree_in_directory.to_path_buf(),
        levels: options.levels,
    })
}

/// Finds the config file in `start` or its nearest parent that has one.
fn search(start: &Path) -> Result<Option<PathBuf>, ConfigError> {
    for directory in start.ancestors() {
        let path = directory.join(CONFIG_FILENAME);
        // Not following symlinks means a broken one is reported, not skipped.
        match fs::symlink_metadata(&path) {
            Ok(_) => return Ok(Some(path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(ConfigError::Read { path, source }),
        }
    }
    Ok(None)
}

/// Evaluates the config file at `path` and checks its options.
fn read_options(path: &Path) -> Result<Options, ConfigError> {
    // Checked first because the evaluator's own message is less clear.
    canonicalize(path)?;
    let invalid = |message: String| ConfigError::Invalid {
        path: path.to_path_buf(),
        message,
    };

    let sandbox = Sandbox {
        directory: canonicalize(parent(path))?,
    };
    evaluate(path, sandbox)
        .and_then(|value| parse_options(&value))
        .map_err(invalid)
}

fn parse_options(value: &Value) -> Result<Options, String> {
    let mut options = Options::default();
    for (name, value) in value.as_object().ok_or("it must be a set of options")? {
        match name.as_str() {
            BASE_DIRECTORY => {
                options.base_directory = value
                    .as_str()
                    .ok_or_else(|| format!("`{BASE_DIRECTORY}` must be a string"))?
                    .to_string();
            }
            RULES => options.levels = parse_rules(value)?,
            _ => return Err(format!("unknown option `{name}`")),
        }
    }
    Ok(options)
}

/// Applies each entry in order, so the last one that matches a rule wins.
fn parse_rules(value: &Value) -> Result<RuleLevels, String> {
    let rules = value
        .as_object()
        .ok_or_else(|| format!("`{RULES}` must map rule ids to levels"))?;
    let mut levels = RuleLevels::default();
    for (pattern, level) in rules {
        let level = match level.as_str() {
            Some("off") => None,
            Some(name) => Some(name.parse::<Level>().map_err(|()| unknown_level(pattern))?),
            None => return Err(unknown_level(pattern)),
        };
        if !levels.set(pattern, level) {
            return Err(format!("`{pattern}` in `{RULES}` matches no rule"));
        }
    }
    Ok(levels)
}

fn unknown_level(pattern: &str) -> String {
    format!("the level of `{pattern}` in `{RULES}` must be error, warn, info, debug or off")
}

/// Evaluates the file at `path` to JSON, giving up after `TIME_LIMIT`.
fn evaluate(path: &Path, sandbox: Sandbox) -> Result<Value, String> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::channel();
    let worker = {
        let path = path.to_path_buf();
        let cancelled = Arc::clone(&cancelled);
        move || {
            let mut evaluator = pklr::Evaluator::with_capabilities(sandbox);
            evaluator.set_cancel_flag(cancelled);
            let result = evaluator.eval_file(&path);
            // Fails only if the caller has already given up.
            let _ = sender.send(
                result
                    .map(|value| value.to_json())
                    .map_err(|error| error.to_string()),
            );
        }
    };
    thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(worker)
        .map_err(|error| format!("cannot start evaluating it: {error}"))?;

    receiver.recv_timeout(TIME_LIMIT).unwrap_or_else(|error| {
        // The evaluator can take seconds to notice, so it is not waited for.
        cancelled.store(true, Ordering::Relaxed);
        Err(match error {
            mpsc::RecvTimeoutError::Timeout => {
                format!("it took longer than {} seconds", TIME_LIMIT.as_secs())
            }
            mpsc::RecvTimeoutError::Disconnected => "the evaluator crashed".to_string(),
        })
    })
}

fn parent(file: &Path) -> &Path {
    file.parent().unwrap_or(file)
}

fn canonicalize(path: &Path) -> Result<PathBuf, ConfigError> {
    fs::canonicalize(path).map_err(|source| ConfigError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Everything a config file can do outside the evaluator: read files in one
/// directory and below. Methods that write have defaults that use the real file
/// system, so each is overridden here.
struct Sandbox {
    /// Canonical, so symlinks cannot lead outside it.
    directory: PathBuf,
}

impl Sandbox {
    fn resolve(&self, path: &Path) -> pklr::Result<PathBuf> {
        let resolved = fs::canonicalize(path).map_err(|error| io_error(path, error))?;
        if resolved.starts_with(&self.directory) {
            Ok(resolved)
        } else {
            denied(&format!(
                "read {}, which is outside its directory",
                path.display()
            ))
        }
    }

    /// Like `resolve`, but `None` if there is nothing at `path`.
    fn resolve_existing(&self, path: &Path) -> pklr::Result<Option<PathBuf>> {
        match self.resolve(path) {
            Ok(resolved) => Ok(Some(resolved)),
            Err(pklr::Error::Io(_, error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

fn io_error(path: &Path, error: io::Error) -> pklr::Error {
    pklr::Error::Io(path.to_path_buf(), error)
}

fn denied<T>(action: &str) -> pklr::Result<T> {
    Err(pklr::Error::Eval(format!(
        "a config file is not allowed to {action}"
    )))
}

impl EvalCapabilities for Sandbox {
    fn read_to_string(&mut self, path: &Path) -> pklr::Result<String> {
        fs::read_to_string(self.resolve(path)?).map_err(|error| io_error(path, error))
    }

    fn read_bytes(&mut self, path: &Path) -> pklr::Result<Vec<u8>> {
        fs::read(self.resolve(path)?).map_err(|error| io_error(path, error))
    }

    fn path_exists(&mut self, path: &Path) -> pklr::Result<bool> {
        Ok(self.resolve_existing(path)?.is_some())
    }

    fn is_file(&mut self, path: &Path) -> pklr::Result<bool> {
        Ok(self
            .resolve_existing(path)?
            .is_some_and(|resolved| resolved.is_file()))
    }

    fn canonicalize(&mut self, path: &Path) -> pklr::Result<PathBuf> {
        self.resolve(path)
    }

    fn glob_access(&mut self) -> Option<&mut dyn GlobAccess> {
        Some(self)
    }

    fn create_dir_all(&mut self, _: &Path) -> pklr::Result<()> {
        denied("write files")
    }

    fn write_atomic(&mut self, _: &Path, _: &[u8]) -> pklr::Result<()> {
        denied("write files")
    }

    fn remove_file(&mut self, _: &Path) -> pklr::Result<()> {
        denied("write files")
    }

    fn temp_dir(&mut self, _: &str) -> pklr::Result<PathBuf> {
        denied("write files")
    }

    fn read_env(&mut self, _: &str) -> pklr::Result<Option<String>> {
        denied("read environment variables")
    }

    fn env_vars(&mut self) -> pklr::Result<Vec<(String, String)>> {
        denied("read environment variables")
    }

    fn fetch_text(&mut self, _: &str) -> pklr::Result<String> {
        denied("use the network")
    }

    fn fetch_bytes(&mut self, _: &str) -> pklr::Result<Vec<u8>> {
        denied("use the network")
    }
}

impl GlobAccess for Sandbox {
    fn is_file(&mut self, path: &Path) -> pklr::Result<bool> {
        EvalCapabilities::is_file(self, path)
    }

    fn list_dir(&mut self, path: &Path) -> pklr::Result<Vec<(String, bool)>> {
        match self.resolve_existing(path)? {
            Some(resolved) => NativeGlobAccess.list_dir(&resolved),
            None => Ok(Vec::new()),
        }
    }
}
