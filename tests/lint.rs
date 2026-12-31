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
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-a-detail.mdx", ""),
            ("pdd/child/direction.mdx", ""),
            (
                "pdd/child/grand-child/01BX5ZZKBKACTAV9WEVGEMMVRZ-a-detail.mdx",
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
            ("pdd/named/01ARZ3NDEKTSV4RRFFQ69G5FAV.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "\
pdd: error: the root node has no promise.mdx [root-promise]
pdd/promise.md: error: not a promise, direction or detail (.mdx) file [node-files-only]
pdd/empty: error: the node has no promise, direction or detail [node-has-content]
pdd/group: error: the node has no promise, direction or detail [node-has-content]
pdd/named: error: the node has no promise, direction or detail [node-has-content]
pdd/named/01ARZ3NDEKTSV4RRFFQ69G5FAV.mdx: error: the ULID must be followed by a hyphen and a kebab-case slug [detail-slug]
pdd/named/notes.mdx: error: a detail filename must start with an uppercase ULID [detail-ulid]
"
    );
}

#[test]
fn ulids_are_unique_across_the_tree() {
    let workspace = Workspace::new(
        "unique",
        &[
            ("pdd/promise.mdx", ""),
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx", ""),
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-two.mdx", ""),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVRZ-other.mdx", ""),
            ("pdd/child/01ARZ3NDEKTSV4RRFFQ69G5FAV_three.mdx", ""),
            ("pdd/child/promise.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "\
pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-two.mdx: error: the same ULID as pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx [detail-ulid-unique]
pdd/child/01ARZ3NDEKTSV4RRFFQ69G5FAV_three.mdx: error: the ULID must be followed by a hyphen and a kebab-case slug [detail-slug]
pdd/child/01ARZ3NDEKTSV4RRFFQ69G5FAV_three.mdx: error: the same ULID as pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx [detail-ulid-unique]
"
    );
}

#[test]
fn slugs_are_unique_in_a_node() {
    let workspace = Workspace::new(
        "slugs",
        &[
            (".pdd.pkl", "rules { [\"detail-ulid\"] = \"off\" }"),
            ("pdd/.pddignore", "*S2-same.mdx"),
            ("pdd/promise.mdx", ""),
            ("pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-same.mdx", ""),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVRZ-same.mdx", ""),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVS0-same-too.mdx", ""),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVS1-same.mdx", ""),
            // Ignored, and not a detail.
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVS2-same.mdx", ""),
            ("pdd/same.mdx", ""),
            // Another node.
            ("pdd/child/01BX5ZZKBKACTAV9WEVGEMMVS3-same.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "\
pdd/01BX5ZZKBKACTAV9WEVGEMMVRZ-same.mdx: error: the same slug as pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-same.mdx [detail-slug-unique]
pdd/01BX5ZZKBKACTAV9WEVGEMMVS1-same.mdx: error: the same slug as pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-same.mdx [detail-slug-unique]
"
    );
}

#[test]
fn directories_below_the_root_are_kebab_case() {
    let workspace = Workspace::new(
        "directories",
        &[
            (".pdd.pkl", "baseDirectory = \"My Tree\""),
            ("My Tree/promise.mdx", ""),
            ("My Tree/.hidden/promise.mdx", ""),
            ("My Tree/Bad_Name/notes.mdx", ""),
            ("My Tree/good-name-2/promise.mdx", ""),
            ("My Tree/two--hyphens/promise.mdx", ""),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "\
My Tree/.hidden: error: the directory name is not kebab-case [node-kebab-case]
My Tree/Bad_Name: error: the directory name is not kebab-case [node-kebab-case]
My Tree/Bad_Name: error: the node has no promise, direction or detail [node-has-content]
My Tree/Bad_Name/notes.mdx: error: a detail filename must start with an uppercase ULID [detail-ulid]
My Tree/two--hyphens: error: the directory name is not kebab-case [node-kebab-case]
"
    );
}

#[cfg(unix)]
#[test]
fn symlinks_are_violations_and_not_followed() {
    let detail = "01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx";
    let workspace = Workspace::new(
        "symlinks",
        &[("pdd/promise.mdx", ""), (&format!("pdd/{detail}"), "")],
    );
    std::os::unix::fs::symlink(".", workspace.path("pdd/loop")).unwrap();
    // Not a detail, so its ULID is not a duplicate.
    let link = "pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-two.mdx";
    std::os::unix::fs::symlink(detail, workspace.path(link)).unwrap();
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1));
    assert_eq!(
        run.stdout,
        "\
pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-two.mdx: error: a symlink [no-symlinks]
pdd/loop: error: a symlink [no-symlinks]
"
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
        &["lint", "--level"],
        &["lint", "--level", "off"],
        &["lint", "--level", "WARN"],
        &["lint", "--level", "warn", "--level", "info"],
    ] {
        assert_eq!(workspace.pdd("", args).status, Some(2), "{args:?}");
    }
    assert_eq!(workspace.pdd("", &["--help"]).status, Some(0));
}
