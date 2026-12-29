//! From the bytes of a file to its root elements and back.

use crate::error::NfoError;
use crate::fields::ids;
use crate::links::{self, Subject};
use crate::options::ReadNfo;
use crate::xml::parse::{Document, parse};
use crate::xml::{Element, merge, write};

const NFO_ROOTS: [&str; 8] =
    ["movie", "tvshow", "season", "episodedetails", "collection", "musicvideo", "album", "artist"];

/// Finds the root elements of a file and hands them to `read_root`. A file with nothing but a link gives an empty
/// root with the ids of the link.
pub fn read_roots<T>(
    bytes: &[u8],
    root_name: &str,
    subject: Subject,
    read_root: impl Fn(&Element) -> T,
) -> Result<ReadNfo<Vec<T>>, NfoError> {
    let Document { mut roots, text_outside, damaged } = parse(bytes)?;
    let other_root = roots.iter().find(|root| NFO_ROOTS.iter().any(|name| root.is(name))).or(roots.first());
    let other_root = other_root.map(|root| root.name.clone());
    roots.retain(|root| root.is(root_name));
    if let Some(root) = roots.first_mut() {
        add_link_ids(root, &text_outside, subject);
    } else {
        // Scene NFO files are free text, so any "root" in them is chance.
        let source = crate::text::decode(bytes);
        let mut root = Element::new(root_name);
        add_link_ids(&mut root, &source, subject);
        let is_nfo =
            other_root.as_deref().is_some_and(|name| NFO_ROOTS.iter().any(|root| name.eq_ignore_ascii_case(root)));
        if is_nfo || root.nodes.is_empty() {
            return Err(other_root.map_or(NfoError::NotAnNfo, NfoError::WrongRoot));
        }
        roots.push(root);
        return Ok(ReadNfo { nfo: roots.iter().map(read_root).collect(), damaged: false });
    }
    Ok(ReadNfo { nfo: roots.iter().map(read_root).collect(), damaged })
}

fn add_link_ids(root: &mut Element, text: &str, subject: Subject) {
    let known = ids::read(root, subject);
    for id in links::ids_in(text, subject) {
        if ids::find(&known, &id.provider).is_none() {
            root.push(Element::with_text("uniqueid", &id.value).with_attribute("type", id.provider.as_str()));
        }
    }
}

/// The first root element, for everything but episodes.
pub fn read_single<T>(
    bytes: &[u8],
    root_name: &str,
    subject: Subject,
    read_root: impl Fn(&Element) -> T,
) -> Result<ReadNfo<T>, NfoError> {
    let ReadNfo { nfo, damaged } = read_roots(bytes, root_name, subject, read_root)?;
    let nfo = nfo.into_iter().next().ok_or(NfoError::NotAnNfo)?;
    Ok(ReadNfo { nfo, damaged })
}

/// The root elements of the file about to be replaced. It must be readable, or its content would silently get lost.
pub fn existing_roots(existing: Option<&[u8]>, root_name: &str, subject: Subject) -> Result<Vec<Element>, NfoError> {
    match existing {
        Some(bytes) if !bytes.trim_ascii().is_empty() => Ok(read_roots(bytes, root_name, subject, Element::clone)?.nfo),
        _ => Ok(Vec::new()),
    }
}

/// Writes a file with one root. `own` lists the elements `fill` is responsible for.
pub fn write_single(
    root_name: &str,
    subject: Subject,
    existing: Option<&[u8]>,
    own: &[&[&str]],
    fill: impl Fn(&mut Element, Option<&Element>),
) -> Result<String, NfoError> {
    let existing = existing_roots(existing, root_name, subject)?;
    Ok(write::write(&[build_root(root_name, existing.first(), own, fill)]))
}

pub fn build_root(
    root_name: &str,
    existing: Option<&Element>,
    own: &[&[&str]],
    fill: impl Fn(&mut Element, Option<&Element>),
) -> Element {
    let mut root = Element::new(root_name);
    fill(&mut root, existing);
    if let Some(existing) = existing {
        let mut own = own.concat();
        if own.contains(&"plot") && existing.child_text("plot").is_none() {
            // They were read in place of the plot, so the plot replaces them.
            own.extend(["overview", "review"]);
        }
        merge::keep_unknown(&mut root, existing, &own);
    }
    root
}
