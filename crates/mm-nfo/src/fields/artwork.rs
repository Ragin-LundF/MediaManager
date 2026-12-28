use mm_domain::artwork::ArtworkKind;

use crate::options::WriteOptions;
use crate::xml::Element;

/// A link to an image on the web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkUrl {
    pub kind: ArtworkKind,
    /// Only in the NFO of a show. -1 stands for the image of all seasons together.
    pub season: Option<i32>,
    pub url: String,
}

const ASPECTS: [(&str, ArtworkKind); 9] = [
    ("poster", ArtworkKind::Poster),
    ("banner", ArtworkKind::Banner),
    ("clearart", ArtworkKind::Clearart),
    ("clearlogo", ArtworkKind::Clearlogo),
    ("discart", ArtworkKind::Disc),
    ("landscape", ArtworkKind::Landscape),
    ("keyart", ArtworkKind::Keyart),
    ("characterart", ArtworkKind::Characterart),
    ("squareart", ArtworkKind::Squareart),
];

pub const OWN: &[&str] = &["thumb", "fanart"];

/// The base address is repeated for every link, in every root element. This length keeps the result of the largest
/// allowed file below 100 MB; real addresses have about 40 bytes.
const MAX_BASE_BYTES: usize = 256;
const MAX_FANART_LINKS: usize = 1000;

/// `plain` is the kind of a `<thumb>` that does not name one.
pub fn read(root: &Element, plain: ArtworkKind) -> Vec<ArtworkUrl> {
    let mut found: Vec<ArtworkUrl> = root
        .children_named("thumb")
        .filter_map(|element| {
            let season = element.attribute("season").and_then(|season| season.parse().ok());
            Some(ArtworkUrl { kind: kind(element, plain)?, season, url: web_url(element.text())? })
        })
        .collect();
    for fanart in root.children_named("fanart") {
        let base = fanart.attribute("url").filter(|base| base.len() <= MAX_BASE_BYTES).unwrap_or_default();
        let links = fanart.children_named("thumb").map(Element::text).filter(|link| !link.is_empty());
        let links = links.map(|link| if link.contains("://") { link } else { format!("{base}{link}") });
        let links = links.chain([fanart.text()]).filter_map(web_url);
        let left = MAX_FANART_LINKS.saturating_sub(found.len());
        found.extend(links.take(left).map(|url| ArtworkUrl { kind: ArtworkKind::Fanart, season: None, url }));
    }
    found
}

fn kind(thumb: &Element, plain: ArtworkKind) -> Option<ArtworkKind> {
    let Some(aspect) = thumb.attribute("aspect") else { return Some(plain) };
    ASPECTS.iter().find(|(name, _)| aspect.eq_ignore_ascii_case(name)).map(|(_, kind)| *kind)
}

fn web_url(text: String) -> Option<String> {
    (text.starts_with("https://") || text.starts_with("http://")).then_some(text)
}

pub fn write(root: &mut Element, artwork: &[ArtworkUrl], existing: Option<&Element>, options: &WriteOptions) {
    if !options.artwork_urls {
        return;
    }
    if artwork.is_empty() {
        keep(root, existing, |_| true);
        return;
    }
    for image in artwork.iter().filter(|image| !is_fanart(image)) {
        let mut thumb = Element::with_text("thumb", &image.url);
        if let Some((aspect, _)) = ASPECTS.iter().find(|(_, kind)| *kind == image.kind) {
            thumb = thumb.with_attribute("aspect", aspect);
        }
        if let Some(season) = image.season {
            thumb = thumb.with_attribute("type", "season").with_attribute("season", &season.to_string());
        }
        root.push(thumb);
    }
    keep(root, existing, |element| element.is("thumb") && kind(element, ArtworkKind::Thumb).is_none());
    let mut fanart = Element::new("fanart");
    for image in artwork.iter().filter(|image| is_fanart(image)) {
        fanart.push_text("thumb", &image.url);
    }
    if !fanart.nodes.is_empty() {
        root.push(fanart);
    }
}

fn is_fanart(image: &ArtworkUrl) -> bool {
    matches!(image.kind, ArtworkKind::Fanart | ArtworkKind::Extrafanart)
}

fn keep(root: &mut Element, existing: Option<&Element>, wanted: impl Fn(&Element) -> bool) {
    let images = existing.into_iter().flat_map(Element::children);
    for image in images.filter(|child| OWN.iter().any(|name| child.is(name)) && wanted(child)) {
        root.push(image.clone());
    }
}
