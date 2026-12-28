//! The app's asset source: own assets first, then the bundled Lucide icons. Everything is compiled into the binary.

use std::borrow::Cow;

use gpui_kit::assets::AllAssets;
use gpui_kit::{AssetSource, Result, SharedString};

/// Asset path and bytes; the files live in `crates/mediamanager/assets/`.
const OWN: &[(&str, &[u8])] = &[
    ("icon/app.svg", include_bytes!("../assets/icon/AppIcon.svg")),
    ("icons/box-set.svg", include_bytes!("../assets/icons/box-set.svg")),
    ("icons/case.svg", include_bytes!("../assets/icons/case.svg")),
    ("icons/gap.svg", include_bytes!("../assets/icons/gap.svg")),
    ("icons/sleeve.svg", include_bytes!("../assets/icons/sleeve.svg")),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match OWN.iter().find(|(name, _)| *name == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names = AllAssets.list(path)?;
        names.extend(OWN.iter().filter(|(name, _)| name.starts_with(path)).map(|(name, _)| (*name).into()));
        Ok(names)
    }
}

/// Every font the app ships, for GPUI and for the SVG renderer.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/MonaSans-Regular.ttf"),
    include_bytes!("../assets/fonts/MonaSans-Medium.ttf"),
    include_bytes!("../assets/fonts/MonaSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/MonaSans-Bold.ttf"),
    include_bytes!("../assets/fonts/MonaSansCondensed-SemiBold.ttf"),
    include_bytes!("../assets/fonts/MonaSansSemiCondensed-ExtraBold.ttf"),
    include_bytes!("../assets/fonts/B612-Regular.ttf"),
    include_bytes!("../assets/fonts/B612-Bold.ttf"),
    include_bytes!("../assets/fonts/BowlbyOne-Regular.ttf"),
    include_bytes!("../assets/fonts/Federo-Regular.ttf"),
    include_bytes!("../assets/fonts/LondrinaSolid-Black.ttf"),
];
