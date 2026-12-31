//! Lint's rules and their levels.

use std::fmt;
use std::str::FromStr;

/// The rules, as listed in the `rule-ids` detail in `bootstrap/cli/lint/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    RootPromise,
    NodeHasContent,
    NodeKebabCase,
    NodeFilesOnly,
    NoSymlinks,
    DetailUlid,
    DetailSlug,
    DetailUlidUnique,
    DetailSlugUnique,
    MdxValid,
    ComponentKnown,
    TermValid,
    TermDefinedInDetail,
    LocalIdUnique,
    RefValid,
    RefFound,
    RefCurrent,
}

impl Rule {
    pub const ALL: [Rule; 17] = [
        Rule::RootPromise,
        Rule::NodeHasContent,
        Rule::NodeKebabCase,
        Rule::NodeFilesOnly,
        Rule::NoSymlinks,
        Rule::DetailUlid,
        Rule::DetailSlug,
        Rule::DetailUlidUnique,
        Rule::DetailSlugUnique,
        Rule::MdxValid,
        Rule::ComponentKnown,
        Rule::TermValid,
        Rule::TermDefinedInDetail,
        Rule::LocalIdUnique,
        Rule::RefValid,
        Rule::RefFound,
        Rule::RefCurrent,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Rule::RootPromise => "root-promise",
            Rule::NodeHasContent => "node-has-content",
            Rule::NodeKebabCase => "node-kebab-case",
            Rule::NodeFilesOnly => "node-files-only",
            Rule::NoSymlinks => "no-symlinks",
            Rule::DetailUlid => "detail-ulid",
            Rule::DetailSlug => "detail-slug",
            Rule::DetailUlidUnique => "detail-ulid-unique",
            Rule::DetailSlugUnique => "detail-slug-unique",
            Rule::MdxValid => "mdx-valid",
            Rule::ComponentKnown => "component-known",
            Rule::TermValid => "term-valid",
            Rule::TermDefinedInDetail => "term-defined-in-detail",
            Rule::LocalIdUnique => "local-id-unique",
            Rule::RefValid => "ref-valid",
            Rule::RefFound => "ref-found",
            Rule::RefCurrent => "ref-current",
        }
    }
}

/// How severe a violation of a rule is, from least to most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    const ALL: [Level; 4] = [Level::Debug, Level::Info, Level::Warn, Level::Error];

    fn name(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Level {
    type Err = ();

    fn from_str(name: &str) -> Result<Self, ()> {
        Level::ALL
            .into_iter()
            .find(|level| level.name() == name)
            .ok_or(())
    }
}

/// The level of each rule. `None` is `off`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleLevels([Option<Level>; Rule::ALL.len()]);

impl Default for RuleLevels {
    /// Every rule is an error.
    fn default() -> Self {
        RuleLevels([Some(Level::Error); Rule::ALL.len()])
    }
}

impl RuleLevels {
    pub fn get(&self, rule: Rule) -> Option<Level> {
        self.0[rule as usize]
    }

    /// Sets the level of every rule whose id matches `pattern`, and returns
    /// whether there were any.
    pub fn set(&mut self, pattern: &str, level: Option<Level>) -> bool {
        let mut matched = false;
        for rule in Rule::ALL {
            if glob_matches(pattern, rule.id()) {
                self.0[rule as usize] = level;
                matched = true;
            }
        }
        matched
    }
}

/// Whether all of `text` matches `pattern`, where `*` matches any number of
/// characters.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let Some((prefix, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut text) = text.strip_prefix(prefix) else {
        return false;
    };
    let (middle, suffix) = rest.rsplit_once('*').unwrap_or(("", rest));
    for part in middle.split('*') {
        match text.find(part) {
            Some(start) => text = &text[start + part.len()..],
            None => return false,
        }
    }
    text.ends_with(suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_indexed_in_order() {
        for (index, rule) in Rule::ALL.into_iter().enumerate() {
            assert_eq!(rule as usize, index);
        }
    }

    #[test]
    fn levels_are_ordered_by_severity() {
        assert!(Level::ALL.is_sorted());
        assert!(Level::Error > Level::Warn && Level::Warn > Level::Info);
        assert_eq!("warn".parse(), Ok(Level::Warn));
        assert_eq!("off".parse::<Level>(), Err(()));
    }

    #[test]
    fn globs_match_whole_ids() {
        for pattern in [
            "*",
            "**",
            "detail-slug",
            "detail-*",
            "*-slug",
            "d*g",
            "*tail*",
            "*l*l*",
            "detail-slug*",
        ] {
            assert!(glob_matches(pattern, "detail-slug"), "{pattern}");
        }
        for pattern in [
            "",
            "detail",
            "slug",
            "detail-",
            "*-ulid",
            "node-*",
            "*l*l*l*",
            "Detail-*",
            // The prefix and suffix must not overlap.
            "detail-slug*slug",
            "detail-s*slug",
        ] {
            assert!(!glob_matches(pattern, "detail-slug"), "{pattern}");
        }
    }
}
