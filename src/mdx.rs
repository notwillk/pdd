//! Finds the components in an MDX file.

use markdown::mdast::{AttributeContent, AttributeValue, Node};
use markdown::message::{Message, Place};
use markdown::{Constructs, ParseOptions};
use sha2::{Digest, Sha256};

use crate::time_limit;

/// A use of a component, such as `<pdd.term ref="#node" />`.
#[derive(Debug, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    pub line: usize,
    /// Whether it has an `id` and anything inside it, other than whitespace and
    /// JavaScript.
    pub has_content: bool,
    /// The hash of its exact source, from the start of its tag to its end. Empty if
    /// it has no `id`, because only definitions need one.
    pub sha256: String,
    /// Those with a quoted value. Reading others would mean running JavaScript.
    attributes: Vec<(String, String)>,
}

impl Component {
    /// The value of an attribute, if it is quoted text. As in JSX, the last one
    /// with a name applies.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        let mut attributes = self.attributes.iter().rev();
        attributes
            .find(|(key, _)| key == name)
            .map(|(_, value)| &**value)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum MdxError {
    /// The text is not valid MDX.
    Invalid {
        line: Option<usize>,
        message: String,
    },
    /// The text could not be checked, for this reason.
    Unchecked(String),
}

/// Returns the components in `text`, in order. HTML elements are not components.
pub fn components(text: String) -> Result<Vec<Component>, MdxError> {
    time_limit::run(move || parse(&text)).map_err(MdxError::Unchecked)?
}

fn parse(text: &str) -> Result<Vec<Component>, MdxError> {
    let options = ParseOptions {
        constructs: Constructs {
            frontmatter: true,
            gfm_table: true,
            ..Constructs::mdx()
        },
        ..ParseOptions::mdx()
    };
    let root = markdown::to_mdast(text, &options).map_err(invalid)?;

    let mut components = Vec::new();
    // Not recursive, because files can be nested deeply.
    let mut nodes = vec![&root];
    while let Some(node) = nodes.pop() {
        let element = match node {
            Node::MdxJsxFlowElement(element) => Some((&element.name, &element.attributes)),
            Node::MdxJsxTextElement(element) => Some((&element.name, &element.attributes)),
            _ => None,
        };
        // A fragment, `<>`, has no name.
        if let Some((Some(name), attributes)) = element
            && is_component(name)
        {
            let attributes: Vec<_> = attributes.iter().filter_map(quoted).collect();
            let defines = attributes.iter().any(|(name, _)| name == "id");
            components.push(Component {
                name: name.clone(),
                line: node.position().map_or(1, |position| position.start.line),
                has_content: defines && has_content(node),
                sha256: if defines {
                    sha256(source(text, node))
                } else {
                    String::new()
                },
                attributes,
            });
        }
        nodes.extend(node.children().into_iter().flatten().rev());
    }
    Ok(components)
}

fn has_content(node: &Node) -> bool {
    let mut nodes: Vec<_> = node.children().into_iter().flatten().collect();
    while let Some(node) = nodes.pop() {
        let is_content = match node {
            Node::Text(text) => !text.value.trim().is_empty(),
            Node::InlineCode(_) | Node::Code(_) | Node::Image(_) => true,
            Node::MdxJsxFlowElement(element) => element.name.as_deref().is_some_and(is_component),
            Node::MdxJsxTextElement(element) => element.name.as_deref().is_some_and(is_component),
            _ => false,
        };
        if is_content {
            return true;
        }
        nodes.extend(node.children().into_iter().flatten());
    }
    false
}

/// The exact text that `node` was parsed from.
fn source<'a>(text: &'a str, node: &Node) -> &'a str {
    node.position()
        .and_then(|position| text.get(position.start.offset..position.end.offset))
        .unwrap_or_default()
}

