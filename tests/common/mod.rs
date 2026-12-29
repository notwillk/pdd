//! Runs `pdd` in temporary directories.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs, process};

/// A directory for one test, deleted when dropped. It is outside this
/// repository, so that searching upward does not find the repository's own
/// config file.
pub struct Workspace(PathBuf);

impl Workspace {
    /// Fills the directory with files, given as path and content. A path ending
    /// in `/` creates a directory.
    pub fn new(test: &str, files: &[(&str, &str)]) -> Self {
        let dir = env::temp_dir().join(format!("pdd-test-{}-{test}", process::id()));
        fs::create_dir(&dir).unwrap();
        let workspace = Workspace(fs::canonicalize(dir).unwrap());
        for (path, content) in files {
            let full = workspace.path(path);
            if path.ends_with('/') {
                fs::create_dir_all(full).unwrap();
            } else {
                fs::create_dir_all(full.parent().unwrap()).unwrap();
                fs::write(full, content).unwrap();
            }
        }
        workspace
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    /// Runs `pdd` in `dir`, relative to the workspace.
    pub fn pdd(&self, dir: &str, args: &[&str]) -> Run {
        run(&self.path(dir), args)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
pub struct Run {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

fn run(dir: &Path, args: &[&str]) -> Run {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_pdd"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    Run {
        status: status.code(),
        stdout: String::from_utf8(stdout).unwrap(),
        stderr: String::from_utf8(stderr).unwrap(),
    }
}
