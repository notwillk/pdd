//! `.pddignore` files.

mod common;

use std::collections::BTreeSet;
use std::process::Command;

use common::{Run, Workspace};

const ONE: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx";
const TWO: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV-two.mdx";

fn assert_clean(run: &Run) {
    assert_eq!(run.status, Some(0), "{run:?}");
    assert!(run.stdout.ends_with(": no violations\n"), "{run:?}");
}

fn assert_error(run: &Run, message: &str) {
    assert_eq!(run.status, Some(2), "{run:?}");
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, format!("pdd lint: {message}\n"));
}

/// The files git does not ignore, with the workspace's `.gitignore` files.
fn git_files(workspace: &Workspace) -> BTreeSet<String> {
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(workspace.path(""))
            // Only the workspace's own files should have an effect.
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("XDG_CONFIG_HOME", workspace.path("none"))
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "--quiet", "--template="]);
    git(&["ls-files", "--others", "--exclude-standard", "-z", "pdd"])
        .split_terminator('\0')
        .map(str::to_string)
        .collect()
}

/// The files lint checks. None of them may be valid, so each is reported.
fn linted_files(workspace: &Workspace) -> BTreeSet<String> {
    let run = workspace.pdd("", &["lint", "--jsonl"]);
    assert_eq!(run.stderr, "");
    run.stdout
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|violation| violation["rule"] == "node-files-only")
        .map(|violation| violation["path"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn matches_the_same_files_as_git() {
    let files = [
        "a.txt",
        "b.txt",
        "file.png",
        "logo.png",
        "#hash",
        "!bang",
        "space ",
        "star*",
        "{a,b}.txt",
        "a]b",
        "x1",
        "x-",
        "xé",
        ".hidden",
        "drafts/a.txt",
        "drafts/keep.txt",
        "child/a.txt",
        "child/logo.png",
        "child/drafts/a.txt",
        "child/deep/a.txt",
        "child/deep/er/a.txt",
        "child/deep/er/b.txt",
    ];
    // Patterns for the workspace, `pdd` and `pdd/child`.
    let cases = [
        ["", "", ""],
        ["", "*.png\n/drafts/\n!logo.png", ""],
        ["", "# a.txt [\\\n\n   \na.txt", ""],
        ["", "\\#hash\n\\!bang\nspace\\ \nstar\\*", ""],
        ["", "space ", ""],
        ["", "a.txt\r\nb.txt\r\n", ""],
        ["", "\u{feff}a.txt", ""],
        ["", "/a.txt", ""],
        ["", "child/a.txt", ""],
        ["", "child/*", ""],
        ["", "child/*/a.txt", ""],
        ["", "child/**/a.txt", ""],
        ["", "**/er", ""],
        ["", "**/deep/a.txt", ""],
        ["", "child/**", ""],
        ["", "child/deep/**\n!child/deep/a.txt", ""],
        ["", "a.txt/", ""],
        ["", "drafts", ""],
        ["", "drafts/\n!drafts/keep.txt", ""],
        ["", "drafts/*\n!drafts/keep.txt", ""],
        ["", "?.txt", ""],
        ["", "child?a.txt", ""],
        ["", "x[0-9]", ""],
        ["", "x[!0-9]", ""],
        ["", "x[^0-9]", ""],
        ["", "x[[:digit:]-]", ""],
        ["", "a[]]b", ""],
        ["", "{a,b}.txt", ""],
        ["", "\\{a,b\\}.txt", ""],
        ["", "[{]a,b}.txt", ""],
        ["", "{a", ""],
        ["", "*\n!*/\n!a.txt", ""],
        ["", "!\n/\na.txt", ""],
        ["", ".*", ""],
        ["", "a**t", ""],
        ["*.txt", "!a.txt", "a.txt"],
        ["pdd/child/deep", "", "!deep"],
        ["/pdd/*.txt", "", ""],
        ["/a.txt", "", "/a.txt"],
        ["a.txt", "", "!/a.txt"],
        ["", "child/", "!a.txt"],
        ["", "*.txt", "!deep/er/*.txt"],
    ];
    for (index, case) in cases.iter().enumerate() {
        let names = files.map(|file| format!("pdd/{file}"));
        let mut entries: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "")).collect();
        let ignore_files = ["", "pdd/", "pdd/child/"]
            .map(|directory| [".gitignore", ".pddignore"].map(|name| format!("{directory}{name}")));
        for (paths, patterns) in ignore_files.iter().zip(case) {
            entries.extend(paths.iter().map(|path| (&**path, *patterns)));
        }
        let workspace = Workspace::new(&format!("ignore-git-{index}"), &entries);

        let own = |path: &String| !path.ends_with(".gitignore") && !path.ends_with(".pddignore");
        let git: BTreeSet<_> = git_files(&workspace).into_iter().filter(own).collect();
        let lint: BTreeSet<_> = linted_files(&workspace).into_iter().filter(own).collect();
        assert_eq!(lint, git, "{case:?}");
        if index == 0 {
            assert_eq!(lint.len(), files.len(), "all files are listed");
        }
    }
}

