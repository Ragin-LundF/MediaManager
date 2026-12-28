//! Renders SVG with the bundled fonts. GPUI's own renderer only knows system fonts.

use std::sync::{Arc, LazyLock};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, fontdb};

use crate::assets;

/// The bundled fonts first, then the system's for scripts they lack. Loading takes a moment, so render on a worker.
static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    for font in assets::FONTS {
        fonts.load_font_data(font.to_vec());
    }
    fonts.load_system_fonts();
    Arc::new(fonts)
});

pub fn parse(svg: &str) -> Result<usvg::Tree, usvg::Error> {
    let options = usvg::Options { fontdb: Arc::clone(&FONTS), ..Default::default() };
    usvg::Tree::from_str(svg, &options)
}

/// Fills `width` x `height` pixels, premultiplied RGBA. `None` for an empty size.
pub fn rasterize(tree: &usvg::Tree, width: u32, height: u32) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    #[expect(clippy::cast_precision_loss, reason = "image sizes are far below 2^24")]
    let scale = Transform::from_scale(width as f32 / tree.size().width(), height as f32 / tree.size().height());
    resvg::render(tree, scale, &mut pixmap.as_mut());
    Some(pixmap)
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Width of one line at a font size of 100, `None` for text without any glyph. Takes about a millisecond.
pub fn text_width(family: &str, weight: u16, text: &str) -> Option<f32> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><text font-family="{family}" font-weight="{weight}" font-size="100">{}</text></svg>"#,
        escape(text)
    );
    let tree = parse(&svg).ok()?;
    tree.root().has_children().then(|| tree.root().abs_bounding_box().right())
}
