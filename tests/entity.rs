//! Looks up entities with `pdd entity`.

mod common;

use common::{Run, Workspace};
use serde_json::{Value, json};

const DETAIL: &str = "pdd/pay/01ARZ3NDEKTSV4RRFFQ69G5FAV-refunds.mdx";
const DETAIL_PATH: &str = "pay/01ARZ3NDEKTSV4RRFFQ69G5FAV-refunds.mdx";
const TERM: &str =
    r#"<pdd.term id="refund" definition="Money returned to a customer.">refund</pdd.term>"#;
const PROMISE: &str = "Pay people back.\n";

// From xxHash's C code and `sha256sum`.
const DETAIL_XXH3: &str = "bryQy4QioyM";
const TERM_XXH3: &str = "RNCswErHbGA";
const TERM_SHA256: &str = "3202077ebf8c1612f32189b34e1dc9e1671c6b185011809bde967d5adfcc04ef";
const PROMISE_XXH3: &str = "nYRVOxTA8T0";

fn detail() -> String {
    format!("A {TERM} is final.\n")
}

fn workspace(test: &str, more: &[(&str, &str)]) -> Workspace {
    let detail = detail();
    let mut files = vec![
        ("pdd/promise.mdx", PROMISE),
        ("pdd/pay/direction.mdx", PROMISE),
        (DETAIL, &*detail),
    ];
    files.extend(more);
    Workspace::new(&format!("entity-{test}"), &files)
}

/// Checks that there is one line of output and nothing else, and returns it.
#[track_caller]
fn object(run: &Run, status: i32) -> Value {
    assert_eq!(run.status, Some(status), "{run:?}");
    assert_eq!(run.stderr, "");
    assert_eq!(run.stdout.matches('\n').count(), 1);
    serde_json::from_str(&run.stdout).unwrap()
}

#[track_caller]
fn assert_error(run: &Run, message: &str) {
    assert_eq!(run.status, Some(2), "{run:?}");
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, format!("pdd entity: {message}\n"));
}

#[test]
fn finds_a_term() {
    let workspace = workspace("term", &[]);
    let id = format!("pdd:term:{DETAIL_PATH}?xxh3-64={TERM_XXH3}#refund");
    let run = workspace.pdd("", &["entity", &format!("pdd:term:{DETAIL_PATH}#refund")]);
    assert_eq!(
        object(&run, 0),
        json!({
            "id": id,
            "type": "term",
            "path": DETAIL_PATH,
            "localId": "refund",
            "definition": "Money returned to a customer.",
            "source": TERM,
            "hash": {"algorithm": "xxh3-64", "value": TERM_XXH3},
        })
    );
    // The returned ID leads to the same object.
    let again = workspace.pdd("", &["entity", &id]);
    assert_eq!(again.stdout, run.stdout);
    object(&again, 0);
}

#[test]
fn finds_whole_files() {
    let workspace = workspace("files", &[]);
    let detail = detail();
    for (kind, path, source, hash) in [
        ("promise", "promise.mdx", PROMISE, PROMISE_XXH3),
        ("direction", "pay/direction.mdx", PROMISE, PROMISE_XXH3),
        ("detail", DETAIL_PATH, &*detail, DETAIL_XXH3),
    ] {
        let id = format!("pdd:{kind}:{path}");
        assert_eq!(
            object(&workspace.pdd("", &["entity", &id]), 0),
            json!({
                "id": format!("{id}?xxh3-64={hash}"),
                "type": kind,
                "path": path,
                "source": source,
                "hash": {"algorithm": "xxh3-64", "value": hash},
            })
        );
    }
}

#[test]
fn accepts_the_ulid_placeholder() {
    let workspace = workspace("placeholder", &[]);
    let run = workspace.pdd("", &["entity", "pdd:term:pay/<ulid>-refunds.mdx#refund"]);
    let entity = object(&run, 0);
    assert_eq!(
        entity["id"],
        format!("pdd:term:pay/<ulid>-refunds.mdx?xxh3-64={TERM_XXH3}#refund")
    );
    assert_eq!(entity["path"], DETAIL_PATH);
}

