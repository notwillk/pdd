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

pub const CONFIG_FILENAME: &str = ".pdd.pkl";
const DEFAULT_BASE_DIRECTORY: &str = "pdd";
const BASE_DIRECTORY: &str = "baseDirectory";

/// Far longer than a real config needs. Stops one that never finishes.
const TIME_LIMIT: Duration = Duration::from_secs(2);

/// As much as a main thread usually has, for deeply nested config files.
const STACK_SIZE: usize = 8 * 1024 * 1024;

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

/// Returns the root node of the tree to work on. `config` is a specific config
/// file; without one, the config file is searched for from `current_dir` up.
///
/// The path is relative to `current_dir` if the tree is inside it.
pub fn find_tree(current_dir: &Path, config: Option<&Path>) -> Result<PathBuf, ConfigError> {
    let config = match config {
        Some(path) => Some(current_dir.join(path)),
        None => search(current_dir)?,
    };
    let (directory, base_directory) = match &config {
        Some(path) => (parent(path), base_directory(path)?),
        None => (current_dir, DEFAULT_BASE_DIRECTORY.to_string()),
    };

    let tree = directory.join(base_directory);
    // A config file or a symlink from an untrusted repository must not point the
    // tool at the rest of the disk.
    if !canonicalize(&tree)?.starts_with(canonicalize(directory)?) {
        return Err(ConfigError::Outside {
            tree,
            directory: directory.to_path_buf(),
        });
    }
    Ok(match tree.strip_prefix(current_dir) {
        Ok(relative) if relative.as_os_str().is_empty() => PathBuf::from("."),
        Ok(relative) => relative.to_path_buf(),
        Err(_) => tree,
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

/// Evaluates the config file at `path` and returns its base directory.
fn base_directory(path: &Path) -> Result<String, ConfigError> {
    // Checked first because the evaluator's own message is less clear.
    canonicalize(path)?;
    let invalid = |message: String| ConfigError::Invalid {
        path: path.to_path_buf(),
        message,
    };

    let sandbox = Sandbox {
        directory: canonicalize(parent(path))?,
    };
    let options = evaluate(path, sandbox).map_err(invalid)?;
    let options = options
        .as_object()
        .ok_or_else(|| invalid("it must be a set of options".to_string()))?;

    if let Some(unknown) = options.keys().find(|key| *key != BASE_DIRECTORY) {
        return Err(invalid(format!("unknown option `{unknown}`")));
    }
    match options.get(BASE_DIRECTORY) {
        None => Ok(DEFAULT_BASE_DIRECTORY.to_string()),
        Some(value) => value
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| invalid(format!("`{BASE_DIRECTORY}` must be a string"))),
    }
}

/// Evaluates the file at `path` to JSON, giving up after `TIME_LIMIT`.
fn evaluate(path: &Path, sandbox: Sandbox) -> Result<serde_json::Value, String> {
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
