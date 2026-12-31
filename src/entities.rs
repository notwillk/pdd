//! The entities inside a tree's files, and which one a reference means.

use std::collections::HashMap;

use crate::id::Reference;

/// The hash of each entity in a file, by its local identifier.
pub type FileEntities = HashMap<String, String>;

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
        let (file, place, local, sha256) = match reference {
            Reference::Local(local) => (from, "this file", Some(local), None),
            Reference::Id(id) => match self.by_path.get(&id.path).map(Vec::as_slice) {
                None => {
                    let message = format!("there is no file `{}` in the tree", id.path);
                    return Err(Unresolved::NotFound(message));
                }
                Some(&[file]) => (file, &*id.path, id.local.as_ref(), id.sha256.as_ref()),
                Some(_) => {
                    let message = format!("`{}` matches more than one file", id.path);
                    return Err(Unresolved::NotFound(message));
                }
            },
        };
        let (Some(entities), Some(local)) = (&self.files[file], local) else {
            return Ok(());
        };
        let Some(current) = entities.get(local) else {
            let message = format!("`{local}` is not defined in {place}");
            return Err(Unresolved::NotFound(message));
        };
        if sha256.is_some_and(|sha256| sha256 != current) {
            let message = format!("the ID is stale: `{local}` now has the hash {current}");
            return Err(Unresolved::Stale(message));
        }
        Ok(())
    }
}
