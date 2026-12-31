//! Checks a PDD tree's names and structure against the specification.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::Project;
use crate::ignore_files::{self, IgnoreFiles};
use crate::rule::{Level, Rule, RuleLevels};

const PROMISE: &str = "promise.mdx";
const DIRECTION: &str = "direction.mdx";
const ULID_LEN: usize = 26;

/// One place where a tree breaks a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub path: PathBuf,
    pub level: Level,
    pub rule: Rule,
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}: {} [{}]",
            self.path.display(),
            self.level,
            self.message,
            self.rule.id()
        )
    }
}

impl Violation {
    /// The violation as `--jsonl` prints it. A path that is not UTF-8 gains
    /// replacement characters.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "path": self.path.to_string_lossy(),
            "level": self.level.to_string(),
            "rule": self.rule.id(),
            "message": self.message,
        })
    }
}

/// The tree could not be checked, or not fully.
#[derive(Debug)]
pub enum LintError {
    Read {
        path: PathBuf,
        source: io::Error,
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

impl fmt::Display for LintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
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

impl std::error::Error for LintError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Pattern { .. } | Self::TreeIgnored { .. } => None,
        }
    }
}

/// Checks the project's tree against the rules that are at least as severe as
/// `threshold`. Returns every violation, with each node's own violations before
/// those of its children.
pub fn lint(project: &Project, threshold: Level) -> Result<Vec<Violation>, LintError> {
    // The `.pddignore` files above the tree apply to it too.
    let mut ignored = IgnoreFiles::default();
    let mut directory = project.directory.clone();
    let mut directory_name = OsStr::new("");
    for name in &project.tree_in_directory {
        ignored.enter(directory_name, &directory)?;
        if ignored.is_ignored(name, true) {
            return Err(LintError::TreeIgnored {
                tree: project.tree.clone(),
            });
        }
        directory.push(name);
        directory_name = name;
    }

    let mut linter = Linter {
        levels: &project.levels,
        threshold,
        ignored,
        details: HashMap::new(),
        violations: Vec::new(),
    };
    linter.node(&project.tree, directory_name, true)?;
    Ok(linter.violations)
}

struct Linter<'a> {
    levels: &'a RuleLevels,
    threshold: Level,
    ignored: IgnoreFiles,
    /// The first detail found with each ULID.
    details: HashMap<String, PathBuf>,
    violations: Vec<Violation>,
}

impl Linter<'_> {
    /// Records a violation, unless its rule is not being checked.
    fn report(&mut self, path: &Path, rule: Rule, message: impl Into<String>) {
        if let Some(level) = self.levels.get(rule)
            && level >= self.threshold
        {
            self.violations.push(Violation {
                path: path.to_path_buf(),
                level,
                rule,
                message: message.into(),
            });
        }
    }

    /// Checks a node and those below it. `name` is its name in the directory above.
    fn node(&mut self, node: &Path, name: &OsStr, is_root: bool) -> Result<(), LintError> {
        let entries = read_entries(node)?;
        self.ignored.enter(name, node)?;
        let mut children = Vec::new();
        let mut files = Vec::new();
        let mut has_promise = false;
        let mut has_node_file = false;

        for (path, file_type) in entries {
            let raw_name = path.file_name().unwrap_or_default();
            if self.ignored.is_ignored(raw_name, file_type.is_dir()) {
                continue;
            }
            if file_type.is_dir() {
                children.push(path);
                continue;
            }
            if file_type.is_file() && raw_name == ignore_files::FILE_NAME {
                continue;
            }
            let name = file_name(&path);
            // Symlinks are not followed: a link to a directory could form a cycle.
            let broken = if file_type.is_symlink() {
                Some((Rule::NoSymlinks, "a symlink"))
            } else if file_type.is_file() {
                check_filename(&name)
            } else {
                Some((Rule::NodeFilesOnly, "not a regular file"))
            };
            if broken.is_none() {
                has_node_file = true;
                has_promise |= name == PROMISE;
            }
            files.push((path, broken));
        }

        if is_root {
            if !has_promise {
                self.report(node, Rule::RootPromise, "the root node has no promise.mdx");
            }
        } else {
            if !is_kebab_case(&file_name(node)) {
                self.report(
                    node,
                    Rule::NodeKebabCase,
                    "the directory name is not kebab-case",
                );
            }
            if !has_node_file {
                self.report(
                    node,
                    Rule::NodeHasContent,
                    "the node has no promise, direction or detail",
                );
            }
        }
        // The first detail found in this node with each slug.
        let mut slugs = HashMap::new();
        for (path, broken) in files {
            if let Some((rule, message)) = broken {
                self.report(&path, rule, message);
            }
            if broken.is_none() {
                self.unique_slug(&path, &mut slugs);
            }
            // With a valid ULID, a bad slug is all that can be wrong with a detail.
            if matches!(broken, None | Some((Rule::DetailSlug, _))) {
                self.unique_ulid(path);
            }
        }
        for child in children {
            self.node(&child, child.file_name().unwrap_or_default(), false)?;
        }
        self.ignored.leave();
        Ok(())
    }

    /// Reports a detail whose slug another one in the same node already has.
    fn unique_slug(&mut self, path: &Path, slugs: &mut HashMap<String, PathBuf>) {
        let name = file_name(path);
        // A promise and a direction have no ULID, so they are left out.
        let Some((_, slug)) = split_ulid(&name) else {
            return;
        };
        if let Some(first) = slugs.get(slug) {
            let message = format!("the same slug as {}", first.display());
            self.report(path, Rule::DetailSlugUnique, message);
        } else {
            slugs.insert(slug.to_string(), path.to_path_buf());
        }
    }

    /// Reports a detail whose ULID another one already has.
    fn unique_ulid(&mut self, path: PathBuf) {
        let name = file_name(&path);
        let Some((ulid, _)) = name.strip_suffix(".mdx").and_then(split_ulid) else {
            return;
        };
        if let Some(first) = self.details.get(ulid) {
            let message = format!("the same ULID as {}", first.display());
            self.report(&path, Rule::DetailUlidUnique, message);
        } else {
            let ulid = ulid.to_string();
            self.details.insert(ulid, path);
        }
    }
}