#[test]
fn applies_from_the_config_files_directory_down() {
    let ignored = [
        ("docs/tree/promise.mdx", ""),
        ("docs/tree/child/promise.mdx", ""),
        ("docs/tree/child/image.png", ""),
    ];
    let config = "baseDirectory = \"docs/tree\"";
    for (index, (path, patterns)) in [
        (".pddignore", "/docs/tree/child/image.png"),
        ("docs/.pddignore", "/tree/child/image.png"),
        ("docs/tree/.pddignore", "/child/image.png"),
        ("docs/tree/child/.pddignore", "/image.png"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut files = ignored.to_vec();
        files.extend([(".pdd.pkl", config), (path, patterns), ("other/", "")]);
        let workspace = Workspace::new(&format!("ignore-placement-{index}"), &files);
        for dir in ["", "docs", "docs/tree", "docs/tree/child"] {
            assert_clean(&workspace.pdd(dir, &["lint"]));
        }
        assert_clean(&workspace.pdd("other", &["lint", "--config", "../.pdd.pkl"]));
    }

    // Above the config file, and `.gitignore`, have no effect.
    let mut files = ignored.map(|(path, _)| format!("repo/{path}")).to_vec();
    files.push("repo/other/".to_string());
    let mut files: Vec<_> = files.iter().map(|path| (&**path, "")).collect();
    files.extend([
        ("repo/.pdd.pkl", config),
        (".pddignore", "*.png"),
        ("repo/.gitignore", "*.png"),
    ]);
    let run = Workspace::new("ignore-above", &files).pdd("repo", &["lint"]);
    assert_eq!(run.status, Some(1), "{run:?}");
}

#[test]
fn ignored_files_do_not_count() {
    let decisions = [ONE, TWO].map(|name| format!("pdd/{name}"));
    let workspace = Workspace::new(
        "ignore-count",
        &[
            ("pdd/.pddignore", "*-one.mdx\n/Bad_Name/"),
            ("pdd/promise.mdx", ""),
            (&decisions[0], ""),
            (&decisions[1], ""),
            ("pdd/Bad_Name/image.png", ""),
            ("pdd/child/.pddignore", "promise.mdx"),
            ("pdd/child/promise.mdx", ""),
            ("pdd/only-ignore-file/.pddignore", ""),
        ],
    );
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(
        run.stdout,
        "\
pdd/child: error: the node has no promise, direction or decision [node-has-content]
pdd/only-ignore-file: error: the node has no promise, direction or decision [node-has-content]
"
    );
}

#[cfg(unix)]
#[test]
fn symlinks() {
    use std::os::unix::fs::symlink;

    let workspace = Workspace::new(
        "ignore-symlinks",
        &[
            ("patterns", "*.png"),
            ("pdd/.pddignore", "/link"),
            ("pdd/promise.mdx", ""),
        ],
    );
    symlink(".", workspace.path("pdd/link")).unwrap();
    assert_clean(&workspace.pdd("", &["lint"]));

    // A `.pddignore` that is a symlink is not read.
    std::fs::write(workspace.path("pdd/image.png"), "").unwrap();
    std::fs::remove_file(workspace.path("pdd/.pddignore")).unwrap();
    std::fs::remove_file(workspace.path("pdd/link")).unwrap();
    symlink("../patterns", workspace.path("pdd/.pddignore")).unwrap();
    symlink("patterns", workspace.path(".pddignore")).unwrap();
    assert_eq!(
        workspace.pdd("", &["lint"]).stdout,
        "\
pdd/.pddignore: error: a symlink [no-symlinks]
pdd/image.png: error: not a promise, direction or decision (.mdx) file [node-files-only]
"
    );
}

#[test]
fn invalid_files_are_errors() {
    for (index, (pattern, message)) in [
        ("[z-a]", "invalid range; 'z' > 'a'"),
        ("[a", "unclosed character class; missing ']'"),
        ("a\\", "dangling '\\'"),
        ("[\\]]", "a backslash inside [...] is not supported"),
    ]
    .into_iter()
    .enumerate()
    {
        let patterns = format!("# Images\n*.png\n{pattern}\n");
        let run = Workspace::new(
            &format!("ignore-invalid-{index}"),
            &[("pdd/promise.mdx", ""), ("pdd/.pddignore", &patterns)],
        )
        .pdd("", &["lint"]);
        assert_error(
            &run,
            &format!("pdd/.pddignore:3: invalid pattern `{pattern}`: {message}"),
        );
    }

    let workspace = Workspace::new("ignore-binary", &[("pdd/promise.mdx", "")]);
    std::fs::write(workspace.path(".pddignore"), b"\xff").unwrap();
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(2));
    assert!(run.stderr.starts_with("pdd lint: cannot read .pddignore: "));
}

#[test]
fn ignoring_the_whole_tree_is_an_error() {
    for (index, (tree, patterns)) in [
        ("pdd", "pdd/"),
        ("pdd", "*"),
        ("docs/pdd", "/docs"),
        ("docs/pdd", "docs/*"),
    ]
    .into_iter()
    .enumerate()
    {
        let config = format!("baseDirectory = \"{tree}\"");
        let promise = format!("{tree}/promise.mdx");
        let run = Workspace::new(
            &format!("ignore-tree-{index}"),
            &[
                (".pdd.pkl", &config),
                (".pddignore", patterns),
                (&promise, ""),
            ],
        )
        .pdd("", &["lint"]);
        assert_error(
            &run,
            &format!("a .pddignore file ignores the whole tree, {tree}"),
        );
    }
}

#[test]
fn tree_next_to_the_config_file() {
    let run = Workspace::new(
        "ignore-same-directory",
        &[
            (".pdd.pkl", "baseDirectory = \".\""),
            (".pddignore", ".pdd.pkl"),
            ("promise.mdx", ""),
        ],
    )
    .pdd("", &["lint"]);
    assert_clean(&run);
}
