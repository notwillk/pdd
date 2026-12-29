//! Rule levels, from the config file and `--level`.

mod common;

use common::{Run, Workspace};

/// Runs lint on a tree that violates three rules, and returns the run and the
/// level and rule of each violation.
fn lint(test: &str, rules: &str, args: &[&str]) -> (Run, Vec<String>) {
    let workspace = Workspace::new(
        test,
        &[
            (".pdd.pkl", rules),
            (
                "base.pkl",
                "rules { [\"*\"] = \"off\"; [\"decision-*\"] = \"warn\" }",
            ),
            ("pdd/promise.mdx", ""),
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV.mdx", ""),
            ("pdd/image.png", ""),
            ("pdd/notes.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &[&["lint"], args].concat());
    let violations = run
        .stdout
        .lines()
        .filter_map(|line| {
            let (_, rest) = line.split_once(": ")?;
            let (level, rest) = rest.split_once(": ")?;
            let (_, rule) = rest.rsplit_once('[')?;
            Some(format!("{level} {}", rule.trim_end_matches(']')))
        })
        .collect();
    (run, violations)
}

#[test]
fn rules_are_errors_by_default() {
    let (run, violations) = lint("default", "", &[]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        violations,
        [
            "error decision-slug",
            "error node-files-only",
            "error decision-ulid"
        ]
    );
}

#[test]
fn only_errors_fail() {
    let (run, violations) = lint("warn", "rules { [\"*\"] = \"warn\" }", &[]);
    assert_eq!(run.status, Some(0), "{run:?}");
    assert_eq!(
        violations,
        [
            "warn decision-slug",
            "warn node-files-only",
            "warn decision-ulid"
        ]
    );
}

#[test]
fn last_match_wins() {
    let (_, violations) = lint(
        "last",
        "rules { [\"node-*\"] = \"off\"; [\"decision-ulid\"] = \"off\"; [\"decision-*\"] = \"warn\" }",
        &[],
    );
    assert_eq!(violations, ["warn decision-slug", "warn decision-ulid"]);

    let (_, violations) = lint(
        "last-reversed",
        "rules { [\"*\"] = \"warn\"; [\"decision-ulid\"] = \"off\" }",
        &[],
    );
    assert_eq!(violations, ["warn decision-slug", "warn node-files-only"]);
}

#[test]
fn entries_added_to_included_rules_come_last() {
    let (_, violations) = lint(
        "included",
        "amends \"base.pkl\"\nrules { [\"*-slug\"] = \"error\" }",
        &[],
    );
    assert_eq!(violations, ["error decision-slug", "warn decision-ulid"]);

    // Changing an included entry keeps its place, so it does not come last.
    let (_, violations) = lint(
        "included-changed",
        "amends \"base.pkl\"\nrules { [\"*\"] = \"error\" }",
        &[],
    );
    assert_eq!(
        violations,
        [
            "warn decision-slug",
            "error node-files-only",
            "warn decision-ulid"
        ]
    );
}

#[test]
fn level_option_chooses_the_rules_to_check() {
    let rules = "rules { [\"node-files-only\"] = \"info\"; [\"decision-ulid\"] = \"debug\"; \
                 [\"decision-slug\"] = \"warn\" }";
    for (level, expected) in [
        (None, &["warn decision-slug"][..]),
        (Some("error"), &[]),
        (Some("warn"), &["warn decision-slug"]),
        (
            Some("info"),
            &["warn decision-slug", "info node-files-only"],
        ),
        (
            Some("debug"),
            &[
                "warn decision-slug",
                "info node-files-only",
                "debug decision-ulid",
            ],
        ),
    ] {
        let args = level.map_or(vec![], |level| vec!["--level", level]);
        let test = format!("level-{}", level.unwrap_or("default"));
        let (run, violations) = lint(&test, rules, &args);
        assert_eq!(run.status, Some(0), "{level:?}");
        assert_eq!(violations, expected, "{level:?}");
    }
}

#[test]
fn invalid_rules_are_errors() {
    for (test, rules, expected) in [
        (
            "no-match",
            "rules { [\"decison-*\"] = \"warn\" }",
            "`decison-*` in `rules` matches no rule",
        ),
        (
            "bad-level",
            "rules { [\"*\"] = \"fatal\" }",
            "the level of `*`",
        ),
        (
            "not-a-level",
            "rules { [\"*\"] = true }",
            "the level of `*`",
        ),
        ("not-a-map", "rules = \"warn\"", "must map rule ids"),
    ] {
        let (run, _) = lint(test, rules, &[]);
        assert_eq!(run.status, Some(2), "{test}: {run:?}");
        assert!(run.stderr.contains(expected), "{test}: {run:?}");
    }
}

#[test]
fn every_rule_can_be_turned_off_alone() {
    let files = [
        ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx", ""),
        ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-two.mdx", ""),
        ("pdd/01BX5ZZKBKACTAV9WEVGEMMVRZ.mdx", ""),
        ("pdd/Bad_Name/direction.mdx", ""),
        ("pdd/empty/", ""),
        ("pdd/image.png", ""),
        ("pdd/notes.mdx", ""),
    ];
    // `no-symlinks` is missing because creating one is not portable.
    let ids = [
        "root-promise",
        "node-has-content",
        "node-kebab-case",
        "node-files-only",
        "decision-ulid",
        "decision-slug",
        "decision-ulid-unique",
    ];
    for off in ids {
        let config = format!("rules {{ [\"{off}\"] = \"off\" }}");
        let mut files = files.to_vec();
        files.push((".pdd.pkl", &config));
        let run = Workspace::new(&format!("off-{off}"), &files).pdd("", &["lint"]);
        for id in ids {
            let reported = run.stdout.contains(&format!("[{id}]"));
            assert_eq!(reported, id != off, "{off} off, {id}: {run:?}");
        }
    }
}
