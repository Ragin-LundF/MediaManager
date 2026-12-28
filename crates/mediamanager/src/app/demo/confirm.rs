//! Invented file changes for the question before files are written.

use std::path::Path;

use gpui_kit::App;
use mm_app::{FileChangeKind, WritePreview};
use mm_domain::ids::{ItemRef, LibraryId};

use super::movie::PLOTS;
use crate::app::i18n;
use crate::app::library_data::LibraryData;
use crate::app::title::Title;

/// What matching this title would do.
pub fn one(item: ItemRef, preview: &WritePreview, cx: &App) {
    if let Some((_, title)) = LibraryData::global(cx).find(item) {
        add(title, 0, preview);
    }
}

/// What writing the first titles of a library would do.
pub fn many(library: LibraryId, count: usize, preview: &WritePreview, cx: &App) {
    let shelf = LibraryData::global(cx).shelf(library);
    let titles = shelf.iter().flat_map(|shelf| shelf.titles.iter()).take(count);
    titles.enumerate().for_each(|(index, title)| add(title, index, preview));
}

fn add(title: &Title, index: usize, preview: &WritePreview) {
    let (name, year) = (title.name(), title.year().unwrap_or(1984));
    let base = format!("{name} ({year})");
    let folder = Path::new(&base);
    let plots = PLOTS.map(|plot| plot[usize::from(i18n::is_german())]);
    let nfo = |plot: &str, rating: &str, tag: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<movie>\n  <title>{name}</title>\n  <year>{year}</year>\n  \
             <plot>{plot}</plot>\n  <runtime>104</runtime>\n  <genre>Drama</genre>\n  <genre>Mystery</genre>\n{tag}  \
             <studio>Harbour Light</studio>\n  <country>IS</country>\n  <rating>{rating}</rating>\n  \
             <watched>false</watched>\n</movie>\n"
        )
    };
    let old = nfo(plots[0], "7.1", "");
    let new = nfo(plots[1], "7.4", "  <tag>Seaside</tag>\n");
    let is_new = index % 3 == 1;
    let kind = || if is_new { FileChangeKind::New } else { FileChangeKind::Replaced };
    let texts = Some(((!is_new).then_some(old.as_str()), new.as_str()));
    preview.add_sample(name, &folder.join(format!("{base}.nfo")), kind(), texts);
    preview.add_sample(name, &folder.join("poster.jpg"), kind(), None);
    preview.add_sample(name, &folder.join("fanart.jpg"), FileChangeKind::New, None);
}
