//! A copy of the library to take along: one file with the database, and small copies of its images in subfolders.
//!
//! The app keeps the copy up to date (`write`, `keep`) and never changes it when it opens one (`open`). Nothing but
//! images with a name of [`image_name`] and its own unfinished files is ever removed from the folder.

mod folder;
mod id;
mod keep;
mod open;
mod write;

use std::path::{Path, PathBuf};

use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::rows::ImageRef;
use mm_domain::settings::Settings;
use serde::{Deserialize, Serialize};

pub use folder::{OfflineFolder, OfflineState, has_library};
pub(crate) use id::{forget_id, is_own};
pub(crate) use open::Offline;

/// The database with [`About`], as a backup.
const LIBRARY: &str = "library.mmoffline";
const IMAGES: &str = "images";
/// As the thumbnails of the app.
const ENDINGS: [&str; 2] = ["jpg", "png"];
/// File ids per subfolder.
const PER_FOLDER: i64 = 1000;

/// Goes along with the database.
#[derive(Serialize, Deserialize)]
struct About {
    /// In seconds. The time of the file is another one after it was copied.
    written: i64,
    looks: String,
}

/// Nothing that leads to a server, starts a program or says where tools are.
fn reduced(settings: &Settings) -> Settings {
    Settings {
        appearance: settings.appearance.clone(),
        default_profile: settings.default_profile.clone(),
        ..Settings::default()
    }
}

/// Where an image is in the folder. Made of numbers only: the database can be from somebody else.
fn image_name(image: ImageRef, ending: &str) -> Option<PathBuf> {
    let id = image.file_id.0;
    (id >= 0).then(|| format!("{IMAGES}/{:04}/{id}-{}.{ending}", id / PER_FOLDER, image.modified.0).into())
}

/// The other way round. `None` for everything that has another name than the app would give it.
fn parse_image(folder: &str, name: &str) -> Option<ImageRef> {
    let (numbers, ending) = name.rsplit_once('.').filter(|(_, ending)| ENDINGS.contains(ending))?;
    let (id, modified) = numbers.split_once('-')?;
    let image = ImageRef { file_id: MediaFileId(id.parse().ok()?), modified: Timestamp(modified.parse().ok()?) };
    (image_name(image, ending)? == Path::new(IMAGES).join(folder).join(name)).then_some(image)
}

/// The copy of an image in an offline library.
pub(crate) fn image_in(folder: &Path, image: ImageRef) -> Option<PathBuf> {
    let names = ENDINGS.iter().filter_map(|ending| image_name(image, ending));
    names.map(|name| folder.join(name)).find(|path| path.symlink_metadata().is_ok_and(|file| file.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_the_app_gives_itself_are_its_images() {
        for (id, modified) in [(0, 0), (7, -5), (12_034, 1_735_400_000), (12_345_678, 1)] {
            let image = ImageRef { file_id: MediaFileId(id), modified: Timestamp(modified) };
            let name = image_name(image, "jpg").unwrap();
            let part = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_owned();
            assert_eq!(parse_image(&part(name.parent().unwrap()), &part(&name)), Some(image));
        }
        let foreign = [
            ("0012", "holiday.jpg"),
            ("0012", "12034.jpg"),
            ("0012", "12034-1.jpeg"),
            ("0012", "12034-1.JPG"),
            ("0012", "012034-1.jpg"),
            ("0012", "+12034-1.jpg"),
            ("0012", "12034-1 copy.jpg"),
            ("0012", "._12034-1.jpg"),
            ("0011", "12034-1.jpg"),
            ("12", "12034-1.jpg"),
            ("0000", "-1-1.jpg"),
        ];
        for (folder, name) in foreign {
            assert_eq!(parse_image(folder, name), None, "{folder}/{name}");
        }
    }
}