#[test]
fn reports_changes() {
    let workspace = workspace("changes", &[]);
    let id = |hash: &str| format!("pdd:term:pay/<ulid>-refunds.mdx?{hash}#refund");
    for (algorithm, current, old) in [
        ("xxh3-64", TERM_XXH3, "LQaABTjTlMI"),
        ("sha256", TERM_SHA256, &*"0".repeat(64)),
    ] {
        let current_id = id(&format!("{algorithm}={current}"));
        let mut expected = object(&workspace.pdd("", &["entity", &current_id]), 0);
        assert_eq!(expected["id"], *current_id);
        assert_eq!(
            expected["hash"],
            json!({"algorithm": algorithm, "value": current})
        );
        assert_eq!(expected.get("_changed"), None);

        let old_id = id(&format!("{algorithm}={old}"));
        expected["_changed"] = true.into();
        assert_eq!(
            object(&workspace.pdd("", &["entity", &old_id]), 1),
            expected
        );
    }
}

#[test]
fn hashes_exact_bytes() {
    // A byte order mark, Windows line endings and accents.
    let term = "<pdd.term\r\n  id=\"a\"\r\n  definition=\"é\">ü</pdd.term>";
    let text = format!("\u{feff}É {term}\r\n");
    let workspace = workspace(
        "bytes",
        &[("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAW-odd.mdx", &text)],
    );
    let term_entity = object(
        &workspace.pdd("", &["entity", "pdd:term:<ulid>-odd.mdx#a"]),
        0,
    );
    assert_eq!(term_entity["source"], term);
    assert_eq!(term_entity["definition"], "é");
    let detail_entity = object(
        &workspace.pdd("", &["entity", "pdd:detail:<ulid>-odd.mdx"]),
        0,
    );
    assert_eq!(detail_entity["source"], *text);
}

#[test]
fn rejects_invalid_ids() {
    let workspace = workspace("invalid", &[]);
    for (id, message) in [
        ("#refund", "it does not start with `pdd:<entity-type>:`"),
        ("refund", "it does not start with `pdd:<entity-type>:`"),
        ("pdd:node:pay", "unknown entity type `node`"),
        (
            "pdd:promise:../promise.mdx",
            "`../promise.mdx` is not a path from the root node",
        ),
        (
            "pdd:promise:/promise.mdx",
            "`/promise.mdx` is not a path from the root node",
        ),
        (
            "pdd:promise:promise.mdx?md5=abc",
            "unknown hash algorithm `md5`",
        ),
    ] {
        assert_error(
            &workspace.pdd("", &["entity", id]),
            &format!("invalid ID: {message}"),
        );
    }
}

#[test]
fn does_not_guess() {
    let workspace = workspace(
        "guess",
        &[
            ("pdd/twice/01ARZ3NDEKTSV4RRFFQ69G5FAV-a.mdx", "x"),
            ("pdd/twice/01ARZ3NDEKTSV4RRFFQ69G5FAW-a.mdx", "x"),
            (
                "pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-bad.mdx",
                "<pdd.term id=\"two\" definition=\"x\">a</pdd.term>\n\
                 <pdd.term id=\"two\" definition=\"y\">b</pdd.term>\n\
                 <pdd.term id=\"bare\">c</pdd.term>\n",
            ),
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-broken.mdx", "a\n\n<b>"),
            ("pdd/direction.mdx", TERM),
            ("pdd/notes.mdx", "x"),
        ],
    );
    for (id, message) in [
        (
            "pdd:promise:pay/promise.mdx",
            "there is no file `pay/promise.mdx` in the tree",
        ),
        (
            "pdd:promise:no/promise.mdx",
            "there is no file `no/promise.mdx` in the tree",
        ),
        ("pdd:promise:pay", "there is no file `pay` in the tree"),
        (
            "pdd:promise:Promise.mdx",
            "there is no file `Promise.mdx` in the tree",
        ),
        (
            "pdd:detail:twice/<ulid>-a.mdx",
            "`twice/<ulid>-a.mdx` matches more than one file",
        ),
        ("pdd:detail:promise.mdx", "`promise.mdx` is not a detail"),
        (
            "pdd:promise:direction.mdx",
            "`direction.mdx` is not a promise",
        ),
        ("pdd:detail:notes.mdx", "`notes.mdx` is not a detail"),
        (
            "pdd:term:direction.mdx#refund",
            "`direction.mdx` is not a detail",
        ),
        (
            "pdd:term:pay/01ARZ3NDEKTSV4RRFFQ69G5FAV-refunds.mdx#other",
            "`other` is not defined in `pay/01ARZ3NDEKTSV4RRFFQ69G5FAV-refunds.mdx`",
        ),
        (
            "pdd:term:<ulid>-bad.mdx#two",
            "`two` is defined more than once in `01ARZ3NDEKTSV4RRFFQ69G5FAV-bad.mdx`",
        ),
        (
            "pdd:term:<ulid>-bad.mdx#bare",
            "`01ARZ3NDEKTSV4RRFFQ69G5FAV-bad.mdx:3`: a pdd.term with an id must have a \
             definition, in quotes",
        ),
    ] {
        assert_error(&workspace.pdd("", &["entity", id]), message);
    }
    let run = workspace.pdd("", &["entity", "pdd:term:<ulid>-broken.mdx#a"]);
    assert_eq!(run.status, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("-broken.mdx:3"), "{run:?}");
    assert!(run.stderr.contains("is not valid MDX"), "{run:?}");
}

