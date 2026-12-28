//! Reads XML the way people and tools really write it. No DTD is evaluated and no entity is defined by a file.

use std::borrow::Cow;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::{Element, Node};
use crate::error::NfoError;

/// Real files stay below 1 MB, even with hundreds of actors and image links.
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
/// Per element. Real files use fewer than ten.
const MAX_ATTRIBUTES: usize = 64;

/// The content of a file: several root elements are fine, and so is text around them.
#[derive(Debug, Default)]
pub struct Document {
    pub roots: Vec<Element>,
    pub text_outside: String,
    /// The structure was broken, so data may be missing.
    pub damaged: bool,
}

pub fn parse(bytes: &[u8]) -> Result<Document, NfoError> {
    if bytes.len() > MAX_BYTES {
        return Err(NfoError::TooLarge);
    }
    let decoded = crate::text::decode(bytes);
    let source = escape_stray_brackets(&decoded);
    let mut reader = Reader::from_str(&source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;

    let mut tree = Tree::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => tree.open(&tag)?,
            Ok(Event::Empty(tag)) => {
                tree.open(&tag)?;
                tree.close_last();
            }
            Ok(Event::End(tag)) => tree.close(tag.name().as_ref()),
            Ok(Event::Text(text)) => tree.push_text(&text.into_inner()),
            Ok(Event::GeneralRef(name)) => tree.push_text(&decode_entities(&format!("&{};", &*name.into_inner()))),
            Ok(Event::CData(text)) => tree.push_node(Node::CData(text.into_inner().into_owned())),
            Ok(Event::Comment(text)) => tree.push_node(Node::Comment(text.into_inner().into_owned())),
            Ok(Event::Decl(_) | Event::PI(_) | Event::DocType(_)) => {}
            Ok(Event::Eof) => break,
            Err(_) => {
                // Broken text after a complete root element is a link, not lost data.
                tree.document.damaged |= tree.document.roots.is_empty();
                break;
            }
        }
    }
    Ok(tree.finish())
}

#[derive(Default)]
struct Tree {
    document: Document,
    open: Vec<Element>,
}

impl Tree {
    fn open(&mut self, tag: &BytesStart) -> Result<(), NfoError> {
        if self.open.len() == MAX_DEPTH {
            return Err(NfoError::TooDeep);
        }
        let raw_name = tag.name();
        let name = valid_name(raw_name.as_ref());
        self.document.damaged |= name != raw_name.as_ref();
        let mut element = Element { verbatim: true, ..Element::new(&name) };
        for attribute in tag.attributes().with_checks(false) {
            let Ok(attribute) = attribute else {
                self.document.damaged = true;
                break;
            };
            let key = valid_name(attribute.key.as_ref());
            if !element.attributes.iter().any(|(known, _)| *known == key) {
                if element.attributes.len() == MAX_ATTRIBUTES {
                    return Err(NfoError::TooLarge);
                }
                element.attributes.push((key.into_owned(), decode_entities(&attribute.value)));
            }
        }
        self.open.push(element);
        Ok(())
    }

    /// Closes the innermost open element of that name and everything left open inside it.
    fn close(&mut self, name: &str) {
        let name = valid_name(name.trim());
        let Some(at) = self.open.iter().rposition(|element| element.is(&name)) else {
            self.document.damaged = true;
            return;
        };
        self.document.damaged |= at + 1 != self.open.len();
        while self.open.len() > at {
            self.close_last();
        }
    }

    fn close_last(&mut self) {
        let Some(element) = self.open.pop() else { return };
        match self.open.last_mut() {
            Some(parent) => parent.push(element),
            None => self.document.roots.push(element),
        }
    }

    fn push_node(&mut self, node: Node) {
        if let Some(element) = self.open.last_mut() {
            element.nodes.push(node);
        }
    }

    /// The reader splits a text at every entity; the tree holds it as one.
    fn push_text(&mut self, text: &str) {
        let Some(element) = self.open.last_mut() else {
            self.document.text_outside.push_str(text);
            return;
        };
        match element.nodes.last_mut() {
            Some(Node::Text(before)) => before.push_str(text),
            _ => element.nodes.push(Node::Text(text.to_owned())),
        }
    }

    fn finish(mut self) -> Document {
        self.document.damaged |= !self.open.is_empty();
        while !self.open.is_empty() {
            self.close_last();
        }
        self.document
    }
}

