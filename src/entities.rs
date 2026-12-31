//! The entities inside a tree's files, and which one a reference means.

use std::collections::HashMap;

use crate::hash::Hashes;
use crate::id::{Reference, is_kebab_case};
use crate::mdx::Component;

/// The name of the component for terms.
pub const TERM: &str = "pdd.term";

/// The hashes of each entity in a file, by its local identifier.
pub type FileEntities = HashMap<String, Hashes>;

/// Why a reference does not lead to an entity.
#[derive(Debug, PartialEq, Eq)]
pub enum Unresolved {
    NotFound(String),
    Stale(String),
}

#[derive(Default)]
pub struct Entities {
    /// The entities in each file, or `None` if they could not be read.
    files: Vec<Option<FileEntities>>,
    /// The files that each path in an ID can mean.
    by_path: HashMap<String, Vec<usize>>,
}

impl Entities {
    /// Adds a file, with every path that can stand for it. Returns its index.
    pub fn add(&mut self, paths: Vec<String>, entities: Option<FileEntities>) -> usize {
        let index = self.files.len();
        self.files.push(entities);
        for path in paths {
            self.by_path.entry(path).or_default().push(index);
        }
        index
    }

    /// Looks for the entity that `reference`, in the file with index `from`, means.
    /// Nothing is reported about a file whose entities could not be read.
    pub fn resolve(&self, reference: &Reference, from: usize) -> Result<(), Unresolved> {
        let (file, place, local, hash) = match reference {
            Reference::Local(local) => (from, "this file", Some(local), None),
            Reference::Id(id) => match self.by_path.get(&id.path).map(Vec::as_slice) {
                None => {
                    let message = format!("there is no file `{}` in the tree", id.path);
                    return Err(Unresolved::NotFound(message));
                }
                Some(&[file]) => (file, &*id.path, id.local.as_ref(), id.hash.as_ref()),
                Some(_) => {
                    let message = format!("`{}` matches more than one file", id.path);
                    return Err(Unresolved::NotFound(message));
                }
            },
        };
        let (Some(entities), Some(local)) = (&self.files[file], local) else {
            return Ok(());
        };
        let Some(hashes) = entities.get(local) else {
            let message = format!("`{local}` is not defined in {place}");
            return Err(Unresolved::NotFound(message));
        };
        if let Some(hash) = hash
            && hash != hashes.like(hash)
        {
            let current = hashes.like(hash);
            let message = format!("the ID is stale: the hash of `{local}` is now `{current}`");
            return Err(Unresolved::Stale(message));
        }
        Ok(())
    }
}
/// Checks a `pdd.term` with an `id` and no `ref`. The error says what is wrong.
pub fn check_definition(term: &Component) -> Result<(), &'static str> {
    if !term.attribute("id").is_some_and(is_kebab_case) {
        return Err("the id of a pdd.term must be kebab-case");
    }
    if term
        .attribute("definition")
        .is_none_or(|definition| definition.trim().is_empty())
    {
        return Err("a pdd.term with an id must have a definition, in quotes");
    }
    if !term.has_content {
        return Err("a pdd.term with an id must have the term's wording inside it");
    }
    Ok(())
}
