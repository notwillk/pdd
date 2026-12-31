//! Checks a PDD tree's names, structure and entities against the specification.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::config::Project;
use crate::entities::{Entities, FileEntities, Unresolved};
use crate::id::{EntityType, Reference, ULID_PLACEHOLDER, is_kebab_case};
use crate::ignore_files::{self, IgnoreFiles};
use crate::mdx::{self, Component, MdxError};
use crate::rule::{Level, Rule, RuleLevels};

const PROMISE: &str = "promise.mdx";
const DIRECTION: &str = "direction.mdx";
const TERM: &str = "pdd.term";
const ULID_LEN: usize = 26;

/// Far more than any real file needs. Parsing one this large takes seconds.
const MAX_FILE_LEN: u64 = 1024 * 1024;

/// One place where a tree breaks a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub path: PathBuf,
    /// Set if the violation is inside a file.
    pub line: Option<usize>,
    pub level: Level,
    pub rule: Rule,
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.path.display())?;
        if let Some(line) = self.line {
            write!(f, "{line}:")?;
        }
        write!(f, " {}: {} [{}]", self.level, self.message, self.rule.id())
    }
}

impl Violation {
    /// The violation as `--jsonl` prints it. A path that is not UTF-8 gains
    /// replacement characters.
    pub fn to_json(&self) -> serde_json::Value {
        let mut json = serde_json::Map::new();
        json.insert("path".into(), self.path.to_string_lossy().into());
        if let Some(line) = self.line {
            json.insert("line".into(), line.into());
        }
        json.insert("level".into(), self.level.to_string().into());
        json.insert("rule".into(), self.rule.id().into());
        json.insert("message".into(), self.message.clone().into());
        json.into()
    }
}

/// The tree could not be checked, or not fully.
#[derive(Debug)]
pub enum LintError {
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

impl fmt::Display for LintError {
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

impl std::error::Error for LintError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Check { .. } | Self::Pattern { .. } | Self::TreeIgnored { .. } => None,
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
        root: &project.tree,
        entities: Entities::default(),
        references: Vec::new(),
        violations: Vec::new(),
    };
    linter.node(&project.tree, directory_name, true)?;
    linter.resolve_references();
    Ok(linter.violations)
}

struct Linter<'a> {
    levels: &'a RuleLevels,
    threshold: Level,
    ignored: IgnoreFiles,
    /// The first detail found with each ULID.
    details: HashMap<String, PathBuf>,
    /// The root node's directory.
    root: &'a Path,
    entities: Entities,
    /// Every valid `ref`, in the order found.
    references: Vec<FoundReference>,
    violations: Vec<Violation>,
}

/// A path and line number.
/// A valid `ref`, to look up once the whole tree is read.
struct FoundReference {
    path: PathBuf,
    line: usize,
    file: usize,
    reference: Reference,
}

