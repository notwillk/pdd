//! Runs `pdd lint` on trees on disk.

mod common;

use common::Workspace;

#[test]
fn valid_tree_passes() {
    let workspace = Workspace::new(
        "valid",
        &[
            ("pdd/promise.mdx", ""),
            ("pdd/direction.mdx", ""),
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-a-decision.mdx", ""),
            ("pdd/child/direction.mdx", ""),
            (
                "pdd/child/grandchild/01ARZ3NDEKTSV4RRFFQ69G5FAV-a-decision.mdx",
                "",
            ),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(0));
    assert_eq!(run.stdout, "pdd: no violations\n");
}

#[test]
fn reports_every_violation() {
    let workspace = Workspace::new(
        "violations",
        &[
            ("pdd/direction.mdx", ""),
            ("pdd/promise.md", ""),
            ("pdd/empty/", ""),
            ("pdd/group/child/promise.mdx", ""),
            ("pdd/named/notes.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "\
pdd: the root node has no promise.mdx [required-files]
pdd/promise.md: not a promise, direction or decision (.mdx) file [only-node-files]
pdd/empty: the node has no promise, direction or decision [required-files]
pdd/group: the node has no promise, direction or decision [required-files]
pdd/named: the node has no promise, direction or decision [required-files]
pdd/named/notes.mdx: a decision filename must start with an uppercase ULID [decision-filenames]
"
    );
}

#[cfg(unix)]
#[test]
fn symlinks_are_violations_and_not_followed() {
    let workspace = Workspace::new("symlinks", &[("pdd/promise.mdx", "")]);
    std::os::unix::fs::symlink(".", workspace.path("pdd/loop")).unwrap();
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "pdd/loop: not a regular file or directory [only-node-files]\n"
    );
}

#[test]
fn tree_that_is_a_file_is_an_error() {
    let workspace = Workspace::new("file", &[("pdd", "")]);
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("cannot read pdd"), "{run:?}");
}

#[test]
fn bad_arguments_are_errors() {
    let workspace = Workspace::new("arguments", &[("pdd/promise.mdx", "")]);
    for args in [
        &[][..],
        &["unknown"],
        &["lint", "pdd"],
        &["lint", "--unknown"],
        &["lint", "--config"],
        &["lint", "--config", "a", "b"],
    ] {
        assert_eq!(workspace.pdd("", args).status, Some(2), "{args:?}");
    }
    assert_eq!(workspace.pdd("", &["--help"]).status, Some(0));
}
