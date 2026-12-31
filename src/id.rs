//! IDs of entities. The format is specified in `bootstrap/specification/ids/`.

use std::fmt;

use crate::hash::Hash;

/// What can stand for the ULID in an ID's path.
pub const ULID_PLACEHOLDER: &str = "<ulid>";

/// The value of a `ref`.
#[derive(Debug, PartialEq, Eq)]
pub enum Reference {
    /// `#` and the local identifier of an entity in the same file.
    Local(String),
    Id(Id),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Id {
    pub entity_type: EntityType,
    pub path: String,
    pub hash: Option<Hash>,
    /// Set if the entity is inside a file.
    pub local: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityType {
    Promise,
    Direction,
    Detail,
    Term,
}

impl EntityType {
    fn parse(name: &str) -> Option<EntityType> {
        Some(match name {
            "promise" => EntityType::Promise,
            "direction" => EntityType::Direction,
            "detail" => EntityType::Detail,
            "term" => EntityType::Term,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            EntityType::Promise => "promise",
            EntityType::Direction => "direction",
            EntityType::Detail => "detail",
            EntityType::Term => "term",
        }
    }

    fn is_whole_file(self) -> bool {
        self != EntityType::Term
    }
}

impl Reference {
    /// The error says what is wrong with `text`.
    pub fn parse(text: &str) -> Result<Reference, String> {
        if let Some(local) = text.strip_prefix('#') {
            return Ok(Reference::Local(local_identifier(local)?));
        }
        if split_type(text).is_none() {
            return Err("it does not start with `pdd:<entity-type>:` or `#`".to_string());
        }
        Id::parse(text).map(Reference::Id)
    }
}

impl Id {
    /// The error says what is wrong with `text`.
    pub fn parse(text: &str) -> Result<Id, String> {
        let (entity_type, rest) =
            split_type(text).ok_or("it does not start with `pdd:<entity-type>:`")?;
        let entity_type = EntityType::parse(entity_type)
            .ok_or_else(|| format!("unknown entity type `{entity_type}`"))?;

        let (rest, local) = match rest.split_once('#') {
            Some((rest, local)) => (rest, Some(local_identifier(local)?)),
            None => (rest, None),
        };
        if entity_type.is_whole_file() && local.is_some() {
            return Err("a whole file has no local identifier".to_string());
        }
        if !entity_type.is_whole_file() && local.is_none() {
            return Err("it has no local identifier".to_string());
        }

        let (path, hash) = match rest.split_once('?') {
            Some((path, hash)) => (path, Some(Hash::parse(hash)?)),
            None => (rest, None),
        };
        if path.split('/').any(|name| matches!(name, "" | "." | "..")) {
            return Err(format!("`{path}` is not a path from the root node"));
        }
        Ok(Id {
            entity_type,
            path: path.to_string(),
            hash,
            local,
        })
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "pdd:{}:{}", self.entity_type.name(), self.path)?;
        if let Some(hash) = &self.hash {
            write!(f, "?{hash}")?;
        }
        if let Some(local) = &self.local {
            write!(f, "#{local}")?;
        }
        Ok(())
    }
}

/// Splits an ID into its entity type and what follows.
fn split_type(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("pdd:")?.split_once(':')
}

fn local_identifier(text: &str) -> Result<String, String> {
    if is_kebab_case(text) {
        Ok(text.to_string())
    } else {
        Err(format!("the local identifier `{text}` is not kebab-case"))
    }
}

/// Lowercase letters and digits, in words separated by single hyphens.
pub fn is_kebab_case(s: &str) -> bool {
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

    const HASH: &str = "xxh3-64=LQaABTjTlMI";

    fn id(entity_type: EntityType, path: &str, hash: Option<&str>, local: Option<&str>) -> Id {
        Id {
            entity_type,
            path: path.to_string(),
            hash: hash.map(|hash| Hash::parse(hash).unwrap()),
            local: local.map(str::to_string),
        }
    }

    #[test]
    fn parses_valid_references() {
        use EntityType::{Detail, Direction, Promise, Term};
        for (text, expected) in [
            (
                "pdd:promise:promise.mdx".to_string(),
                id(Promise, "promise.mdx", None, None),
            ),
            (
                "pdd:direction:cli/direction.mdx".to_string(),
                id(Direction, "cli/direction.mdx", None, None),
            ),
            (
                format!("pdd:detail:a/b/<ulid>-c.mdx?{HASH}"),
                id(Detail, "a/b/<ulid>-c.mdx", Some(HASH), None),
            ),
            (
                format!("pdd:term:a.mdx?{HASH}#root-node"),
                id(Term, "a.mdx", Some(HASH), Some("root-node")),
            ),
        ] {
            assert_eq!(expected.to_string(), text);
            assert_eq!(Reference::parse(&text), Ok(Reference::Id(expected)));
        }
        assert_eq!(
            Reference::parse("#root-node"),
            Ok(Reference::Local("root-node".to_string()))
        );
    }

    #[test]
    fn rejects_invalid_references() {
        for text in [
            "",
            "#",
            "#Root",
            "##a",
            "node",
            "a.mdx#a",
            "PDD:term:a.mdx#a",
            "pdd:term",
            "pdd:Term:a.mdx#a",
            "pdd:node:a.mdx#a",
            "pdd:term:a.mdx",
            "pdd:term:a.mdx#",
            "pdd:term:#a",
            "pdd:term:/a.mdx#a",
            "pdd:term:../a.mdx#a",
            "pdd:term:a//b.mdx#a",
            "pdd:term:a.mdx#a ",
            "pdd:detail:a.mdx#a",
            "pdd:term:a.mdx?#a",
            "pdd:term:a.mdx?sha256=abc123#a",
            &format!("pdd:term:a.mdx?{HASH}&{HASH}#a"),
            &format!("pdd:term:a.mdx#a?{HASH}"),
        ] {
            assert!(Reference::parse(text).is_err(), "{text}");
        }
    }
}
