//! The rules for what is inside files.

mod common;

use common::{Run, Workspace};

const ONE: &str = "pdd/01ARZ3NDEKTSV4RRFFQ69G5FAV-one.mdx";
const TWO: &str = "pdd/child/01BX5ZZKBKACTAV9WEVGEMMVRZ-two.mdx";
const A: &str = "<pdd.term id=\"a\" definition=\"x\">a</pdd.term>";

fn lint(test: &str, files: &[(&str, &str)]) -> Run {
    let mut files = files.to_vec();
    if !files.iter().any(|(path, _)| *path == "pdd/promise.mdx") {
        files.push(("pdd/promise.mdx", ""));
    }
    Workspace::new(test, &files).pdd("", &["lint"])
}

fn assert_violations(run: &Run, expected: &str) {
    assert_eq!(run.stdout, expected);
    assert_eq!(run.status, Some(1));
}

#[test]
fn terms_can_be_mentioned_anywhere() {
    // Hashes of the definition of `node` in `TWO`, from xxHash's own C code and
    // from `sha256sum`.
    let xxh3 = "xxh3-64=r2QCpPBQO-w";
    let sha256 = "sha256=337fd6dd9de6f85563a798732632c143d6b4ed75c6bdefc2926d91271793e4c5";
    let by_name = format!(
        "<pdd.term ref=\"pdd:term:child/01BX5ZZKBKACTAV9WEVGEMMVRZ-two.mdx?{xxh3}#node\" /> \
         <pdd.term ref=\"pdd:term:child/<ulid>-two.mdx?{sha256}#node\" />"
    );
    let run = lint(
        "terms-valid",
        &[
            (
                "pdd/promise.mdx",
                "A <pdd.term ref=\"pdd:term:child/<ulid>-two.mdx#node\">nodes</pdd.term>.",
            ),
            ("pdd/direction.mdx", &by_name),
            // The same local identifier as in another file.
            (
                ONE,
                "<pdd.term ref=\"#node\" /> <pdd.term id=\"node\" definition=\"x\">node</pdd.term>",
            ),
            (
                TWO,
                "Ünï\r\n\r\n<pdd.term id=\"node\" definition=\"A directory, é.\">*Node*</pdd.term>\r\n",
            ),
        ],
    );
    assert_eq!(run.stdout, "pdd: no violations\n");
    assert_eq!(run.status, Some(0), "{run:?}");
}

#[test]
fn terms_are_definitions_or_mentions() {
    let run = lint(
        "terms-forms",
        &[(
            ONE,
            "\
<pdd.term>none</pdd.term>

<pdd.term id={a} ref>not quoted</pdd.term>

<pdd.term id=\"a\" ref=\"#a\">both</pdd.term>

<pdd.term id=\"Bad Id\" definition=\"x\">bad</pdd.term>

<pdd.term id=\"\" definition=\"x\">empty</pdd.term>

<pdd.term id=\"b\">b</pdd.term>

<pdd.term id=\"b1\" definition=\" \">b</pdd.term>

<pdd.term id=\"b2\" definition={text}>b</pdd.term>

<pdd.term id=\"c1\" definition=\"x\" />

<pdd.term id=\"c\" definition=\"x\"> {text} </pdd.term>

<pdd.term ref=\"#c\" definition=\"x\" />

Mentions of a bad definition: <pdd.term ref=\"#b\" /> <pdd.term ref=\"#c\" />
",
        )],
    );
    let expected: String = [
        (1, "must have an id or a ref, in quotes"),
        (3, "must have an id or a ref, in quotes"),
        (5, "cannot have both an id and a ref"),
    ]
    .map(|(line, message)| format!("{ONE}:{line}: error: a pdd.term {message} [term-valid]\n"))
    .concat()
        + &[7, 9]
            .map(|line| {
                format!("{ONE}:{line}: error: the id of a pdd.term must be kebab-case [term-valid]\n")
            })
            .concat()
        + &[11, 13, 15]
            .map(|line| {
                format!("{ONE}:{line}: error: a pdd.term with an id must have a definition, in quotes [term-valid]\n")
            })
            .concat()
        + &[17, 19]
            .map(|line| {
                format!("{ONE}:{line}: error: a pdd.term with an id must have the term's wording inside it [term-valid]\n")
            })
            .concat()
        + &format!("{ONE}:21: error: a pdd.term with a ref cannot have a definition [term-valid]\n");
    assert_violations(&run, &expected);
}

