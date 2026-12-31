//! IDs of entities. The format is specified in `bootstrap/specification/ids/`.

/// What can stand for the ULID in an ID's path.
pub const ULID_PLACEHOLDER: &str = "<ulid>";

const SHA256_LEN: usize = 64;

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
    pub sha256: Option<String>,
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
        Id::parse(text).map(Reference::Id)
    }
}

impl Id {
    fn parse(text: &str) -> Result<Id, String> {
        let (entity_type, rest) = text
            .strip_prefix("pdd:")
            .and_then(|rest| rest.split_once(':'))
            .ok_or("it does not start with `pdd:<entity-type>:` or `#`")?;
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

        let (path, sha256) = match rest.split_once('?') {
            Some((path, hash)) => (path, Some(sha256(hash)?)),
            None => (rest, None),
        };
        if path.split('/').any(|name| matches!(name, "" | "." | "..")) {
            return Err(format!("`{path}` is not a path from the root node"));
        }
        Ok(Id {
            entity_type,
            path: path.to_string(),
            sha256,
            local,
        })
    }
}

fn local_identifier(text: &str) -> Result<String, String> {
    if is_kebab_case(text) {
        Ok(text.to_string())
    } else {
        Err(format!("the local identifier `{text}` is not kebab-case"))
    }
}

fn sha256(text: &str) -> Result<String, String> {
    text.strip_prefix("sha256=")
        .filter(|hash| {
            hash.len() == SHA256_LEN && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .map(str::to_string)
        .ok_or_else(|| "the hash is not `sha256=` and 64 lowercase hex digits".to_string())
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

    const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn id(entity_type: EntityType, path: &str, sha256: Option<&str>, local: Option<&str>) -> Id {
        Id {
            entity_type,
            path: path.to_string(),
            sha256: sha256.map(str::to_string),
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
                format!("pdd:detail:a/b/<ulid>-c.mdx?sha256={HASH}"),
                id(Detail, "a/b/<ulid>-c.mdx", Some(HASH), None),
            ),
            (
                format!("pdd:term:a.mdx?sha256={HASH}#root-node"),
                id(Term, "a.mdx", Some(HASH), Some("root-node")),
            ),
        ] {
            assert_eq!(Reference::parse(&text), Ok(Reference::Id(expected)));
        }
        assert_eq!(
            Reference::parse("#root-node"),
            Ok(Reference::Local("root-node".to_string()))
        );
    }

    #[test]
    fn rejects_invalid_references() {
        let upper = HASH.to_uppercase();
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
            &format!("pdd:term:a.mdx?sha256={upper}#a"),
            &format!("pdd:term:a.mdx?sha1={HASH}#a"),
            &format!("pdd:term:a.mdx?sha256={HASH}&sha256={HASH}#a"),
            &format!("pdd:term:a.mdx#a?sha256={HASH}"),
        ] {
            assert!(Reference::parse(text).is_err(), "{text}");
        }
    }
}
