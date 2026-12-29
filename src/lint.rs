//! Checks a PDD tree's names and structure against the specification.

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const PROMISE: &str = "promise.mdx";
const DIRECTION: &str = "direction.mdx";
const ULID_LEN: usize = 26;

/// A specification rule that lint enforces. Each is displayed as the slug of the
/// decision that defines it in `bootstrap/specification/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    RequiredFiles,
    DecisionFilenames,
    OnlyNodeFiles,
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Rule::RequiredFiles => "required-files",
            Rule::DecisionFilenames => "decision-filenames",
            Rule::OnlyNodeFiles => "only-node-files",
        })
    }
}

/// One place where a tree breaks a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub path: PathBuf,
    pub rule: Rule,
    pub message: &'static str,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} [{}]",
            self.path.display(),
            self.message,
            self.rule
        )
    }
}

/// The tree could not be read, so it was not fully checked.
#[derive(Debug)]
pub struct ReadError {
    pub path: PathBuf,
    pub source: io::Error,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot read {}: {}", self.path.display(), self.source)
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Checks the tree whose root node is `root` and returns every violation, with
/// each node's own violations before those of its children.
pub fn lint(root: &Path) -> Result<Vec<Violation>, ReadError> {
    let mut violations = Vec::new();
    lint_node(root, true, &mut violations)?;
    Ok(violations)
}

fn lint_node(node: &Path, is_root: bool, violations: &mut Vec<Violation>) -> Result<(), ReadError> {
    let mut children = Vec::new();
    let mut file_violations = Vec::new();
    let mut has_promise = false;
    let mut has_node_file = false;

    for (path, file_type) in read_entries(node)? {
        if file_type.is_dir() {
            children.push(path);
            continue;
        }
        // Symlinks are not followed: a link to a directory could form a cycle.
        let broken = if file_type.is_file() {
            check_filename(path.file_name().unwrap_or_default())
        } else {
            Some((Rule::OnlyNodeFiles, "not a regular file or directory"))
        };
        match broken {
            Some((rule, message)) => file_violations.push(Violation {
                path,
                rule,
                message,
            }),
            None => {
                has_node_file = true;
                has_promise |= path.file_name() == Some(OsStr::new(PROMISE));
            }
        }
    }

    let missing = if is_root && !has_promise {
        Some("the root node has no promise.mdx")
    } else if !has_node_file {
        Some("the node has no promise, direction or decision")
    } else {
        None
    };
    if let Some(message) = missing {
        violations.push(Violation {
            path: node.to_path_buf(),
            rule: Rule::RequiredFiles,
            message,
        });
    }
    violations.append(&mut file_violations);

    for child in children {
        lint_node(&child, false, violations)?;
    }
    Ok(())
}

/// Lists a directory's entries sorted by path, so reports are repeatable.
fn read_entries(dir: &Path) -> Result<Vec<(PathBuf, fs::FileType)>, ReadError> {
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
    read().map_err(|source| ReadError {
        path: dir.to_path_buf(),
        source,
    })
}

/// Returns the rule a filename breaks, if any.
fn check_filename(name: &OsStr) -> Option<(Rule, &'static str)> {
    // A name that is not UTF-8 gains a replacement character, which no rule allows.
    let name = name.to_string_lossy();
    if name == PROMISE || name == DIRECTION {
        return None;
    }
    let Some(stem) = name.strip_suffix(".mdx") else {
        return Some((
            Rule::OnlyNodeFiles,
            "not a promise, direction or decision (.mdx) file",
        ));
    };
    let Some((_, rest)) = stem.split_at_checked(ULID_LEN).filter(|(u, _)| is_ulid(u)) else {
        return Some((
            Rule::DecisionFilenames,
            "a decision filename must start with an uppercase ULID",
        ));
    };
    if !rest.strip_prefix('-').is_some_and(is_kebab_case) {
        return Some((
            Rule::DecisionFilenames,
            "the ULID must be followed by a hyphen and a kebab-case slug",
        ));
    }
    None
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
        check_filename(OsStr::new(name)).map(|(rule, _)| rule)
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
    fn rejects_bad_decision_filenames() {
        for name in [
            "notes.mdx",
            "Promise.mdx",
            ".mdx",
            "01arz3ndektsv4rrffq69g5fav-lowercase-ulid.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FA-short-ulid.mdx",
            "81ARZ3NDEKTSV4RRFFQ69G5FAV-ulid-overflow.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAI-letter-not-in-base32.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV_slug.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-Not-Kebab.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-double--hyphen.mdx",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV-trailing-.mdx",
            // A multi-byte character across the ULID boundary must not panic.
            "01ARZ3NDEKTSV4RRFFQ69G5FAé-slug.mdx",
        ] {
            assert_eq!(rule(name), Some(Rule::DecisionFilenames), "{name}");
        }
    }

    #[test]
    fn rejects_other_files() {
        for name in ["promise.md", "README", ".DS_Store", "promise.MDX", "a.png"] {
            assert_eq!(rule(name), Some(Rule::OnlyNodeFiles), "{name}");
        }
    }
}