impl Linter<'_> {
    /// Records a violation about a file or directory's name.
    fn report(&mut self, path: &Path, rule: Rule, message: impl Into<String>) {
        self.report_at(path, None, rule, message);
    }

    /// Records a violation, unless its rule is not being checked.
    fn report_at(
        &mut self,
        path: &Path,
        line: Option<usize>,
        rule: Rule,
        message: impl Into<String>,
    ) {
        if let Some(level) = self.levels.get(rule)
            && level >= self.threshold
        {
            self.violations.push(Violation {
                path: path.to_path_buf(),
                line,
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
            let is_file = !matches!(broken, Some((Rule::NoSymlinks | Rule::NodeFilesOnly, _)));
            if is_file {
                self.contents(&path)?;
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

    /// Checks what is inside an `.mdx` file.
    fn contents(&mut self, path: &Path) -> Result<(), LintError> {
        let cannot_check = |message| LintError::Check {
            path: path.to_path_buf(),
            message,
        };
        let bytes = read_file(path)?;
        if bytes.len() as u64 > MAX_FILE_LEN {
            return Err(cannot_check("it is larger than 1 MiB".to_string()));
        }
        let Ok(text) = String::from_utf8(bytes) else {
            self.report(path, Rule::MdxValid, "not UTF-8 text");
            self.add_entities(path, None);
            return Ok(());
        };
        let components = match mdx::components(text) {
            Ok(components) => components,
            Err(MdxError::Invalid { line, message }) => {
                let message = format!("not valid MDX: {message}");
                self.report_at(path, line, Rule::MdxValid, message);
                self.add_entities(path, None);
                return Ok(());
            }
            Err(MdxError::Unchecked(message)) => return Err(cannot_check(message)),
        };

        let mut entities = FileEntities::new();
        let mut references = Vec::new();
        for component in &components {
            if component.name == TERM {
                self.term(path, component, &mut entities, &mut references);
            } else {
                self.report_at(
                    path,
                    Some(component.line),
                    Rule::ComponentKnown,
                    format!("unknown component `{}`", component.name),
                );
            }
        }
        let file = self.add_entities(path, Some(entities));
        self.references.extend(
            references
                .into_iter()
                .map(|(line, reference)| FoundReference {
                    path: path.to_path_buf(),
                    line,
                    file,
                    reference,
                }),
        );
        Ok(())
    }

    /// Checks a term. Adds it to `entities` if it is a definition, or else to
    /// `references`.
    fn term(
        &mut self,
        path: &Path,
        term: &Component,
        entities: &mut FileEntities,
        references: &mut Vec<(usize, Reference)>,
    ) {
        let line = Some(term.line);
        let definition = term.attribute("definition");
        let mut invalid = |message: &str| self.report_at(path, line, Rule::TermValid, message);
        let id = match (term.attribute("id"), term.attribute("ref")) {
            (Some(id), None) => id,
            (None, Some(reference)) => {
                if definition.is_some() {
                    invalid("a pdd.term with a ref cannot have a definition");
                }
                match Reference::parse(reference) {
                    Ok(Reference::Id(id)) if id.entity_type != EntityType::Term => {
                        let message = "the ref is not the ID of a term";
                        self.report_at(path, line, Rule::RefValid, message);
                    }
                    Ok(reference) => references.push((term.line, reference)),
                    Err(message) => {
                        let message = format!("invalid ref: {message}");
                        self.report_at(path, line, Rule::RefValid, message);
                    }
                }
                return;
            }
            (Some(_), Some(_)) => {
                return invalid("a pdd.term cannot have both an id and a ref");
            }
            (None, None) => {
                return invalid("a pdd.term must have an id or a ref, in quotes");
            }
        };

        // Even an invalid definition is recorded, so that its mentions are not
        // reported too.
        let is_id_valid = is_kebab_case(id);
        if !is_id_valid {
            invalid("the id of a pdd.term must be kebab-case");
        } else if definition.is_none_or(|definition| definition.trim().is_empty()) {
            invalid("a pdd.term with an id must have a definition, in quotes");
        } else if !term.has_content {
            invalid("a pdd.term with an id must have the term's wording inside it");
        }
        if [PROMISE, DIRECTION].contains(&&*file_name(path)) {
            self.report_at(
                path,
                line,
                Rule::TermDefinedInDetail,
                "a term can only be defined in a detail",
            );
        }
        if entities.contains_key(id) {
            let message = format!("the local identifier `{id}` is already used in this file");
            self.report_at(path, line, Rule::LocalIdUnique, message);
        } else if is_id_valid && let Some(hashes) = &term.hashes {
            entities.insert(id.to_string(), hashes.clone());
        }
    }

    /// Records what is in the file at `path`, or `None` if it could not be read.
    fn add_entities(&mut self, path: &Path, entities: Option<FileEntities>) -> usize {
        let mut paths = Vec::new();
        // An ID cannot name a path that is not UTF-8.
        let names: Option<Vec<_>> = path
            .strip_prefix(self.root)
            .ok()
            .and_then(|path| path.iter().map(OsStr::to_str).collect());
        if let Some(mut names) = names {
            paths.push(names.join("/"));
            if let Some((_, rest)) = names.pop().and_then(split_ulid) {
                let short = format!("{ULID_PLACEHOLDER}{rest}");
                names.push(&short);
                paths.push(names.join("/"));
            }
        }
        self.entities.add(paths, entities)
    }

    /// Checks where each `ref` leads. Call this after reading the whole tree.
    fn resolve_references(&mut self) {
        for found in std::mem::take(&mut self.references) {
            let (rule, message) = match self.entities.resolve(&found.reference, found.file) {
                Ok(()) => continue,
                Err(Unresolved::NotFound(message)) => (Rule::RefFound, message),
                Err(Unresolved::Stale(message)) => (Rule::RefCurrent, message),
            };
            self.report_at(&found.path, Some(found.line), rule, message);
        }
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

/// Reads a file, stopping soon after `MAX_FILE_LEN`.
fn read_file(path: &Path) -> Result<Vec<u8>, LintError> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_LEN + 1).read_to_end(&mut bytes))
        .map_err(|source| LintError::Read {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(bytes)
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
