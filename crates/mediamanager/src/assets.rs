//! The app's asset source: own assets first, then the bundled Lucide icons. Everything is compiled into the binary.

use std::borrow::Cow;

use gpui_kit::assets::AllAssets;
use gpui_kit::{AssetSource, Result, SharedString};

/// Asset path and bytes; the files live in `crates/mediamanager/assets/`.
const OWN: &[(&str, &[u8])] = &[("icon/app.svg", include_bytes!("../assets/icon/app.svg"))];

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
