//! Runs `pdd lint` on trees on disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DECISION: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV-a-decision.mdx";

/// Creates an empty directory for one test and fills it with empty files. A path
/// ending in `/` creates a directory.
fn workspace(test: &str, paths: &[&str]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    for path in paths {
        let full = dir.join(path);
        if path.ends_with('/') {
            fs::create_dir_all(full).unwrap();
        } else {
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, "").unwrap();
        }
    }
    dir
}

fn pdd(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pdd"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn valid_tree_at_default_path_passes() {
    let dir = workspace(
        "valid",
        &[
            "pdd/promise.mdx",
            "pdd/direction.mdx",
            &format!("pdd/{DECISION}"),
            "pdd/child/direction.mdx",
            &format!("pdd/child/grandchild/{DECISION}"),
        ],
    );
    let output = pdd(&dir, &["lint"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "pdd: no violations\n");
}

#[test]
fn reports_every_violation() {
    let dir = workspace(
        "violations",
        &[
            "tree/direction.mdx",
            "tree/promise.md",
            "tree/empty/",
            "tree/group/child/promise.mdx",
            "tree/named/notes.mdx",
        ],
    );
    let output = pdd(&dir, &["lint", "tree"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout(&output),
        "\
tree: the root node has no promise.mdx [required-files]
tree/promise.md: not a promise, direction or decision (.mdx) file [only-node-files]
tree/empty: the node has no promise, direction or decision [required-files]
tree/group: the node has no promise, direction or decision [required-files]
tree/named: the node has no promise, direction or decision [required-files]
tree/named/notes.mdx: a decision filename must start with an uppercase ULID [decision-filenames]
"
    );
}

#[cfg(unix)]
#[test]
fn symlinks_are_violations_and_not_followed() {
    let dir = workspace("symlinks", &["pdd/promise.mdx"]);
    std::os::unix::fs::symlink(".", dir.join("pdd/loop")).unwrap();
    let output = pdd(&dir, &["lint"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout(&output),
        "pdd/loop: not a regular file or directory [only-node-files]\n"
    );
}

#[test]
fn unreadable_root_is_an_error() {
    let dir = workspace("missing", &["file"]);
    for args in [&["lint"][..], &["lint", "file"]] {
        let output = pdd(&dir, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stdout(&output).is_empty(), "{args:?}");
        assert!(!output.stderr.is_empty(), "{args:?}");
    }
}

#[test]
fn bad_arguments_are_errors() {
    let dir = workspace("arguments", &["pdd/promise.mdx"]);
    for args in [
        &[][..],
        &["unknown"],
        &["lint", "--unknown"],
        &["lint", "pdd", "extra"],
    ] {
        assert_eq!(pdd(&dir, args).status.code(), Some(2), "{args:?}");
    }
    assert_eq!(pdd(&dir, &["--help"]).status.code(), Some(0));
}