fn sha256(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// MDX takes a name for an HTML element if it starts with a lowercase letter and
/// has no dots.
fn is_component(name: &str) -> bool {
    name.contains('.') || !name.starts_with(|c: char| c.is_ascii_lowercase())
}

fn quoted(attribute: &AttributeContent) -> Option<(String, String)> {
    match attribute {
        AttributeContent::Property(property) => match &property.value {
            Some(AttributeValue::Literal(value)) => Some((property.name.clone(), value.clone())),
            _ => None,
        },
        AttributeContent::Expression(_) => None,
    }
}

fn invalid(error: Message) -> MdxError {
    let line = error.place.map(|place| match *place {
        Place::Position(position) => position.start.line,
        Place::Point(point) => point.line,
    });
    MdxError::Invalid {
        line,
        message: error.reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names and lines of the components in `text`.
    fn found(text: &str) -> Vec<(String, usize)> {
        parse(text)
            .unwrap()
            .into_iter()
            .map(|component| (component.name, component.line))
            .collect()
    }

    fn names(text: &str) -> Vec<String> {
        found(text).into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn finds_components_wherever_they_are() {
        for text in [
            "<A />",
            "Some <A>text</A>.",
            "# A <A>heading</A>",
            "- one\n  - <A>two</A>",
            "> <A>quote</A>",
            "[<A>link</A>](https://example.com)",
            "**<A>bold</A>**",
            "| x |\n| - |\n| <A>cell</A> |",
            "<div>\n  <A>flow</A>\n</div>",
            "<><A /></>",
        ] {
            assert_eq!(names(text), ["A"], "{text}");
        }
        assert_eq!(names("<A>one <B /></A> <C />"), ["A", "B", "C"]);
    }

    #[test]
    fn skips_code_and_html() {
        for text in [
            "`<A />`",
            "```mdx\n<A />\n```",
            "<br />",
            "<my-element />",
            "<svg:rect />",
            "<>text</>",
            "---\ntitle: <A />\n---",
            "\\<A />",
        ] {
            assert_eq!(names(text), [""; 0], "{text}");
        }
    }

    #[test]
    fn component_names_are_capitalized_or_have_a_dot() {
        assert_eq!(
            names("<Ui.Card /> <ui.Card /> <É />"),
            ["Ui.Card", "ui.Card", "É"]
        );
    }

    #[test]
    fn lines_are_where_the_component_starts() {
        let text = "---\ntitle: x\n---\n\nText <A\n  id=\"a\">one</A>\nand <B />.\n\n<C />\n";
        assert_eq!(
            found(text),
            [("A", 5), ("B", 7), ("C", 9)].map(|(name, line)| (name.to_string(), line))
        );
    }

    #[test]
    fn only_quoted_attributes_have_a_value() {
        let components =
            parse("<A a=\"1\" b='2' c={3} d {...e} f=\"&quot;\" g=\"1\" g=\"2\" />").unwrap();
        let value = |name| components[0].attribute(name);
        assert_eq!(value("a"), Some("1"));
        assert_eq!(value("b"), Some("2"));
        assert_eq!(value("c"), None);
        assert_eq!(value("d"), None);
        assert_eq!(value("e"), None);
        assert_eq!(value("f"), Some("\""));
        assert_eq!(value("g"), Some("2"));
    }

    #[test]
    fn whitespace_and_javascript_are_not_content() {
        for (inside, expected) in [
            ("text", true),
            ("`code`", true),
            ("**bold**", true),
            ("<B />", true),
            ("\n\n- item\n\n", true),
            ("\n```\ncode\n```\n", true),
            ("", false),
            (" ", false),
            ("\n\n", false),
            ("{text}", false),
            ("\n{/* note */}\n", false),
            ("<br />", false),
        ] {
            let text = format!("<A id=\"a\">{inside}</A>");
            assert_eq!(parse(&text).unwrap()[0].has_content, expected, "{text}");
        }
        assert!(!parse("<A id=\"a\" />").unwrap()[0].has_content);
    }

    #[test]
    fn hashes_the_exact_source() {
        let element = "<A id=\"a\">é, 日本  and\t<B id=\"b\">more</B></A>";
        for (before, after) in [
            ("", ""),
            ("Ünï ", " after"),
            ("\u{feff}é\n\n", "\n"),
            ("\u{feff}", ""),
            ("one\r\ntwo\r\n\r\n", "\r\n"),
            ("- \ta\n\t- ", ""),
            ("> ", ""),
            ("---\nx: é\n---\n\n", ""),
        ] {
            let text = format!("{before}{element}{after}");
            let components = parse(&text).unwrap();
            assert_eq!(components[0].sha256, sha256(element), "{text:?}");
            assert_eq!(
                components[1].sha256,
                sha256("<B id=\"b\">more</B>"),
                "{text:?}"
            );
        }
        let lines = "<A id=\"a\">\r\n  é\r\n</A>";
        let text = format!("a\r\n\r\n{lines}\r\n\r\nb\r\n");
        assert_eq!(parse(&text).unwrap()[0].sha256, sha256(lines));
        assert_eq!(parse("<A />").unwrap()[0].sha256, "");
    }

    #[test]
    fn invalid_mdx_has_a_line() {
        for text in ["one\n\n<A>", "one\n\n{", "one\n\n</A>", "one\n\n<!-- x -->"] {
            match parse(text) {
                Err(MdxError::Invalid { line: Some(3), .. }) => {}
                other => panic!("{text}: {other:?}"),
            }
        }
    }
}