#[test]
fn local_identifiers_are_unique_in_a_file() {
    let run = lint(
        "terms-unique",
        &[
            (
                ONE,
                "\
<pdd.term id=\"node\" definition=\"One.\">node</pdd.term>

<pdd.term id=\"node\" definition=\"One.\">node</pdd.term>
",
            ),
            (
                TWO,
                "<pdd.term id=\"node\" definition=\"Two.\">node</pdd.term>",
            ),
        ],
    );
    assert_violations(
        &run,
        &format!(
            "{ONE}:3: error: the local identifier `node` is already used in this file [local-id-unique]\n"
        ),
    );
}

#[test]
fn refs_are_valid_ids_of_terms() {
    let run = lint(
        "refs-valid",
        &[(
            ONE,
            "\
<pdd.term ref=\"node\" />

<pdd.term ref=\"#Node\" />

<pdd.term ref=\"pdd:term:a.mdx?xxh3-64=abc123#node\" />

<pdd.term ref=\"pdd:term:a.mdx?sha256=abc123#node\" />

<pdd.term ref=\"pdd:term:a.mdx?md5=abc123#node\" />

<pdd.term ref=\"pdd:promise:promise.mdx\" />
",
        )],
    );
    assert_violations(
        &run,
        &format!(
            "\
{ONE}:1: error: invalid ref: it does not start with `pdd:<entity-type>:` or `#` [ref-valid]
{ONE}:3: error: invalid ref: the local identifier `Node` is not kebab-case [ref-valid]
{ONE}:5: error: invalid ref: the `xxh3-64` hash is not 11 Base64URL characters for 8 bytes [ref-valid]
{ONE}:7: error: invalid ref: the `sha256` hash is not 64 lowercase hex digits [ref-valid]
{ONE}:9: error: invalid ref: unknown hash algorithm `md5` [ref-valid]
{ONE}:11: error: the ref is not the ID of a term [ref-valid]
"
        ),
    );
}

#[test]
fn refs_match_one_term_and_are_checked_last() {
    let run = lint(
        "refs-found",
        &[
            (
                ONE,
                "\
<pdd.term ref=\"#zebra\" /> <pdd.term ref=\"pdd:term:child/<ulid>-two.mdx#zebra\" />

<pdd.term ref=\"pdd:term:two.mdx#a\" />

<pdd.term ref=\"pdd:term:<ulid>-same.mdx#a\" />

<pdd.term ref=\"pdd:term:01BX5ZZKBKACTAV9WEVGEMMVS0-same.mdx#a\" />

<pdd.term ref=\"pdd:term:drafts/x.mdx#a\" />

<pdd.term ref=\"pdd:term:<ulid>-broken.mdx#a\" />
",
            ),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVS0-same.mdx", A),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVS1-same.mdx", A),
            ("pdd/01BX5ZZKBKACTAV9WEVGEMMVS2-broken.mdx", "{"),
            (TWO, "<Trem />"),
            // Not part of the tree.
            ("pdd/.pddignore", "/drafts/"),
            ("pdd/drafts/x.mdx", A),
            (
                ".pdd.pkl",
                "rules { [\"detail-slug-unique\"] = \"off\"; [\"mdx-valid\"] = \"off\" }",
            ),
        ],
    );
    assert_violations(
        &run,
        &format!(
            "\
{TWO}:1: error: unknown component `Trem` [component-known]
{ONE}:1: error: `zebra` is not defined in this file [ref-found]
{ONE}:1: error: `zebra` is not defined in child/<ulid>-two.mdx [ref-found]
{ONE}:3: error: there is no file `two.mdx` in the tree [ref-found]
{ONE}:5: error: `<ulid>-same.mdx` matches more than one file [ref-found]
{ONE}:9: error: there is no file `drafts/x.mdx` in the tree [ref-found]
"
        ),
    );
}

#[test]
fn hashes_in_refs_are_current() {
    // Of nothing.
    let xxh3 = "xxh3-64=LQaABTjTlMI";
    let sha256 = "sha256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let run = lint(
        "refs-current",
        &[
            (
                ONE,
                &format!(
                    "<pdd.term ref=\"pdd:term:child/<ulid>-two.mdx?{xxh3}#a\" />\n\n\
                     <pdd.term ref=\"pdd:term:child/<ulid>-two.mdx?{sha256}#a\" />"
                ),
            ),
            (TWO, A),
        ],
    );
    assert_violations(
        &run,
        &format!(
            "\
{ONE}:1: error: the ID is stale: the hash of `a` is now `xxh3-64=mllvzFFQiXQ` [ref-current]
{ONE}:3: error: the ID is stale: the hash of `a` is now `sha256=8f74d11435f1c979383e5121632308ee87d87838bb54817408281a05f42fea36` [ref-current]
"
        ),
    );
}

