//! SVG pictures: parsed once, drawn at any transform. Text in them uses the built-in font,
//! so a picture looks the same on every machine.

use std::sync::{Arc, OnceLock};

use resvg::usvg;

use crate::{Canvas, Transform};

/// A parsed SVG picture. Cheap to clone.
#[derive(Clone)]
pub struct Svg {
    tree: Arc<usvg::Tree>,
}

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(epaint_default_fonts::HACK_REGULAR.to_vec());
        db.set_sans_serif_family("Hack");
        db.set_serif_family("Hack");
        db.set_monospace_family("Hack");
        Arc::new(db)
    })
    .clone()
}

impl Svg {
    /// Parses SVG markup (`<svg ...>...</svg>`).
    pub fn parse(markup: &str) -> Result<Svg, String> {
        let opt = usvg::Options { fontdb: fonts(), font_family: "Hack".to_string(), ..usvg::Options::default() };
        usvg::Tree::from_str(markup, &opt).map(|t| Svg { tree: Arc::new(t) }).map_err(|e| format!("svg not readable: {e}"))
    }

    /// Its own size, from the `width`/`height` or `viewBox` of the markup.
    pub fn size(&self) -> (f32, f32) {
        let s = self.tree.size();
        (s.width(), s.height())
    }

    /// Draws it with its top-left at the origin of `tf`, at its own size.
    pub fn draw(&self, cv: &mut Canvas, tf: Transform) {
        resvg::render(&self.tree, tf.into(), &mut cv.pixmap_mut().as_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_measures_and_draws() {
        let s = Svg::parse(r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#).unwrap();
        assert_eq!(s.size(), (20.0, 10.0));
        let mut cv = Canvas::new(20, 10);
        s.draw(&mut cv, Transform::IDENTITY);
        assert!(cv.to_rgba().chunks(4).any(|p| p[0] > 200 && p[1] < 50));
        assert!(Svg::parse("not svg").is_err());
    }
}