/// Lists a directory's entries sorted by path, so reports are repeatable.
fn read_entries(dir: &Path) -> Result<Vec<(PathBuf, fs::FileType)>, LintError> {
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
    read().map_err(|source| LintError::Read {
        path: dir.to_path_buf(),
        source,
    })
}

/// A name that is not UTF-8 gains a replacement character, which no rule allows.
fn file_name(path: &Path) -> Cow<'_, str> {
    path.file_name()
        .map_or(Cow::Borrowed(""), OsStr::to_string_lossy)
}

/// Returns the rule a filename breaks, if any.
fn check_filename(name: &str) -> Option<(Rule, &'static str)> {
    if name == PROMISE || name == DIRECTION {
        return None;
    }
    let Some(stem) = name.strip_suffix(".mdx") else {
        return Some((
            Rule::NodeFilesOnly,
            "not a promise, direction or detail (.mdx) file",
        ));
    };
    let Some((_, rest)) = split_ulid(stem) else {
        return Some((
            Rule::DetailUlid,
            "a detail filename must start with an uppercase ULID",
        ));
    };
    if !rest.strip_prefix('-').is_some_and(is_kebab_case) {
        return Some((
            Rule::DetailSlug,
            "the ULID must be followed by a hyphen and a kebab-case slug",
        ));
    }
    None
}

/// Splits off the ULID that `stem` starts with, if it does.
fn split_ulid(stem: &str) -> Option<(&str, &str)> {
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

/// Lowercase letters and digits, in words separated by single hyphens.
fn is_kebab_case(s: &str) -> bool {
    s.split('-').all(|word| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(name: &str) -> Option<Rule> {
        check_filename(name).map(|(rule, _)| rule)
    }

    #[test]
    fn accepts_node_files() {
        for name in [
            "promise.mdx",
            "direction.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-parsable-and-agent-enforced.mdx",
            "7ZZZZZZZZZZZZZZZZZZZZZZZZZ-v2.mdx",
        ] {
            assert_eq!(rule(name), None, "{name}");
        }
    }

    #[test]
    fn rejects_details_without_a_ulid() {
        for name in [
            "notes.mdx",
            "Promise.mdx",
            ".mdx",
            "01arz3ndektsv4rrffq69g5fav-lowercase-ulid.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FA-short-ulid.mdx",
            "81ARZ3NDEKTSV4RRFFQ69G5FAV-ulid-overflow.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAI-letter-not-in-base32.mdx",
            // A multi-byte character across the ULID boundary must not panic.
            "01ARZ3NDEKTSV4RRFFQ69G5FAé-slug.mdx",
        ] {
            assert_eq!(rule(name), Some(Rule::DetailUlid), "{name}");
        }
    }

    #[test]
    fn rejects_details_without_a_slug() {
        for name in [
            "01ARZ3NDEKTSV4RRFFQ69G5FAV.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV_slug.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-Not-Kebab.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-double--hyphen.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-trailing-.mdx",
        ] {
            assert_eq!(rule(name), Some(Rule::DetailSlug), "{name}");
        }
    }

    #[test]
    fn rejects_other_files() {
        for name in ["promise.md", "README", ".DS_Store", "promise.MDX", "a.png"] {
            assert_eq!(rule(name), Some(Rule::NodeFilesOnly), "{name}");
        }
    }
}
