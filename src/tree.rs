//! Reads the files and directories of a tree.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::config::Project;
use crate::ignore_files::{self, IgnoreFiles};

const ULID_LEN: usize = 26;

/// Far more than any real file needs. Parsing one this large takes seconds.
const MAX_FILE_LEN: u64 = 1024 * 1024;

/// The tree, or a part of it that is needed, could not be read.
#[derive(Debug)]
pub enum TreeError {
    Read {
        path: PathBuf,
        source: io::Error,
    },
    /// An `.mdx` file is too large, or took too long to parse.
    Check {
        path: PathBuf,
        message: String,
    },
    /// A `.pddignore` file has an invalid pattern.
    Pattern {
        path: PathBuf,
        line: usize,
        pattern: String,
        message: String,
    },
    /// A `.pddignore` file ignores the whole tree.
    TreeIgnored {
        tree: PathBuf,
    },
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Check { path, message } => {
                write!(f, "cannot check {}: {message}", path.display())
            }
            Self::Pattern {
                path,
                line,
                pattern,
                message,
            } => write!(
                f,
                "{}:{line}: invalid pattern `{pattern}`: {message}",
                path.display()
            ),
            Self::TreeIgnored { tree } => write!(
                f,
                "a {} file ignores the whole tree, {}",
                ignore_files::FILE_NAME,
                tree.display()
            ),
        }
    }
}

impl std::error::Error for TreeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Check { .. } | Self::Pattern { .. } | Self::TreeIgnored { .. } => None,
        }
    }
}

/// Reads the `.pddignore` files above the project's tree, which apply to it too. Also
/// returns the name of the tree's directory, to enter next.
pub fn ignore_files_above(project: &Project) -> Result<(IgnoreFiles, OsString), TreeError> {
    let mut ignored = IgnoreFiles::default();
    let mut directory = project.directory.clone();
    let mut directory_name = OsStr::new("");
    for name in &project.tree_in_directory {
        ignored.enter(directory_name, &directory)?;
        if ignored.is_ignored(name, true) {
            return Err(TreeError::TreeIgnored {
                tree: project.tree.clone(),
            });
        }
        directory.push(name);
        directory_name = name;
    }
    Ok((ignored, directory_name.to_os_string()))
}

/// Reads a file, unless it is larger than `MAX_FILE_LEN`.
pub fn read_file(path: &Path) -> Result<Vec<u8>, TreeError> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_LEN + 1).read_to_end(&mut bytes))
        .map_err(|source| TreeError::Read {
            path: path.to_path_buf(),
            source,
        })?;
    if bytes.len() as u64 > MAX_FILE_LEN {
        return Err(TreeError::Check {
            path: path.to_path_buf(),
            message: "it is larger than 1 MiB".to_string(),
        });
    }
    Ok(bytes)
}

/// Lists a directory's entries sorted by path, so reports are repeatable.
pub fn read_entries(dir: &Path) -> Result<Vec<(PathBuf, fs::FileType)>, TreeError> {
    let read = || {
        let mut entries = fs::read_dir(dir)?
            .map(|entry| {
                let entry = entry?;
                Ok((entry.path(), entry.file_type()?))
            })
            .collect::<io::Result<Vec<_>>>()?;
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    };
    read().map_err(|source| TreeError::Read {
        path: dir.to_path_buf(),
        source,
    })
}

/// Splits off the ULID that `stem` starts with, if it does.
pub fn split_ulid(stem: &str) -> Option<(&str, &str)> {
    stem.split_at_checked(ULID_LEN)
        .filter(|(start, _)| is_ulid(start))
}

/// An uppercase ULID: 26 Crockford base32 characters. The first is at most 7,
/// because 26 characters hold 130 bits and a ULID has 128.
fn is_ulid(s: &str) -> bool {
    s.len() == ULID_LEN
        && matches!(s.as_bytes()[0], b'0'..=b'7')
        && s.bytes().all(|b| {
            b.is_ascii_digit()
                || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'L' | b'O' | b'U'))
        })
}
