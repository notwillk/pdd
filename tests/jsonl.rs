//! `pdd lint --jsonl`.

mod common;

use common::{Run, Workspace};
use serde_json::{Value, json};

fn objects(run: &Run) -> Vec<Value> {
    run.stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn each_violation_is_an_object() {
    let workspace = Workspace::new(
        "jsonl-objects",
        &[
            (".pdd.pkl", "rules { [\"node-*\"] = \"warn\" }"),
            ("pdd/promise.mdx", ""),
            ("pdd/notes.mdx", ""),
            ("pdd/Bad_Name/promise.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint", "--jsonl"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        r#"{"path":"pdd/notes.mdx","level":"error","rule":"decision-ulid","message":"a decision filename must start with an uppercase ULID"}
{"path":"pdd/Bad_Name","level":"warn","rule":"node-kebab-case","message":"the directory name is not kebab-case"}
"#
    );

    // The same violations as the text report, in the same order.
    let text: String = objects(&run)
        .iter()
        .map(|object| {
            let field = |name: &str| object[name].as_str().unwrap();
            format!(
                "{}: {}: {} [{}]\n",
                field("path"),
                field("level"),
                field("message"),
                field("rule")
            )
        })
        .collect();
    assert_eq!(text, workspace.pdd("", &["lint"]).stdout);
}

#[test]
fn valid_tree_prints_nothing() {
    let workspace = Workspace::new("jsonl-valid", &[("pdd/promise.mdx", "")]);
    let run = workspace.pdd("", &["lint", "--jsonl"]);
    assert_eq!(run.status, Some(0));
    assert_eq!((run.stdout.as_str(), run.stderr.as_str()), ("", ""));
}

#[test]
fn errors_stay_on_standard_error() {
    let workspace = Workspace::new("jsonl-error", &[]);
    let run = workspace.pdd("", &["lint", "--jsonl"]);
    assert_eq!(run.status, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.starts_with("pdd lint: cannot read"), "{run:?}");
}

#[cfg(unix)]
#[test]
fn unusual_filenames_stay_on_one_line() {
    let name = "a \"quoted\"\nname\\.txt";
    let workspace = Workspace::new(
        "jsonl-names",
        &[("pdd/promise.mdx", ""), (&format!("pdd/{name}"), "")],
    );
    let objects = objects(&workspace.pdd("", &["lint", "--jsonl"]));
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0]["path"], json!(format!("pdd/{name}")));
}

#[test]
fn combines_with_other_options_in_any_order() {
    let workspace = Workspace::new(
        "jsonl-options",
        &[
            ("c.pkl", "rules { [\"*\"] = \"info\" }"),
            ("pdd/promise.mdx", ""),
            ("pdd/notes.mdx", ""),
        ],
    );
    for args in [
        ["lint", "--jsonl", "--config", "c.pkl", "--level", "info"],
        ["lint", "--config", "c.pkl", "--jsonl", "--level", "info"],
        ["lint", "--level", "info", "--config", "c.pkl", "--jsonl"],
    ] {
        let run = workspace.pdd("", &args);
        assert_eq!(run.status, Some(0), "{args:?}: {run:?}");
        assert_eq!(objects(&run)[0]["level"], "info", "{args:?}");
    }
    let run = workspace.pdd("", &["lint", "--jsonl", "--jsonl"]);
    assert_eq!(run.status, Some(2));
}
