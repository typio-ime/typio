//! CPU rasteriser for language text badges into SNI ARGB32 pixmaps.
//!
//! Uses the shared `optics-text` and `optics-gfx` CPU-canvas stack, the same
//! text backend as the candidate panel.

use optics_gfx::{Canvas, CanvasPassOptions, Encoder, rgba};
use optics_text::{Style, Text};

/// One rasterised badge bitmap at a single size. `argb` is `width*height`
/// pixels, 4 bytes each, big-endian ARGB32 (SNI byte order: `[A, R, G, B]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadgePixmap {
    pub width: i32,
    pub height: i32,
    pub argb: Vec<u8>,
}

/// Outline contour radius for the badge glyphs, in logical pixels.
///
/// Preserves the previous appearance: the old hand-rolled ring drew the glyph
/// nine times at ±1 px offsets. `Text::record_outlined` dilates over the same
/// eight directions but normalises the diagonals to 0.707·width, so the
/// requested width is the contour radius rather than growing by √2 at the
/// corners.
const BADGE_OUTLINE_WIDTH: f32 = 1.0;

fn color_rgba(rgb: u32, a: u8) -> u32 {
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    rgba(r, g, b, a)
}

pub fn render(text: &str, sizes: &[u32], fg_rgb: u32) -> Vec<BadgePixmap> {
    if text.is_empty() || sizes.is_empty() {
        return Vec::new();
    }

    let Ok(text_ctx) = Text::measure_only() else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(sizes.len());
    for &size in sizes {
        if size == 0 {
            continue;
        }

        let Ok(mut canvas) = Canvas::new_cpu(size, size, 1.0) else {
            continue;
        };

        let style = Style::new(size as f32 * 0.75, color_rgba(fg_rgb, 255));
        let m = text_ctx.measure(text, &style);

        // Center the text
        let x = (size as f32 - m.width) / 2.0;
        let y = (size as f32 - m.height) / 2.0;

        let Ok(mut encoder) = Encoder::new() else {
            continue;
        };
        // Outline plus foreground in one call. The text recorder dilates the
        // glyph coverage over eight normalised directions *before* drawing the
        // foreground pass, so the outline can never darken the glyph itself.
        if text_ctx
            .record_outlined(
                &mut encoder,
                x,
                y,
                text,
                &style,
                color_rgba(0x000000, 255),
                BADGE_OUTLINE_WIDTH,
            )
            .is_err()
        {
            continue;
        }
        let Ok(display_list) = encoder.finish() else {
            continue;
        };

        let Ok(session) = canvas.begin_session(
            (),
            CanvasPassOptions {
                clear: Some(rgba(0, 0, 0, 0)),
                ..Default::default()
            },
        ) else {
            continue;
        };
        if session.submit_display_list(&display_list).is_err() || session.end().is_err() {
            continue;
        }

        let Some((w, h, stride, pixels)) = canvas.read_pixels() else {
            continue;
        };
        if w == 0 || h == 0 {
            continue;
        }

        // Convert from RGBA8 (premultiplied) to ARGB32 big-endian
        let mut argb = vec![0u8; (w * h * 4) as usize];
        let mut any_coverage = false;

        for row in 0..(h as usize) {
            for col in 0..(w as usize) {
                let src_idx = row * (stride as usize) + col * 4;
                let dst_idx = (row * (w as usize) + col) * 4;
                let r = pixels[src_idx];
                let g = pixels[src_idx + 1];
                let b = pixels[src_idx + 2];
                let a = pixels[src_idx + 3];

                if a > 0 {
                    any_coverage = true;
                }

                // SNI wants ARGB32 big endian ([A, R, G, B])
                argb[dst_idx] = a;
                argb[dst_idx + 1] = r;
                argb[dst_idx + 2] = g;
                argb[dst_idx + 3] = b;
            }
        }

        if any_coverage {
            out.push(BadgePixmap {
                width: w as i32,
                height: h as i32,
                argb,
            });
        }
    }

    if out.len() != sizes.len() {
        // Partial coverage: the caller treats an incomplete ladder as "no
        // badge" (icon fallback). RAII releases `text_ctx` on every path.
        return Vec::new();
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_coverage(p: &BadgePixmap) -> bool {
        p.argb.chunks_exact(4).any(|px| px[0] != 0)
    }

    #[test]
    fn rejects_bad_input() {
        assert!(render("", &[22], 0xFFFFFF).is_empty());
    }

    #[test]
    fn partial_ladder_releases_text_context() {
        // A size-0 entry produces no pixmap, so `out.len() != sizes.len()`
        // and render returns early via the partial-coverage path. Run it
        // repeatedly: under valgrind/LSAN, RAII cleanup must report zero
        // definite leaks across iterations.
        for _ in 0..8 {
            assert!(render("EN", &[0, 22, 0], 0xFFFFFF).is_empty());
        }
    }

    #[test]
    fn renders_latin_badge() {
        let sizes = [22u32, 44];
        let out = render("EN", &sizes, 0xFFFFFF);
        if out.is_empty() {
            eprintln!("no covering font for Latin in this env — skipping");
            return;
        }
        assert_eq!(out.len(), 2);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.width, sizes[i] as i32);
            assert_eq!(p.height, sizes[i] as i32);
            assert_eq!(p.argb.len(), (sizes[i] * sizes[i] * 4) as usize);
            assert!(has_coverage(p), "size {} produced no coverage", sizes[i]);
        }
    }

    #[test]
    fn renders_cjk_badge_when_font_present() {
        let out = render("中", &[44], 0xFFFFFF);
        if out.is_empty() {
            eprintln!("no covering CJK font in this env — skipping");
            return;
        }
        assert_eq!(out.len(), 1);
        assert!(has_coverage(&out[0]));
    }
}