#[test]
fn ignored_files_are_not_in_the_tree() {
    let workspace = workspace(
        "ignored",
        &[
            (".pddignore", "/pdd/old/\n"),
            ("pdd/.pddignore", "draft.mdx\n*-draft.mdx\n"),
            ("pdd/old/promise.mdx", "x"),
            ("pdd/pay/01ARZ3NDEKTSV4RRFFQ69G5FAW-draft.mdx", "x"),
        ],
    );
    for path in ["old/promise.mdx", "pay/<ulid>-draft.mdx"] {
        let kind = if path.starts_with("old") {
            "promise"
        } else {
            "detail"
        };
        assert_error(
            &workspace.pdd("", &["entity", &format!("pdd:{kind}:{path}")]),
            &format!("there is no file `{path}` in the tree"),
        );
    }
}

#[cfg(unix)]
#[test]
fn does_not_follow_symlinks() {
    use std::os::unix::fs::symlink;
    let workspace = workspace("symlinks", &[("outside/promise.mdx", "secret")]);
    symlink("../outside", workspace.path("pdd/linked")).unwrap();
    symlink(
        "../../outside/promise.mdx",
        workspace.path("pdd/pay/promise.mdx"),
    )
    .unwrap();
    for path in ["linked/promise.mdx", "pay/promise.mdx"] {
        assert_error(
            &workspace.pdd("", &["entity", &format!("pdd:promise:{path}")]),
            &format!("there is no file `{path}` in the tree"),
        );
    }
}

#[test]
fn works_while_other_files_are_broken() {
    let workspace = workspace(
        "broken",
        &[
            ("pdd/direction.mdx", "<a"),
            ("pdd/other/.pddignore", "[\n"),
            ("pdd/pay/notes.txt", "x"),
        ],
    );
    object(
        &workspace.pdd("", &["entity", "pdd:promise:promise.mdx"]),
        0,
    );
    object(
        &workspace.pdd("", &["entity", "pdd:term:pay/<ulid>-refunds.mdx#refund"]),
        0,
    );
}

#[test]
fn unreadable_text_is_an_error() {
    let workspace = workspace("binary", &[]);
    std::fs::write(workspace.path("pdd/direction.mdx"), b"\xff").unwrap();
    assert_error(
        &workspace.pdd("", &["entity", "pdd:direction:direction.mdx"]),
        "`direction.mdx` is not UTF-8 text",
    );
}

#[test]
fn uses_the_config_file() {
    let workspace = workspace("config", &[("pdd.pkl", "baseDirectory = \"pdd\"\n")]);
    let id = "pdd:promise:promise.mdx";
    for args in [
        ["entity", "--config", "../pdd.pkl", id],
        ["entity", id, "--config", "../pdd.pkl"],
    ] {
        object(&workspace.pdd("pdd", &args), 0);
    }
}

#[test]
fn rejects_invalid_arguments() {
    let workspace = workspace("arguments", &[]);
    let id = "pdd:promise:promise.mdx";
    for args in [
        &["entity"][..],
        &["entity", id, id],
        &["entity", id, "--config"],
        &["entity", id, "--jsonl"],
    ] {
        let run = workspace.pdd("", args);
        assert_eq!(run.status, Some(2), "{args:?}");
        assert_eq!(run.stdout, "");
        assert!(run.stderr.starts_with("Usage: pdd lint"), "{run:?}");
    }
}

#[test]
fn hostile_files_are_errors() {
    let large = "a\n\n".repeat(400_000);
    let nested = format!(
        "{}x{}",
        "<pdd.term id=\"a\" definition=\"x\">".repeat(20_000),
        "</pdd.term>".repeat(20_000)
    );
    for (name, text, message) in [
        ("large", &large, "it is larger than 1 MiB"),
        ("nested", &nested, "it took longer than 2 seconds"),
    ] {
        let workspace = workspace(name, &[("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-a.mdx", text)]);
        assert_error(
            &workspace.pdd("", &["entity", "pdd:term:<ulid>-a.mdx#a"]),
            &format!("cannot check pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-a.mdx: {message}"),
        );
    }
}
