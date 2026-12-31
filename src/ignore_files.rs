//! Finds which paths `.pddignore` files leave out of the tree.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::tree::TreeError;

pub const FILE_NAME: &str = ".pddignore";

/// The `.pddignore` files that apply to one directory: its own and those above.
#[derive(Default)]
pub struct IgnoreFiles(Vec<Directory>);

struct Directory {
    /// Its name in the directory above. Not used for the first one.
    name: OsString,
    patterns: Gitignore,
}

impl IgnoreFiles {
    /// Moves down into `name`, whose full path is `path`, and reads its
    /// `.pddignore`.
    pub fn enter(&mut self, name: &OsStr, path: &Path) -> Result<(), TreeError> {
        self.0.push(Directory {
            name: name.to_os_string(),
            patterns: read_patterns(&path.join(FILE_NAME))?,
        });
        Ok(())
    }

    /// Moves back up from the last directory entered.
    pub fn leave(&mut self) {
        self.0.pop();
    }

    /// Whether `name`, in the last directory entered, is ignored. The directories
    /// entered must not be ignored themselves.
    pub fn is_ignored(&self, name: &OsStr, is_dir: bool) -> bool {
        let mut path = PathBuf::from(name);
        for directory in self.0.iter().rev() {
            match directory.patterns.matched(&path, is_dir) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => path = Path::new(&directory.name).join(path),
            }
        }
        false
    }
}

/// Reads a `.pddignore` file. Like git, does not follow a symlink.
fn read_patterns(path: &Path) -> Result<Gitignore, TreeError> {
    let read_error = |source| TreeError::Read {
        path: path.to_path_buf(),
        source,
    };
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(Gitignore::empty()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Gitignore::empty()),
        Err(error) => return Err(read_error(error)),
    }
    let text = fs::read_to_string(path).map_err(read_error)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);

    // Paths to match are already relative to the file's directory.
    let mut builder = GitignoreBuilder::new(".");
    builder.allow_unclosed_class(false);
    for (index, line) in text.lines().enumerate() {
        // Comments may contain anything.
        if line.starts_with('#') {
            continue;
        }
        let added = escape_braces(line)
            .map_err(str::to_string)
            .and_then(|line| match builder.add_line(None, &line) {
                Ok(_) => Ok(()),
                Err(ignore::Error::Glob { err, .. }) => Err(err),
                Err(error) => Err(error.to_string()),
            });
        if let Err(message) = added {
            return Err(TreeError::Pattern {
                path: path.to_path_buf(),
                line: index + 1,
                pattern: line.to_string(),
                message,
            });
        }
    }
    builder
        .build()
        .map_err(|error| read_error(io::Error::other(error)))
}

/// Escapes braces, which have no special meaning in git but do in `ignore`. A
/// backslash inside `[...]` is an error, because `ignore` does not support it.
fn escape_braces(pattern: &str) -> Result<String, &'static str> {
    let mut escaped = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        let len = match c {
            '\\' => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            '[' => class_len(rest),
            _ => c.len_utf8(),
        };
        let (part, after) = rest.split_at(len);
        if c == '[' && part.contains('\\') {
            return Err("a backslash inside [...] is not supported");
        }
        if matches!(c, '{' | '}') {
            escaped.push('\\');
        }
        escaped.push_str(part);
        rest = after;
    }
    Ok(escaped)
}

/// The length of the character class that `pattern` starts with, or all of
/// `pattern` if the class is not closed.
fn class_len(pattern: &str) -> usize {
    let mut at = 1;
    if pattern[at..].starts_with(['!', '^']) {
        at += 1;
    }
    // A `]` in first place is an ordinary character.
    if pattern[at..].starts_with(']') {
        at += 1;
    }
    while let Some(c) = pattern[at..].chars().next() {
        if c == ']' {
            return at + 1;
        }
        // A named class, such as `[:digit:]`, contains a `]`.
        let named = pattern[at..]
            .strip_prefix("[:")
            .and_then(|name| name.find(":]").filter(|end| is_word(&name[..*end])));
        at += named.map_or(c.len_utf8(), |end| end + 4);
    }
    pattern.len()
}

fn is_word(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphabetic())
}
