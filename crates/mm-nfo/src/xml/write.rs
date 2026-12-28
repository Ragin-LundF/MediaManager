//! Writes well-formed XML from any input.

use super::{Element, Node};

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const GENERATOR: &str = "<!-- created by MediaManager ";

pub fn write(roots: &[Element]) -> String {
    let mut out = format!("{DECLARATION}{GENERATOR}{} -->\n", env!("CARGO_PKG_VERSION"));
    for root in roots {
        write_element(&mut out, root, 0);
    }
    out
}

/// True when only the version in the header differs, so there is no reason to touch the file.
#[must_use]
pub fn is_unchanged(existing: &[u8], written: &str) -> bool {
    let without_header = |text: &str| -> Vec<String> {
        text.lines().filter(|line| !line.starts_with(GENERATOR)).map(str::to_owned).collect()
    };
    str::from_utf8(existing).is_ok_and(|existing| without_header(existing) == without_header(written))
}

/// One element per line. White space inside a text is never touched.
fn write_element(out: &mut String, element: &Element, depth: usize) {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    let is_list = element.nodes.iter().any(|node| matches!(node, Node::Element(_)));
    let has_text = element.nodes.iter().any(|node| !matches!(node, Node::Element(_)));
    if element.verbatim || has_text || !is_list {
        write_verbatim(out, element);
    } else {
        write_start(out, element);
        out.push_str(">\n");
        for child in element.children() {
            write_element(out, child, depth + 1);
        }
        out.push_str(&indent);
        write_end(out, element);
    }
    out.push('\n');
}

fn write_verbatim(out: &mut String, element: &Element) {
    write_start(out, element);
    if element.nodes.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for node in &element.nodes {
        match node {
            Node::Element(child) => write_verbatim(out, child),
            Node::Text(text) => escape(out, text, false),
            Node::CData(text) => {
                out.push_str("<![CDATA[");
                out.push_str(&allowed(text).replace("]]>", "]]]]><![CDATA[>"));
                out.push_str("]]>");
            }
            Node::Comment(text) => {
                out.push_str("<!--");
                // Not allowed in a comment, but found in files.
                let text = allowed(text).replace("--", "- -").replace("--", "- -");
                out.push_str(&text);
                out.push_str(if text.ends_with('-') { " -->" } else { "-->" });
            }
        }
    }
    write_end(out, element);
}

fn write_start(out: &mut String, element: &Element) {
    out.push('<');
    out.push_str(&element.name);
    for (name, value) in &element.attributes {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        escape(out, value, true);
        out.push('"');
    }
}

fn write_end(out: &mut String, element: &Element) {
    out.push_str("</");
    out.push_str(&element.name);
    out.push('>');
}

fn escape(out: &mut String, text: &str, in_attribute: bool) {
    for char in text.chars() {
        match char {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            '"' if in_attribute => out.push_str("&quot;"),
            '\n' if in_attribute => out.push_str("&#10;"),
            '\t' if in_attribute => out.push_str("&#9;"),
            _ if is_allowed(char) => out.push(char),
            _ => {}
        }
    }
}

fn allowed(text: &str) -> String {
    text.chars().filter(|char| is_allowed(*char)).collect()
}

/// XML 1.0 has no way to write other control characters, not even escaped.
fn is_allowed(char: char) -> bool {
    matches!(char, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..)
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn hostile_text_cannot_leave_its_element() {
        let nasty = "</title><x a=\"1\">&amp; ]]> \u{0}\u{b}\r\n'ä€🎬";
        let mut root = Element::new("movie").with_attribute("a", nasty);
        root.push_text("title", nasty);
        let written = write(&[root]);
        let document = parse(written.as_bytes()).unwrap();
        let clean = nasty.replace(['\u{0}', '\u{b}'], "");
        assert!(!document.damaged);
        assert_eq!(document.roots[0].child_text("title").as_ref(), Some(&clean));
        assert_eq!(document.roots[0].attribute("a"), Some(clean.as_str()));
        assert_eq!(document.roots[0].children().count(), 1);
    }

    #[test]
    fn only_a_new_version_is_no_change() {
        let mut root = Element::new("movie");
        root.push_text("title", "A");
        let written = write(&[root]);
        let older = written.replace(env!("CARGO_PKG_VERSION"), "0.0.1");
        assert_ne!(older, written);
        assert!(is_unchanged(older.as_bytes(), &written));
        assert!(!is_unchanged(older.replace(">A<", ">B<").as_bytes(), &written));
    }
}
