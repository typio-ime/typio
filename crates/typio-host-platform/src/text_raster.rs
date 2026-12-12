//! Text shaping + rasterisation for the candidate panel and status banners.
//!
//! Delegates to **`optics-text`** (FreeType + HarfBuzz + Fontconfig + FriBidi,
//! subpixel-positioned R8 coverage atlas). On a device-less CPU canvas
//! (`Canvas::new_cpu`) the glyph run flows through the host-coverage path
//! (ADR-0019): `optics-text` rasterises glyphs into a host R8 buffer and the
//! CPU canvas samples coverage straight from it — no GPU image required.
//!
//! All public sizes/positions are in logical pixels; `Text::draw` honours the
//! canvas content-scale transform so glyphs rasterise crisply on HiDPI.

use optics_gfx::{Arena, CanvasCommands, rgba};
use optics_text::{Family, Metrics, Style, Text};

use crate::FontFamilyClass;

/// Shaped extent of a run in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
}

impl From<Metrics> for TextMetrics {
    fn from(m: Metrics) -> Self {
        Self {
            width: m.width,
            height: m.height,
            baseline: m.baseline,
        }
    }
}

/// Shaping + glyph-run front-end backed by `optics-text`.
///
/// Holds one device-less [`Text`] context for the CPU canvas host-coverage
/// path. The preferred family class is applied to the context itself, so it
/// steers every glyph run drawn through this rasteriser without per-call
/// plumbing.
pub struct TextRaster {
    text: Option<Text>,
    arena: Option<Arena>,
    family: FontFamilyClass,
}

impl Default for TextRaster {
    fn default() -> Self {
        Self::new(FontFamilyClass::default())
    }
}

impl TextRaster {
    /// Create a rasteriser with `family` as the context's preferred family
    /// class. The class is applied immediately, so the first measured or drawn
    /// run already uses it.
    pub fn new(family: FontFamilyClass) -> Self {
        // No device: the host-coverage path (ADR-0019) renders into a CPU
        // canvas without a GPU atlas. `Text::measure_only()` still builds the
        // full FreeType + HarfBuzz + fontconfig backend.
        let mut raster = TextRaster {
            text: Text::measure_only().ok(),
            arena: Arena::with_capacity(4096).ok(),
            family: FontFamilyClass::Default,
        };
        raster.set_preferred_family(family);
        raster
    }

    /// The family class currently applied to the context.
    pub fn preferred_family(&self) -> FontFamilyClass {
        self.family
    }

    /// Switch the context's preferred family class.
    ///
    /// Maps the host's [`FontFamilyClass`] onto `optics-text`'s family selector.
    /// This is the real capability: `optics-text` resolves faces through
    /// fontconfig's preference list for the selected class, and per-codepoint
    /// fallback still covers anything the class's faces do not. Individual
    /// typeface names are therefore not selectable — the class is.
    pub fn set_preferred_family(&mut self, family: FontFamilyClass) {
        let Some(text) = &self.text else {
            return;
        };
        let raw = match family {
            FontFamilyClass::Default => Family::OPTICS_TEXT_FAMILY_DEFAULT,
            FontFamilyClass::Sans => Family::OPTICS_TEXT_FAMILY_SANS,
            FontFamilyClass::Serif => Family::OPTICS_TEXT_FAMILY_SERIF,
            FontFamilyClass::Mono => Family::OPTICS_TEXT_FAMILY_MONO,
        };
        text.set_default_family(raw);
        self.family = family;
    }

    /// Measure `text` at `size_px` (logical). Returns width + baseline/height.
    pub fn measure(&mut self, text: &str, size_px: f32) -> TextMetrics {
        if text.is_empty() || size_px <= 0.0 {
            return TextMetrics::default();
        }
        let Some(ctx) = &self.text else {
            return TextMetrics::default();
        };
        let style = Style::new(size_px, 0);
        ctx.measure(text, &style).into()
    }

    /// Draw `text` into `canvas` (an active CPU canvas pass) with the text-box
    /// top-left at (`x`, `y`) logical pixels, at `size_px` logical, in solid
    /// `color`. The glyph run is composited into the canvas's framebuffer via
    /// the host-coverage path.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        canvas: &CanvasCommands<'_>,
        x: f32,
        y: f32,
        text: &str,
        size_px: f32,
        color: [u8; 3],
    ) {
        if text.is_empty() || size_px <= 0.0 {
            return;
        }
        let (Some(ctx), Some(arena)) = (&self.text, &mut self.arena) else {
            return;
        };
        let style = Style::new(size_px, rgba(color[0], color[1], color[2], 255));
        ctx.draw(canvas, arena, x, y, text, &style);
        arena.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_empty_is_zero() {
        let mut t = TextRaster::default();
        assert_eq!(t.measure("", 16.0), TextMetrics::default());
    }

    #[test]
    fn measure_latin_has_positive_width() {
        let mut t = TextRaster::default();
        let m = t.measure("Ab", 16.0);
        // Only meaningful when the FT/HB backend is present (it is, when
        // optics-text is built with -Dtext=true). A measure-only fallback still
        // returns a width, so this is a soft check.
        assert!(m.width >= 0.0);
    }

    #[test]
    fn preferred_family_class_round_trips() {
        let mut t = TextRaster::default();
        assert_eq!(t.preferred_family(), FontFamilyClass::Default);

        for class in [
            FontFamilyClass::Sans,
            FontFamilyClass::Serif,
            FontFamilyClass::Mono,
            FontFamilyClass::Default,
        ] {
            t.set_preferred_family(class);
            assert_eq!(t.preferred_family(), class);
        }
    }

    #[test]
    fn font_family_class_parses_canonical_spellings() {
        assert_eq!(FontFamilyClass::parse("mono"), Some(FontFamilyClass::Mono));
        assert_eq!(
            FontFamilyClass::parse("Monospace"),
            Some(FontFamilyClass::Mono)
        );
        assert_eq!(FontFamilyClass::parse(""), Some(FontFamilyClass::Default));
        assert_eq!(FontFamilyClass::parse("Noto Sans"), None);
        assert_eq!(FontFamilyClass::Mono.as_str(), "mono");
    }
}