#[test]
fn terms_are_defined_in_details() {
    let run = lint(
        "terms-detail",
        &[
            ("pdd/promise.mdx", A),
            ("pdd/direction.mdx", A),
            // Misnamed, but still a detail.
            ("pdd/notes.mdx", A),
        ],
    );
    assert_violations(
        &run,
        "\
pdd/direction.mdx:1: error: a term can only be defined in a detail [term-defined-in-detail]
pdd/notes.mdx: error: a detail filename must start with an uppercase ULID [detail-ulid]
pdd/promise.mdx:1: error: a term can only be defined in a detail [term-defined-in-detail]
",
    );
}

#[test]
fn only_known_components_are_allowed() {
    let run = lint(
        "terms-components",
        &[(
            ONE,
            "\
export const Mine = {}

<pdd.term id=\"node\" definition=\"x\">a <Mine /></pdd.term> <br /> `<Code />`

<Term id=\"a\">a</Term>

<pdd.Card />

<term />
",
        )],
    );
    assert_violations(
        &run,
        &format!(
            "\
{ONE}:3: error: unknown component `Mine` [component-known]
{ONE}:5: error: unknown component `Term` [component-known]
{ONE}:7: error: unknown component `pdd.Card` [component-known]
"
        ),
    );
}

#[test]
fn jsonl_has_line_numbers_inside_files() {
    let workspace = Workspace::new(
        "terms-jsonl",
        &[
            ("pdd/promise.mdx", "\n\n<pdd.term>x</pdd.term>"),
            ("pdd/x.md", ""),
        ],
    );
    assert_eq!(
        workspace.pdd("", &["lint", "--jsonl"]).stdout,
        r#"{"path":"pdd/promise.mdx","line":3,"level":"error","rule":"term-valid","message":"a pdd.term must have an id or a ref, in quotes"}
{"path":"pdd/x.md","level":"error","rule":"node-files-only","message":"not a promise, direction or detail (.mdx) file"}
"#
    );
}

#[test]
fn rules_can_be_turned_off() {
    let one = format!(
        "{A} {A} <pdd.term ref=\"a\" /> <pdd.term ref=\"#b\" /> \
         <pdd.term ref=\"pdd:term:<ulid>-one.mdx?xxh3-64=LQaABTjTlMI#a\" />"
    );
    let promise = format!("{A} <Trem /> <pdd.term />");
    let files = [("pdd/promise.mdx", &*promise), (ONE, &*one), (TWO, "{")];
    let ids = [
        "mdx-valid",
        "component-known",
        "term-valid",
        "term-defined-in-detail",
        "local-id-unique",
        "ref-valid",
        "ref-found",
        "ref-current",
    ];
    for off in ids {
        let config = format!("rules {{ [\"{off}\"] = \"off\" }}");
        let mut files = files.to_vec();
        files.push((".pdd.pkl", &config));
        let run = lint(&format!("terms-off-{off}"), &files);
        for id in ids {
            let reported = run.stdout.contains(&format!("[{id}]"));
            assert_eq!(reported, id != off, "{off} off, {id}: {run:?}");
        }
    }
}

#[test]
fn files_must_be_valid_mdx() {
    let workspace = Workspace::new(
        "terms-mdx",
        &[("pdd/promise.mdx", "Text\n\n<pdd.term id=\"a\">")],
    );
    std::fs::write(workspace.path("pdd/direction.mdx"), b"\xff").unwrap();
    let run = workspace.pdd("", &["lint"]);
    assert_eq!(run.status, Some(1), "{run:?}");
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{run:?}");
    assert_eq!(
        lines[0],
        "pdd/direction.mdx: error: not UTF-8 text [mdx-valid]"
    );
    assert!(lines[1].starts_with("pdd/promise.mdx:3: error: not valid MDX: "));
    assert!(lines[1].ends_with(" [mdx-valid]"));
}

#[test]
fn hostile_files_are_errors() {
    let large = "a\n\n".repeat(400_000);
    let slow = "*a ".repeat(40_000) + &"b* ".repeat(40_000);
    let nested = format!(
        "{}x{}",
        "<pdd.term id=\"a\">".repeat(20_000),
        "</pdd.term>".repeat(20_000)
    );
    std::thread::scope(|scope| {
        for (name, text, message) in [
            ("large", &large, "it is larger than 1 MiB"),
            ("slow", &slow, "it took longer than 2 seconds"),
            ("nested", &nested, "it took longer than 2 seconds"),
        ] {
            scope.spawn(move || {
                let run = lint(&format!("terms-{name}"), &[("pdd/promise.mdx", text)]);
                assert_eq!(run.status, Some(2), "{}", run.stderr);
                assert_eq!(run.stdout, "");
                assert_eq!(
                    run.stderr,
                    format!("pdd lint: cannot check pdd/promise.mdx: {message}\n")
                );
            });
        }
    });
}
