//! Carries over what an existing file says and this crate does not know.

use super::Element;

/// Attributes this crate writes. One that is missing in the new element was removed on purpose.
const OWN_ATTRIBUTES: &[&str] = &[
    "aspect",
    "default",
    "imdbid",
    "max",
    "name",
    "number",
    "season",
    "subrole",
    "thumb",
    "tmdbcolid",
    "tmdbid",
    "tvdbid",
    "tvmazeid",
    "type",
    "url",
];

/// The same for elements below the children of the root.
const OWN_NESTED: &[&str] = &[
    "aspect",
    "audio",
    "channels",
    "codec",
    "durationinseconds",
    "hdrtype",
    "height",
    "imdbid",
    "language",
    "name",
    "order",
    "overview",
    "rating",
    "resolution",
    "role",
    "streamdetails",
    "subtitle",
    "thumb",
    "tmdbid",
    "tvdbid",
    "tvmazeid",
    "type",
    "value",
    "video",
    "votes",
    "width",
];

/// Adds unknown elements and attributes of `old` to the `new` root. `own` names the children of the root this crate
/// writes; they are complete in `new`.
pub fn keep_unknown(new: &mut Element, old: &Element, own: &[&str]) {
    new.attributes.clone_from(&old.attributes);
    merge_children(new, old, own);
}

fn merge_children(new: &mut Element, old: &Element, own: &[&str]) {
    let is_own = |child: &&Element| own.iter().any(|name| child.is(name));
    let unknown: Vec<Element> =
        old.children().filter(|child| !is_own(child) && new.child(&child.name).is_none()).cloned().collect();

    let mut old_children: Vec<(String, &Element)> =
        old.children().filter(is_own).map(|child| (identity(child), child)).collect();
    for node in &mut new.nodes {
        let super::Node::Element(child) = node else { continue };
        if child.verbatim {
            continue;
        }
        let wanted = identity(child);
        if let Some(at) = old_children.iter().position(|(id, old)| old.is(&child.name) && *id == wanted) {
            let (_, old) = old_children.remove(at);
            merge_attributes(child, old);
            merge_children(child, old, OWN_NESTED);
        }
    }
    new.nodes.extend(unknown.into_iter().map(super::Node::Element));
}

fn merge_attributes(new: &mut Element, old: &Element) {
    for (name, value) in &old.attributes {
        let is_own = OWN_ATTRIBUTES.iter().any(|own| name.eq_ignore_ascii_case(own));
        if !is_own && new.attribute(name).is_none() {
            new.attributes.push((name.clone(), value.clone()));
        }
    }
}

/// What makes an element describe the same thing before and after an edit.
fn identity(element: &Element) -> String {
    let parts = ["name", "codec", "width", "height", "language", "disc", "position", "title"]
        .map(|child| element.child_text(child).unwrap_or_default());
    let key =
        element.attribute("name").or(element.attribute("type")).or(element.attribute("number")).unwrap_or_default();
    format!("{key}|{}|{}", parts.join("|"), element.text()).to_lowercase()
}
