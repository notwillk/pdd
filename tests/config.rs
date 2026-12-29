//! Finding and evaluating `.pdd.pkl`.

mod common;

use common::Workspace;

const TREE: (&str, &str) = ("docs/tree/promise.mdx", "");
const CONFIG: (&str, &str) = (".pdd.pkl", "baseDirectory = \"docs/tree\"");

/// Runs lint with this config file, expecting an error, and returns the message.
fn config_error(test: &str, config: &str) -> String {
    let workspace = Workspace::new(
        test,
        &[
            ("outside.pkl", "baseDirectory = \"docs/tree\""),
            ("repo/.pdd.pkl", config),
            ("repo/docs/tree/promise.mdx", ""),
            ("repo/pdd/promise.mdx", ""),
        ],
    );
    let run = workspace.pdd("repo", &["lint"]);
    assert_eq!(run.status, Some(2), "{run:?}");
    assert_eq!(run.stdout, "");
    run.stderr
}

#[test]
fn config_is_found_from_its_directory_and_below() {
    let workspace = Workspace::new("search", &[CONFIG, TREE, ("src/deep/", "")]);
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.stdout, "docs/tree: no violations\n", "{run:?}");

    let run = workspace.pdd("src/deep", &["lint"]);
    let tree = workspace.path("docs/tree");
    assert_eq!(run.stdout, format!("{}: no violations\n", tree.display()));
}

#[test]
fn nearest_config_wins() {
    let workspace = Workspace::new(
        "nearest",
        &[
            CONFIG,
            TREE,
            ("inner/.pdd.pkl", ""),
            ("inner/pdd/promise.mdx", ""),
        ],
    );
    let run = workspace.pdd("inner", &["lint"]);
    assert_eq!(run.stdout, "pdd: no violations\n", "{run:?}");
}

#[test]
fn config_option_replaces_the_search() {
    let workspace = Workspace::new(
        "option",
        &[
            (".pdd.pkl", "not valid"),
            ("other/custom.pkl", "baseDirectory = \"tree\""),
            ("other/tree/promise.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint", "--config", "other/custom.pkl"]);
    assert_eq!(run.stdout, "other/tree: no violations\n", "{run:?}");
}

#[test]
fn missing_config_option_file_does_not_fall_back() {
    let workspace = Workspace::new("option-missing", &[("pdd/promise.mdx", "")]);
    let run = workspace.pdd("", &["lint", "--config", "none.pkl"]);
    assert_eq!(run.status, Some(2));
    assert!(run.stderr.contains("none.pkl"), "{run:?}");
}

#[test]
fn config_can_be_split_and_typed() {
    let workspace = Workspace::new(
        "split",
        &[
            (
                ".pdd.pkl",
                "amends \"config/schema.pkl\"\n\
                 import \"config/names.pkl\"\n\
                 import* \"config/parts/*.pkl\" as parts\n\
                 local last = parts[\"config/parts/a.pkl\"].last\n\
                 baseDirectory = names.docs + \"/\" + last",
            ),
            ("config/schema.pkl", "baseDirectory: String = \"pdd\""),
            ("config/names.pkl", "docs = \"docs\""),
            ("config/parts/a.pkl", "last = \"tree\""),
            TREE,
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.stdout, "docs/tree: no violations\n", "{run:?}");
}

#[test]
fn invalid_configs_are_errors() {
    for (test, config, expected) in [
        ("syntax", "baseDirectory = ", "invalid config file"),
        ("typo", "baseDirectry = \"pdd\"", "unknown option"),
        ("type", "baseDirectory = 5", "must be a string"),
        (
            "recursion",
            "function f(n) = f(n + 1)\nbaseDirectory = f(0)",
            "recursion",
        ),
        ("no-tree", "baseDirectory = \"none\"", "cannot read"),
    ] {
        let stderr = config_error(test, config);
        assert!(stderr.contains(expected), "{test}: {stderr}");
    }
}

#[test]
fn endless_config_is_stopped() {
    let sum = "IntSeq(0, 900000).fold(0, (a, b) -> a + 1)";
    let config =
        format!("baseDirectory = IntSeq(0, 900000).fold(0, (a, b) -> a + {sum}).toString()");
    let stderr = config_error("endless", &config);
    assert!(stderr.contains("took longer than"), "{stderr}");
}

#[test]
fn config_cannot_reach_outside_its_directory() {
    for (test, config, expected) in [
        (
            "import-parent",
            "import \"../outside.pkl\"\nbaseDirectory = outside.baseDirectory",
            "outside its directory",
        ),
        (
            "read-file",
            "baseDirectory = read(\"file:/etc/passwd\").text",
            "outside its directory",
        ),
        (
            "glob-parent",
            "import* \"../*.pkl\" as all\nbaseDirectory = all.length.toString()",
            "outside its directory",
        ),
        (
            "environment",
            "baseDirectory = read?(\"env:HOME\") ?? \"pdd\"",
            "environment variables",
        ),
        (
            "all-environment",
            "baseDirectory = read*(\"env:*\").length.toString()",
            "environment variables",
        ),
        (
            "network-import",
            "import \"https://example.com/a.pkl\"\nbaseDirectory = a.x",
            "network",
        ),
        (
            "network-read",
            "baseDirectory = read(\"https://example.com/\").text",
            "network",
        ),
        (
            "package",
            "import \"package://example.com/p@1.0.0#/a.pkl\"\nbaseDirectory = a.x",
            "invalid config file",
        ),
        ("tree-parent", "baseDirectory = \"..\"", "is outside"),
        ("tree-absolute", "baseDirectory = \"/\"", "is outside"),
    ] {
        let stderr = config_error(test, config);
        assert!(stderr.contains(expected), "{test}: {stderr}");
    }
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_lead_outside() {
    use std::os::unix::fs::symlink;

    let workspace = Workspace::new(
        "links",
        &[
            ("outside.pkl", "baseDirectory = \"tree\""),
            ("tree/promise.mdx", ""),
            (
                "import/.pdd.pkl",
                "import \"link.pkl\"\nbaseDirectory = link.baseDirectory",
            ),
            ("config/tree/promise.mdx", ""),
            ("default/", ""),
        ],
    );
    symlink("../outside.pkl", workspace.path("import/link.pkl")).unwrap();
    symlink("../outside.pkl", workspace.path("config/.pdd.pkl")).unwrap();
    symlink("../tree", workspace.path("default/pdd")).unwrap();
    for dir in ["import", "config", "default"] {
        let run = workspace.pdd(dir, &["lint"]);
        assert_eq!(run.status, Some(2), "{dir}: {run:?}");
        assert!(run.stderr.contains("outside"), "{dir}: {run:?}");
    }
}