/// Escapes every `<` that cannot start markup, as in "I <3 you".
fn escape_stray_brackets(source: &str) -> Cow<'_, str> {
    let mut fixed = String::new();
    let mut copied = 0;
    let mut at = 0;
    while let Some(found) = source[at..].find('<') {
        at += found;
        let rest = &source[at..];
        let markup_end = if let Some(comment) = rest.strip_prefix("<!--") {
            comment.find("-->").map(|end| end + 4)
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>")
        } else if starts_tag(&rest[1..]) {
            Some(1)
        } else {
            fixed.push_str(&source[copied..at]);
            fixed.push_str("&lt;");
            copied = at + 1;
            Some(1)
        };
        let Some(markup_end) = markup_end else { break };
        at += markup_end;
    }
    if copied == 0 {
        return Cow::Borrowed(source);
    }
    fixed.push_str(&source[copied..]);
    Cow::Owned(fixed)
}

fn starts_tag(after_bracket: &str) -> bool {
    let name = after_bracket.strip_prefix(['/', '?']).unwrap_or(after_bracket);
    name.starts_with(is_name_start)
        || ["!DOCTYPE", "!ENTITY", "!ELEMENT", "!ATTLIST", "!NOTATION"]
            .iter()
            .any(|start| after_bracket.get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start)))
}

fn is_name_start(char: char) -> bool {
    char.is_alphabetic() || char == '_' || char == ':'
}

/// Whatever is written later must be well-formed, so a name loses the characters XML does not allow.
fn valid_name(name: &str) -> Cow<'_, str> {
    let is_valid = |char: char| is_name_start(char) || char.is_ascii_digit() || char == '-' || char == '.';
    if name.starts_with(is_name_start) && name.chars().all(is_valid) {
        return Cow::Borrowed(name);
    }
    Cow::Owned(format!("_{}", name.chars().filter(|char| is_valid(*char)).collect::<String>()))
}

/// Resolves the predefined entities and character references. Anything else stays as text.
fn decode_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest valid reference is `&#x10ffff;`; the limit keeps texts full of `&` fast.
        let end = rest.bytes().take(12).position(|byte| byte == b';');
        if let Some((char, end)) = end.and_then(|end| Some((entity(&rest[1..end])?, end))) {
            decoded.push(char);
            rest = &rest[end + 1..];
        } else {
            decoded.push('&');
            rest = &rest[1..];
        }
    }
    decoded.push_str(rest);
    decoded
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title_of(source: &str) -> (String, bool) {
        let document = parse(source.as_bytes()).unwrap();
        (document.roots[0].child_text("title").unwrap_or_default(), document.damaged)
    }

    #[test]
    fn sloppy_text_is_read_without_loss() {
        let cases = [
            ("Tom & Jerry &amp; I &lt;3 you", "Tom & Jerry & I <3 you"),
            ("5 < 6 > 4 <3", "5 < 6 > 4 <3"),
            ("a&nbsp;b &#228;&#xE4; &#0;x", "a&nbsp;b ää \0x"),
            ("<![CDATA[ <b>&amp; ]]> & more", "<b>&amp;  & more"),
        ];
        for (text, expected) in cases {
            assert_eq!(title_of(&format!("<movie><title>{text}</title></movie>")), (expected.to_owned(), false));
        }
    }

    #[test]
    fn broken_structure_is_repaired_and_reported() {
        for source in [
            "<movie><title>A</title><plot>cut off",
            "<movie><title>A</title><plot>cut</movie>",
            "<movie><title>A</title></plot></movie>",
            "<movie><title>A</title><thumb aspect=>x</thumb><plot",
        ] {
            assert_eq!(title_of(source), ("A".to_owned(), true), "{source}");
        }
        let after_the_root = "<movie><title>A</title></movie>\nhttps://x.org/?a=1&b=2 <broken";
        assert_eq!(title_of(after_the_root), ("A".to_owned(), false));
    }

    #[test]
    fn entities_of_a_file_are_never_expanded() {
        let source = r#"<!DOCTYPE movie [<!ENTITY a "boom"><!ENTITY b SYSTEM "file:///etc/passwd">]>
            <movie><title>&a;&b;</title></movie>"#;
        assert_eq!(title_of(source), ("&a;&b;".to_owned(), false));
    }

    #[test]
    fn size_and_depth_are_limited() {
        assert_eq!(parse(&vec![b' '; MAX_BYTES + 1]).unwrap_err(), NfoError::TooLarge);
        assert_eq!(parse("<a>".repeat(100_000).as_bytes()).unwrap_err(), NfoError::TooDeep);
        let attributes = (0..=MAX_ATTRIBUTES).map(|number| format!("a{number}=''")).collect::<Vec<_>>().join(" ");
        assert_eq!(parse(format!("<movie {attributes}/>").as_bytes()).unwrap_err(), NfoError::TooLarge);
    }
}
