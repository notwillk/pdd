//! Looks up an entity by its ID.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::config::Project;
use crate::entities::{TERM, check_definition};
use crate::hash::Hashes;
use crate::id::{EntityType, Id, ULID_PLACEHOLDER};
use crate::lint::{DIRECTION, PROMISE, check_filename};
use crate::mdx::{self, MdxError};
use crate::tree::{self, TreeError, read_entries, split_ulid};

/// An entity as it is now.
#[derive(Debug)]
pub struct Entity {
    /// The ID it was looked up by, with its current hash.
    id: Id,
    /// The path of its file from the root node.
    path: String,
    /// Set if it is a term.
    definition: Option<String>,
    source: String,
    /// Whether the ID it was looked up by had another hash.
    pub changed: bool,
}

impl Entity {
    /// The entity as `pdd entity` prints it.
    pub fn to_json(&self) -> serde_json::Value {
        let mut json = serde_json::Map::new();
        json.insert("id".into(), self.id.to_string().into());
        json.insert("type".into(), self.id.entity_type.name().into());
        json.insert("path".into(), self.path.clone().into());
        if let Some(local) = &self.id.local {
            json.insert("localId".into(), local.clone().into());
        }
        if let Some(definition) = &self.definition {
            json.insert("definition".into(), definition.clone().into());
        }
        json.insert("source".into(), self.source.clone().into());
        if let Some(hash) = &self.id.hash {
            json.insert(
                "hash".into(),
                serde_json::json!({"algorithm": hash.algorithm(), "value": hash.value()}),
            );
        }
        if self.changed {
            json.insert("_changed".into(), true.into());
        }
        json.into()
    }
}

/// There is no entity to return.
#[derive(Debug)]
pub enum EntityError {
    InvalidId(String),
    /// The tree has no such entity, or it is not clear what it is.
    NotFound(String),
    Tree(TreeError),
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(message) => write!(f, "invalid ID: {message}"),
            Self::NotFound(message) => f.write_str(message),
            Self::Tree(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for EntityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Tree(error) => error.source(),
            Self::InvalidId(_) | Self::NotFound(_) => None,
        }
    }
}

impl From<TreeError> for EntityError {
    fn from(error: TreeError) -> Self {
        Self::Tree(error)
    }
}

/// Finds the entity that `id` means in the project's tree. Reads no other file, apart
/// from the `.pddignore` files that apply to it.
pub fn find(project: &Project, id: &str) -> Result<Entity, EntityError> {
    let mut id = Id::parse(id).map_err(EntityError::InvalidId)?;
    let (file, path) = find_file(project, &id.path)?;
    let not_found = |message| Err(EntityError::NotFound(message));

    let name = path.rsplit('/').next().unwrap_or_default();
    let file_type = match name {
        PROMISE => Some(EntityType::Promise),
        DIRECTION => Some(EntityType::Direction),
        _ if check_filename(name).is_none() => Some(EntityType::Detail),
        _ => None,
    };
    // A term can only be defined in a detail.
    let expected = match id.entity_type {
        EntityType::Term => EntityType::Detail,
        entity_type => entity_type,
    };
    if file_type != Some(expected) {
        return not_found(format!("`{path}` is not a {}", expected.name()));
    }

    let Ok(text) = String::from_utf8(tree::read_file(&file)?) else {
        return not_found(format!("`{path}` is not UTF-8 text"));
    };
    let (source, hashes, definition) = match &id.local {
        None => {
            let hashes = Hashes::of(text.as_bytes());
            (text, hashes, None)
        }
        Some(local) => find_term(&file, &path, text, local)?,
    };
    let (current, changed) = match &id.hash {
        Some(hash) => (hashes.like(hash), hashes.like(hash) != hash),
        None => (hashes.preferred(), false),
    };
    id.hash = Some(current.clone());
    Ok(Entity {
        id,
        path,
        definition,
        source,
        changed,
    })
}

/// Finds the file that the path in an ID means. Returns where it is, and its path from
/// the root node.
fn find_file(project: &Project, path: &str) -> Result<(PathBuf, String), EntityError> {
    let (mut ignored, mut directory_name) = tree::ignore_files_above(project)?;
    let mut directory = project.tree.clone();
    let mut found = Vec::new();
    let mut names = path.split('/').peekable();
    while let Some(name) = names.next() {
        let is_file = names.peek().is_none();
        ignored.enter(&directory_name, &directory)?;
        // Listing the directory, instead of opening the path, finds only exact names.
        // A symlink is neither a file nor a directory here, so it is not followed.
        let mut matches = Vec::new();
        for (path, file_type) in read_entries(&directory)? {
            let Some(entry) = path.file_name() else {
                continue;
            };
            let is_wanted_type = if is_file {
                file_type.is_file()
            } else {
                file_type.is_dir()
            };
            if is_wanted_type
                && let Some(text) = entry.to_str()
                && (text == name || is_file && is_short_for(name, text))
                && !ignored.is_ignored(entry, file_type.is_dir())
            {
                matches.push((text.to_string(), entry.to_os_string(), path.clone()));
            }
        }
        let next = matches.pop();
        if !matches.is_empty() {
            let message = format!("`{path}` matches more than one file");
            return Err(EntityError::NotFound(message));
        }
        let Some((text, entry, next)) = next else {
            let message = format!("there is no file `{path}` in the tree");
            return Err(EntityError::NotFound(message));
        };
        found.push(text);
        directory_name = entry;
        directory = next;
    }
    Ok((directory, found.join("/")))
}

/// Whether `short` is `name` with a placeholder for its ULID.
fn is_short_for(short: &str, name: &str) -> bool {
    short
        .strip_prefix(ULID_PLACEHOLDER)
        .is_some_and(|rest| split_ulid(name).is_some_and(|(_, slug)| slug == rest))
}

/// Finds the definition of the term `local` in `text`. Returns its source, hashes and
/// description.
fn find_term(
    file: &Path,
    path: &str,
    text: String,
    local: &str,
) -> Result<(String, Hashes, Option<String>), EntityError> {
    let not_found = |message| Err(EntityError::NotFound(message));
    let components = match mdx::components(text.clone()) {
        Ok(components) => components,
        Err(MdxError::Invalid { line, message }) => {
            let line = line.map(|line| format!(":{line}")).unwrap_or_default();
            return not_found(format!("`{path}{line}` is not valid MDX: {message}"));
        }
        Err(MdxError::Unchecked(message)) => {
            let path = file.to_path_buf();
            return Err(TreeError::Check { path, message }.into());
        }
    };
    let mut definitions = components.iter().filter(|component| {
        component.name == TERM
            && component.attribute("id") == Some(local)
            && component.attribute("ref").is_none()
    });
    let Some(term) = definitions.next() else {
        return not_found(format!("`{local}` is not defined in `{path}`"));
    };
    if definitions.next().is_some() {
        return not_found(format!("`{local}` is defined more than once in `{path}`"));
    }
    if let Err(message) = check_definition(term) {
        return not_found(format!("`{path}:{}`: {message}", term.line));
    }
    let source = text[term.source.clone()].to_string();
    let hashes = Hashes::of(source.as_bytes());
    let definition = term.attribute("definition").map(str::to_string);
    Ok((source, hashes, definition))
}
