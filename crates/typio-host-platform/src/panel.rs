//! Candidate panel — Optics gfx CPU (software) rendering + host-managed SHM buffer.
//!
//! `optics-gfx`'s CPU-backed canvas (`optics_gfx_canvas_create` with the CPU backend)
//! rasterises the panel background, selection highlight and text on the host — no Vulkan device, surface,
//! swapchain or dma-buf. Text is shaped by `optics-text` and drawn into the same
//! canvas pass via the host-coverage glyph path (ADR-0019). The composited
//! RGBA8 framebuffer returned from `optics_gfx_canvas_cpu_pixels` is byte-swapped
//! into a host-owned `wl_shm` `wl_buffer` (RGBA→ARGB8888) and attached to the
//! popup `wl_surface`.
//!
//! ```text
//! optics gfx CPU canvas (bg + highlight + text)  →  optics_gfx_canvas_cpu_pixels (RGBA8 premul)
//!   → present_shm: RGBA→ARGB8888 (byte-swap) straight into a free ShmBuffer
//!     → wl_surface.attach + damage + commit (raw FFI, returns instantly)
//! ```

use std::collections::hash_map::DefaultHasher;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::ptr;
use std::time::Instant;

use gfx_sys::{
    optics_gfx_canvas, optics_gfx_canvas_begin, optics_gfx_canvas_cpu_pixels,
    optics_gfx_canvas_create, optics_gfx_canvas_end, optics_gfx_canvas_release,
    optics_gfx_color_rgba, optics_gfx_error_info, optics_gfx_get_last_error, optics_gfx_rect,
    optics_gfx_result,
};
use optics_gfx::sys as gfx_sys;
use wayland_client::protocol::wl_shm;
use wayland_client::{Proxy, QueueHandle};
use wayland_sys::{
    client::{wl_proxy, wl_proxy_marshal_array},
    common::wl_argument,
};

use crate::PanelFontConfig;
use crate::protocols::viewporter::wp_viewport::WpViewport;
use crate::text_raster::{TextMetrics, TextRaster};

/// Open a Panel CPU pass that *clears* to transparent.
///
/// The pass must clear, not merely load. `optics_gfx_canvas_begin(canvas, NULL)`
/// selects the "load" path: the CPU backend leaves the existing float
/// framebuffer untouched, and `ensure_canvas` keeps one canvas alive across
/// resizes, so whatever was drawn last frame survives into this one.
///
/// The opaque panel body only paints `content_w_logical - 2` wide, while the
/// framebuffer is the *retained* (quantised) extent, which is usually larger.
/// Without a clear, the previous frame's pixels outside the new body — and,
/// because the previous body's 8 px corner arcs were transparent, its **corner
/// arcs blended over the new body's corners** — are composited to the
/// compositor. The visible symptom is a panel whose right side is square
/// instead of rounded once the buffer has ever been wider than the current
/// content, and vertical remnants at the bottom once the panel gets shorter.
///
/// Clearing to transparent (not to the panel body colour) is deliberate: the
/// corner arcs must stay transparent so the rounded geometry actually reaches
/// the compositor, and the body fill then draws over the cleared interior.
///
/// # Safety
/// `canvas` must be a live CPU canvas that is not already recording.
unsafe fn begin_panel_pass(canvas: *mut optics_gfx_canvas) -> bool {
    // SAFETY: the caller guarantees a live, non-recording CPU canvas; the
    // colour is a value type and `pass` outlives the `optics_gfx_canvas_begin` call.
    unsafe {
        let clear = optics_gfx_color_rgba(0, 0, 0, 0);
        let pass = gfx_sys::optics_gfx_canvas_pass_desc {
            type_: gfx_sys::optics_gfx_struct_type::OPTICS_GFX_TYPE_CANVAS_PASS_DESC,
            clear_color: &clear,
            // The Panel repaints its whole extent on every composition change.
            // Optics's v0.0.75+ damage vocabulary distinguishes "the whole
            // destination is new" (`clear_extent`) from an empty damage set,
            // so state the intent instead of relying on the inference.
            clear_extent: true,
            ..Default::default()
        };
        gfx_result_is_ok(optics_gfx_canvas_begin(canvas, &pass))
    }
}

/// Draw a filled rounded rectangle through Optics gfx's geometry/brush API.
///
/// # Safety
/// `canvas` must be live with an open CPU pass.
unsafe fn draw_rounded_background(
    canvas: *mut optics_gfx_canvas,
    rect: optics_gfx_rect,
    radius: f32,
    color: gfx_sys::optics_gfx_color,
) {
    let mut geometry = gfx_sys::optics_gfx_geometry {
        kind: gfx_sys::optics_gfx_geom_kind::OPTICS_GFX_GEOM_RRECT,
        ..Default::default()
    };
    geometry.__bindgen_anon_1.rrect = gfx_sys::optics_gfx_geom_rrect_data {
        rect,
        radii: gfx_sys::optics_gfx_corner_radii {
            tl: radius,
            tr: radius,
            br: radius,
            bl: radius,
        },
        curvature: 0.0,
    };
    let mut brush = gfx_sys::optics_gfx_brush {
        kind: gfx_sys::optics_gfx_brush_kind::OPTICS_GFX_BRUSH_SOLID,
        opacity: 1.0,
        ..Default::default()
    };
    brush.__bindgen_anon_1.solid = gfx_sys::optics_gfx_brush_solid_data { color };
    let opts = gfx_sys::optics_gfx_canvas_draw_geometry_opts {
        geom: &geometry,
        brush: &brush,
    };
    unsafe { gfx_sys::optics_gfx_canvas_draw_geometry(canvas, &opts) };
}

/// Framebuffer width quantum when exact cropping is available through viewporter.
const SURFACE_WIDTH_QUANTUM: u32 = 64;
/// Framebuffer height quantum under the same bounded-retention policy.
const SURFACE_HEIGHT_QUANTUM: u32 = 32;
const PANEL_PADDING: f32 = 8.0;
const PANEL_ROW_HEIGHT: f32 = 24.0;
/// Lower bound for the candidate-row height fold when no text is measured.
/// Kept as the legacy default size; the actual draw size comes from the
/// panel font config.
const CANDIDATE_FONT_SIZE: f32 = 16.0;
const CANDIDATE_ITEM_X_PADDING: f32 = 5.0;
const CANDIDATE_ITEM_GAP: f32 = 8.0;
const CANDIDATE_NUMBER_GAP: f32 = 4.0;

const BANNER_PADDING: f32 = 10.0;

const TEXT_COLOR: [u8; 3] = [240, 240, 240];
const NUMBER_COLOR: [u8; 3] = [145, 145, 152];
const CANDIDATE_ROW_EXTRA_LEADING: f32 = 4.0;

/// Hard cap on the candidate-row extent, in *logical* pixels.
///
/// This is a trust boundary, not a layout preference. The panel width is
/// derived from engine-supplied candidate strings, and the engine protocol
/// permits multi-megabyte replies; without a cap a buggy or hostile engine
/// could imply a multi-gigabyte `fallocate`+`mmap` attempt per frame (the
/// failure is contained, but the attempted allocation itself is unbounded)
/// and, short of that, an arbitrarily expensive CPU clear/downsample/copy
/// per keystroke. 16k logical px ≈ 4k-6k CJK candidates — far beyond any
/// real page, and ≈64 MiB of ARGB8888 at 1× scale, which is the most the
/// panel may ever cost.
const MAX_PANEL_LOGICAL_WIDTH: f32 = 16_384.0;
/// Hard cap on the panel height in logical pixels (single banner row today;
/// the cap exists so future multi-row layouts inherit a bound).
const MAX_PANEL_LOGICAL_HEIGHT: f32 = 4_096.0;
/// Drawn after the last visible candidate when the page was truncated by
/// the width cap, so the user can tell clipping happened.
const OVERFLOW_MARKER: &str = "⋯";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LayoutCacheKey {
    scale_bits: u32,
    candidate_count: usize,
    content_hash: u64,
}

impl LayoutCacheKey {
    fn new(candidates: &[String], scale: f32) -> Self {
        let mut hasher = DefaultHasher::new();
        for candidate in candidates {
            candidate.hash(&mut hasher);
        }
        Self {
            scale_bits: scale.to_bits(),
            candidate_count: candidates.len(),
            content_hash: hasher.finish(),
        }
    }
}

/// A candidate panel backed by Optics gfx software rendering and Wayland SHM.
pub struct Panel {
    canvas: *mut optics_gfx_canvas,
    canvas_w: u32,
    canvas_h: u32,
    canvas_scale: f32,
    text: TextRaster,
    width: u32,
    height: u32,
    scale: f32,
    /// Panel font configuration (family + size). Drives the candidate /
    /// number / banner sizes and the [`TextRaster`] primary family.
    font: PanelFontConfig,
    viewport: Option<WpViewport>,
    viewport_source_w_physical: u32,
    viewport_source_h_physical: u32,
    content_w_logical: i32,
    content_h_logical: i32,
    wl_surface: *mut c_void,
    shm_pool: Option<crate::panel_shm::ShmBufferPool>,
    last_layout_key: Option<LayoutCacheKey>,
    last_layout: Vec<(TextMetrics, TextMetrics)>,
    /// How many candidates the (width-capped) layout actually covers.
    /// Candidates at or beyond this index are not drawn; the draw pass
    /// renders an overflow marker instead. Always `<= last_layout.len()`.
    visible_candidates: usize,
    /// The exact banner text `prepare_banner` measured (after width-cap
    /// truncation), so the draw pass renders what was measured.
    banner_text: Option<String>,
    /// Whether the last `prepare_banner` truncated the label.
    banner_truncated: bool,
}

impl Panel {
    /// Create a panel that renders on the CPU via `optics-gfx` and presents through a
    /// host-managed `wl_shm` buffer on `wl_surface`.
    ///
    /// # Safety
    /// `wl_surface_ptr` must be a valid `*mut wl_surface` for the panel's lifetime.
    pub unsafe fn new_from_surface(
        wl_surface_ptr: *mut c_void,
        viewport: Option<WpViewport>,
        shm: Option<wl_shm::WlShm>,
        qh: QueueHandle<crate::input_method::InputMethodState>,
    ) -> Result<Self, String> {
        if wl_surface_ptr.is_null() {
            return Err("wl_surface is null".into());
        }

        Ok(Self {
            canvas: ptr::null_mut(),
            canvas_w: 0,
            canvas_h: 0,
            canvas_scale: 1.0,
            text: TextRaster::default(),
            width: 0,
            height: 0,
            scale: 1.0,
            font: PanelFontConfig::default(),
            viewport,
            viewport_source_w_physical: 0,
            viewport_source_h_physical: 0,
            content_w_logical: 0,
            content_h_logical: 0,
            wl_surface: wl_surface_ptr,
            shm_pool: shm
                .as_ref()
                .map(|s| crate::panel_shm::ShmBufferPool::new(s.clone(), qh.clone())),
            last_layout_key: None,
            last_layout: Vec::new(),
            visible_candidates: 0,
            banner_text: None,
            banner_truncated: false,
        })
    }

    pub fn set_scale(&mut self, scale: f32) {
        if (self.scale - scale).abs() < 0.01 {
            return;
        }
        self.scale = scale;
        self.invalidate_layout_cache();
    }

    /// Apply the current panel font configuration (family class + size). When
    /// the family class changes, the [`TextRaster`] context switches its
    /// fontconfig preference list; either way the layout cache is dropped so
    /// candidate/banner geometry is re-measured at the new size.
    pub fn set_font_config(&mut self, cfg: PanelFontConfig) {
        if self.font == cfg {
            return;
        }
        let family_changed = self.font.family != cfg.family;
        self.font = cfg;
        if family_changed {
            self.text.set_preferred_family(self.font.family);
        }
        self.invalidate_layout_cache();
    }

    /// Drop the cached per-candidate layout, forcing the next draw/size call to
    /// re-measure.
    pub fn invalidate_layout_cache(&mut self) {
        self.last_layout_key = None;
        self.last_layout.clear();
    }

    /// (Re)create the CPU canvas when framebuffer size or scale changed.
    fn ensure_canvas(&mut self) -> bool {
        if !self.canvas.is_null()
            && self.canvas_w == self.width
            && self.canvas_h == self.height
            && (self.canvas_scale - self.scale).abs() < 0.001
        {
            return true;
        }
        unsafe {
            if !self.canvas.is_null() {
                optics_gfx_canvas_release(self.canvas);
                self.canvas = ptr::null_mut();
            }
            let mut canvas: *mut optics_gfx_canvas = ptr::null_mut();
            let desc = gfx_sys::optics_gfx_canvas_desc {
                type_: gfx_sys::optics_gfx_struct_type::OPTICS_GFX_TYPE_CANVAS_DESC,
                backend: gfx_sys::optics_gfx_canvas_backend_kind::OPTICS_GFX_CANVAS_BACKEND_CPU,
                width: self.width.max(1),
                height: self.height.max(1),
                scale: self.scale.max(0.1),
                ..Default::default()
            };
            let r = optics_gfx_canvas_create(&desc, &mut canvas);
            if !gfx_result_is_ok(r) || canvas.is_null() {
                tracing::warn!(
                    target: "typio.panel.cpu",
                    error = %gfx_last_error_string("optics_gfx_canvas_create"),
                    "optics_gfx_canvas_create failed on resize"
                );
                return false;
            }
            self.canvas = canvas;
            self.canvas_w = self.width;
            self.canvas_h = self.height;
            self.canvas_scale = self.scale;
        }
        true
    }

    /// Draw the opaque rounded-rect panel body over the content rect (logical).
    ///
    /// # Safety
    /// `self.canvas` must be a live CPU canvas currently inside an
    /// `optics_gfx_canvas_begin` / `optics_gfx_canvas_end` pair.
    unsafe fn draw_panel_background(&mut self) {
        let w = self.content_w_logical as f32 - 2.0;
        let h = self.content_h_logical as f32 - 2.0;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let rect = optics_gfx_rect {
            x: 1.0,
            y: 1.0,
            w,
            h,
        };
        // SAFETY: the caller guarantees `self.canvas` is live and the CPU pass
        // is open; the colour is a value type.
        unsafe {
            let bg = optics_gfx_color_rgba(28, 28, 32, 255);
            draw_rounded_background(self.canvas, rect, 8.0, bg);
        }
    }

    /// Draw candidate strings with the selected one highlighted. Returns `true`
    /// iff a frame was actually attached to the surface.
    pub fn draw_candidates(
        &mut self,
        candidates: &[String],
        selected: usize,
        composition_seq: u64,
    ) -> bool {
        let trace_perf = tracing::enabled!(target: "typio.panel.perf", tracing::Level::TRACE);
        let frame_start = trace_perf.then(Instant::now);

        let layout_start = trace_perf.then(Instant::now);
        self.ensure_candidate_size(candidates);
        let layout_us = layout_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);

        let acquire_start = trace_perf.then(Instant::now);
        let Some(buffer_index) = self.acquire_shm_buffer() else {
            if trace_perf {
                tracing::trace!(
                    target: "typio.panel.perf",
                    composition_seq,
                    candidate_count = candidates.len(),
                    selected,
                    reason = "shm_unavailable",
                    "candidate panel frame skipped before draw"
                );
            }
            return false;
        };
        let acquire_us = acquire_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);

        if !self.ensure_canvas() {
            if trace_perf {
                tracing::trace!(
                    target: "typio.panel.perf",
                    composition_seq,
                    candidate_count = candidates.len(),
                    selected,
                    reason = "ensure_canvas_failed",
                    "candidate panel frame dropped before draw"
                );
            }
            return false;
        }

        let draw_start = trace_perf.then(Instant::now);

        // ── optics-gfx CPU pass: background + highlight + text (logical coords) ──
        // Text draws inside the pass via the text layer's host-coverage path
        // (ADR-0019); the canvas content-scale transform maps logical quads
        // onto physical pixels, so text uses logical coords like the fills.
        unsafe {
            if !begin_panel_pass(self.canvas) {
                return false;
            }
            self.draw_panel_background();
            let mut cx = PANEL_PADDING;
            let y = PANEL_PADDING;
            let row_height = candidate_row_height(&self.last_layout);
            let visible = self.visible_candidates.min(self.last_layout.len());
            for (i, _) in self.last_layout[..visible].iter().enumerate() {
                let (num_m, m) = self.last_layout[i];
                let iw =
                    CANDIDATE_ITEM_X_PADDING * 2.0 + num_m.width + CANDIDATE_NUMBER_GAP + m.width;
                if i == selected {
                    let hi = optics_gfx_color_rgba(56, 84, 160, 255);
                    draw_rounded_background(
                        self.canvas,
                        optics_gfx_rect {
                            x: cx,
                            y,
                            w: iw,
                            h: row_height,
                        },
                        4.0,
                        hi,
                    );
                }
                cx += iw + CANDIDATE_ITEM_GAP;
            }

            // Text pass (logical coords).
            let mut cx = PANEL_PADDING;
            let y = PANEL_PADDING;
            let row_height = candidate_row_height(&self.last_layout);
            for (i, candidate) in candidates[..visible].iter().enumerate() {
                let (num_m, m) = self.last_layout[i];
                let iw =
                    CANDIDATE_ITEM_X_PADDING * 2.0 + num_m.width + CANDIDATE_NUMBER_GAP + m.width;
                let text_top = y + (row_height - m.height).max(0.0) / 2.0;
                let number_top = text_top + m.baseline - num_m.baseline;
                let number_x = cx + CANDIDATE_ITEM_X_PADDING;
                let main_x = cx + CANDIDATE_ITEM_X_PADDING + num_m.width + CANDIDATE_NUMBER_GAP;

                let label = candidate_number_label(i);
                let number_str = std::str::from_utf8(&label).unwrap_or("");
                self.text.draw(
                    self.canvas,
                    number_x,
                    number_top,
                    number_str,
                    self.font.number_size_px(),
                    NUMBER_COLOR,
                );
                self.text.draw(
                    self.canvas,
                    main_x,
                    text_top,
                    candidate,
                    self.font.candidate_size_px(),
                    TEXT_COLOR,
                );
                cx += iw + CANDIDATE_ITEM_GAP;
            }
            // Overflow marker: candidates exist beyond the layout cap.
            if visible < candidates.len() {
                let m = self
                    .text
                    .measure(OVERFLOW_MARKER, self.font.candidate_size_px());
                let row_height = candidate_row_height(&self.last_layout);
                let text_top = y + (row_height - m.height).max(0.0) / 2.0;
                self.text.draw(
                    self.canvas,
                    cx,
                    text_top,
                    OVERFLOW_MARKER,
                    self.font.candidate_size_px(),
                    NUMBER_COLOR,
                );
            }
            optics_gfx_canvas_end(self.canvas);
        }
        let draw_us = draw_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);

        // Background + text are both baked into the canvas framebuffer now;
        // present_shm reads it straight out and byte-swaps into the SHM buffer.
        let present_start = trace_perf.then(Instant::now);
        let attached = self.present_shm(buffer_index);
        let present_us = present_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);

        if trace_perf {
            tracing::trace!(
                target: "typio.panel.perf",
                composition_seq,
                candidate_count = candidates.len(),
                selected,
                width = self.width,
                height = self.height,
                content_width_logical = self.content_w_logical,
                content_height_logical = self.content_h_logical,
                scale = self.scale,
                layout_us,
                acquire_us,
                draw_us,
                present_us,
                total_us = frame_start.map(|t| t.elapsed().as_micros()).unwrap_or(0),
                attached,
                "candidate panel frame"
            );
        }

        attached
    }

    /// Cached `(number_metrics, text_metrics)` per candidate (logical px),
    /// re-measured only when the candidate strings or scale change.
    ///
    /// The layout is capped to the candidates that fit within
    /// [`MAX_PANEL_LOGICAL_WIDTH`]; `visible_candidates` records how many
    /// that is. A page too wide for the cap renders its prefix plus an
    /// overflow marker instead of an unbounded framebuffer.
    fn ensure_candidate_layout(&mut self, candidates: &[String]) {
        let key = LayoutCacheKey::new(candidates, self.scale);
        if self.last_layout_key == Some(key) {
            return;
        }

        self.last_layout.clear();
        self.last_layout.reserve(candidates.len());
        for (i, candidate) in candidates.iter().enumerate() {
            let label = candidate_number_label(i);
            let number_str = std::str::from_utf8(&label).unwrap_or("");
            let num_m = self.text.measure(number_str, self.font.number_size_px());
            let m = self.text.measure(candidate, self.font.candidate_size_px());
            self.last_layout.push((num_m, m));
        }
        self.visible_candidates = visible_candidate_count(&self.last_layout);
        self.last_layout_key = Some(key);
    }

    /// Ensure the framebuffer is big enough for the candidate row.
    fn ensure_candidate_size(&mut self, candidates: &[String]) {
        self.ensure_candidate_layout(candidates);
        let layout = &self.last_layout;
        let mut total_width: f32 = PANEL_PADDING;
        for (num_m, m) in layout.iter() {
            let iw = CANDIDATE_ITEM_X_PADDING * 2.0 + num_m.width + CANDIDATE_NUMBER_GAP + m.width;
            total_width += iw + CANDIDATE_ITEM_GAP;
        }
        if !layout.is_empty() {
            total_width = total_width - CANDIDATE_ITEM_GAP + PANEL_PADDING;
        } else {
            total_width += PANEL_PADDING;
        }
        // The layout fold is capped by construction; clamp again as a
        // belt-and-braces guard against any future fold change.
        let total_width = total_width.min(MAX_PANEL_LOGICAL_WIDTH);

        let desired_width = (total_width as u32).max(10);
        let desired_height = ((PANEL_PADDING * 2.0 + candidate_row_height(layout)).ceil())
            .min(MAX_PANEL_LOGICAL_HEIGHT) as u32;
        let phys_width = (desired_width as f32 * self.scale).ceil() as u32;
        let phys_height = (desired_height as f32 * self.scale).ceil() as u32;
        self.apply_surface_size(
            phys_width,
            phys_height,
            desired_width as i32,
            desired_height as i32,
        );
    }

    /// Quantized framebuffer sizing shared by candidate and banner paths.
    ///
    /// With `wp_viewporter`, retain capacity across small content changes but
    /// shrink after a page needs no more than half of the current extent. This
    /// avoids resize churn without making one unusually wide candidate page
    /// determine every later CPU clear, downsample, and copy cost.
    fn apply_surface_size(
        &mut self,
        phys_width: u32,
        phys_height: u32,
        content_w_logical: i32,
        content_h_logical: i32,
    ) {
        if let Some(viewport) = self.viewport.as_ref() {
            self.width = retained_extent(self.width, phys_width, SURFACE_WIDTH_QUANTUM);
            self.height = retained_extent(self.height, phys_height, SURFACE_HEIGHT_QUANTUM);
            let current = ViewportMapping {
                source_w_physical: self.viewport_source_w_physical,
                source_h_physical: self.viewport_source_h_physical,
                destination_w_logical: self.content_w_logical,
                destination_h_logical: self.content_h_logical,
            };
            let desired = ViewportMapping {
                source_w_physical: phys_width,
                source_h_physical: phys_height,
                destination_w_logical: content_w_logical,
                destination_h_logical: content_h_logical,
            };
            if desired.differs_from(current) {
                viewport.set_source(0.0, 0.0, phys_width as f64, phys_height as f64);
                viewport.set_destination(content_w_logical, content_h_logical);
                self.viewport_source_w_physical = phys_width;
                self.viewport_source_h_physical = phys_height;
                self.content_w_logical = content_w_logical;
                self.content_h_logical = content_h_logical;
            }
        } else {
            self.width = phys_width;
            self.height = phys_height;
            self.content_w_logical = content_w_logical;
            self.content_h_logical = content_h_logical;
        }
    }

    /// Hide the panel by detaching its buffer.
    pub fn hide(&mut self) {
        unsafe {
            wl_surface_detach_and_commit(self.wl_surface);
        }
    }

    /// Drop compositor-held SHM-buffer state after a hard lifecycle boundary.
    ///
    /// In particular, a suspend/resume can strand `wl_buffer.release` events for
    /// popup buffers that were attached before sleep. If all cached buffers stay
    /// marked busy, later candidate selection changes are handled logically but
    /// every repaint is dropped. Resetting the pool makes the next frame allocate
    /// fresh buffers.
    pub fn reset_shm_pool(&mut self) {
        if let Some(pool) = self.shm_pool.as_mut() {
            if pool.all_busy() {
                tracing::debug!(
                    target: "typio.panel.shm",
                    buffer_count = pool.len(),
                    "resetting busy SHM buffer pool after lifecycle boundary"
                );
            }
            pool.reset();
        }
    }

    /// Select a free, correctly sized SHM buffer before doing CPU render work.
    ///
    /// Selection and presentation run synchronously on the single reactor
    /// thread, so no second acquisition can interleave before `present_shm`.
    fn acquire_shm_buffer(&mut self) -> Option<usize> {
        let Some(pool) = self.shm_pool.as_mut() else {
            tracing::debug!(target: "typio.panel.shm", "wl_shm is unavailable");
            return None;
        };
        match pool.acquire(self.width, self.height) {
            Ok(index) => Some(index),
            Err(crate::panel_shm::ShmAcquireError::Busy) => {
                tracing::debug!(
                    target: "typio.panel.shm",
                    width = self.width,
                    height = self.height,
                    buffer_count = pool.len(),
                    "shm buffer pool exhausted — skipping draw and retaining latest frame"
                );
                None
            }
            Err(crate::panel_shm::ShmAcquireError::Allocation(error)) => {
                tracing::warn!(
                    target: "typio.panel.shm",
                    width = self.width,
                    height = self.height,
                    %error,
                    "shm buffer allocation failed"
                );
                None
            }
        }
    }

    fn present_shm(&mut self, buffer_index: usize) -> bool {
        let trace_perf = tracing::enabled!(target: "typio.panel.perf", tracing::Level::TRACE);
        let present_start = trace_perf.then(Instant::now);
        let (width, height) = (self.width, self.height);
        let vp = self.viewport.is_some();
        let scale = self.scale;
        let ws = self.wl_surface;
        let canvas = self.canvas;

        let Some(pool) = self.shm_pool.as_mut() else {
            return false;
        };
        let Some(buf) = pool.get(buffer_index) else {
            tracing::error!(
                target: "typio.panel.shm",
                buffer_index,
                "reserved SHM buffer disappeared before present"
            );
            return false;
        };
        let dst = buf.pixels();
        let dst_len = buf.pixel_len();

        let read_start = trace_perf.then(Instant::now);
        let (mut w, mut h, mut stride) = (0u32, 0u32, 0u32);
        let px = unsafe { optics_gfx_canvas_cpu_pixels(canvas, &mut w, &mut h, &mut stride) };
        if px.is_null() {
            return false;
        }
        let read_pixels_us = read_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);

        let swap_start = trace_perf.then(Instant::now);
        unsafe {
            // Read the optics-gfx canvas framebuffer straight off the canvas and
            // byte-swap premultiplied RGBA8 → Wayland ARGB8888 (LE B,G,R,A)
            // in a single pass into the SHM backing store — no intermediate copy.
            let src_len = (h as usize) * (stride as usize);
            let src = std::slice::from_raw_parts(px, src_len);
            let dstm = std::slice::from_raw_parts_mut(dst, dst_len);
            let n = src_len.min(dst_len);
            let mut i = 0;
            while i + 4 <= n {
                dstm[i] = src[i + 2]; // B
                dstm[i + 1] = src[i + 1]; // G
                dstm[i + 2] = src[i]; // R
                dstm[i + 3] = src[i + 3]; // A
                i += 4;
            }
        }
        let swap_us = swap_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);
        buf.mark_busy();

        let attach_start = trace_perf.then(Instant::now);
        let desired_scale = if vp { 1 } else { scale as i32 };
        unsafe {
            wl_surface_set_buffer_scale(ws, desired_scale);
            wl_surface_attach_commit(
                ws,
                buf.wl_buffer().id().as_ptr() as *mut c_void,
                width,
                height,
            );
        }
        let attach_us = attach_start.map(|t| t.elapsed().as_micros()).unwrap_or(0);

        if trace_perf {
            tracing::trace!(
                target: "typio.panel.perf",
                width,
                height,
                scale,
                buffer_index,
                read_pixels_us,
                swap_us,
                attach_us,
                total_us = present_start.map(|t| t.elapsed().as_micros()).unwrap_or(0),
                "Panel present_shm"
            );
        }

        true
    }

    /// Draw a single centred status banner (indicator / voice). Returns `true`
    /// iff a frame was attached. Empty labels are ignored (`false`).
    pub fn draw_status_banner(&mut self, label: &str) -> bool {
        if label.is_empty() {
            return false;
        }
        let m = self.prepare_banner(label);
        // `prepare_banner` may have truncated the label to the width cap;
        // draw exactly the text it measured, not the raw engine string.
        let shown: String = if self.banner_truncated {
            self.banner_text
                .clone()
                .unwrap_or_else(|| label.to_string())
        } else {
            label.to_string()
        };
        let Some(buffer_index) = self.acquire_shm_buffer() else {
            return false;
        };
        if !self.ensure_canvas() {
            return false;
        }
        unsafe {
            if !begin_panel_pass(self.canvas) {
                return false;
            }
            self.draw_panel_background();

            // Text draws inside the pass (host-coverage path, logical coords).
            let text_y =
                BANNER_PADDING + (self.font.banner_size_px() * 1.3 - m.height).max(0.0) / 2.0;
            self.text.draw(
                self.canvas,
                BANNER_PADDING,
                text_y,
                &shown,
                self.font.banner_size_px(),
                TEXT_COLOR,
            );

            optics_gfx_canvas_end(self.canvas);
        }

        self.present_shm(buffer_index)
    }

    /// Measure a banner and ensure its framebuffer extent.
    ///
    /// A status banner is a short label; an over-long engine string is
    /// truncated at the width cap with a visible ellipsis rather than
    /// producing an unbounded framebuffer. The truncation is recorded in
    /// `banner_text` so the draw pass renders exactly what was measured.
    fn prepare_banner(&mut self, label: &str) -> TextMetrics {
        let ell = "…";
        let max_text_width = MAX_PANEL_LOGICAL_WIDTH - BANNER_PADDING * 2.0;
        let full = self.text.measure(label, self.font.banner_size_px());
        let owned;
        let shown: &str = if full.width <= max_text_width {
            label
        } else {
            // Find the longest char-boundary prefix that fits beside the
            // ellipsis. Monotone in prefix length, so a galloping search
            // costs O(log n) measures; each measure is a cached layout
            // lookup after the first pass, so this is cheap even for
            // pathological labels.
            let ell_m = self.text.measure(ell, self.font.banner_size_px());
            let budget = (max_text_width - ell_m.width).max(0.0);
            // Standard galloping search for the longest fitting prefix:
            // `cut` only advances while `label[..cut]` fits, and `step`
            // halves whenever a candidate overflows.
            let mut cut = 0usize;
            let mut step = label.len().max(1).next_power_of_two();
            while step > 0 {
                let mut next = cut + step;
                if next > label.len() {
                    next = label.len();
                }
                while next > 0 && next < label.len() && !label.is_char_boundary(next) {
                    next += 1;
                }
                if next >= label.len() {
                    step /= 2;
                    continue;
                }
                let w = self
                    .text
                    .measure(&label[..next], self.font.banner_size_px())
                    .width;
                if w <= budget {
                    cut = next;
                }
                step /= 2;
            }
            owned = format!("{}{}", &label[..cut], ell);
            owned.as_str()
        };
        let m = self.text.measure(shown, self.font.banner_size_px());
        self.banner_truncated = shown.len() != label.len();

        let desired_width = (BANNER_PADDING * 2.0 + m.width).max(10.0).ceil() as u32;
        let banner_row_height = BANNER_PADDING * 2.0 + self.font.banner_size_px() * 1.3;
        let desired_height = banner_row_height.ceil().min(MAX_PANEL_LOGICAL_HEIGHT) as u32;
        let phys_width = (desired_width as f32 * self.scale).ceil() as u32;
        let phys_height = (desired_height as f32 * self.scale).ceil() as u32;
        self.apply_surface_size(
            phys_width,
            phys_height,
            desired_width as i32,
            desired_height as i32,
        );
        m
    }
}

fn retained_extent(current: u32, required: u32, quantum: u32) -> u32 {
    let required = required.max(1);
    let quantized = required.div_ceil(quantum).saturating_mul(quantum);
    if current == 0 || required > current || required.saturating_mul(2) <= current {
        quantized
    } else {
        current
    }
}

/// How many candidates fit in one row within [`MAX_PANEL_LOGICAL_WIDTH`].
///
/// At least one candidate is always kept visible — an empty panel is worse
/// than a clipped one, and the first item alone can never imply a wider
/// framebuffer than the cap because `ensure_candidate_size` clamps the fold
/// afterwards. Split out as a pure function so the trust boundary is
/// unit-testable without a Wayland connection.
fn visible_candidate_count(layout: &[(TextMetrics, TextMetrics)]) -> usize {
    let mut total_width = PANEL_PADDING;
    for (i, (num_m, m)) in layout.iter().enumerate() {
        let iw = CANDIDATE_ITEM_X_PADDING * 2.0 + num_m.width + CANDIDATE_NUMBER_GAP + m.width;
        if i > 0 && total_width + iw + CANDIDATE_ITEM_GAP > MAX_PANEL_LOGICAL_WIDTH {
            return i;
        }
        total_width += iw + CANDIDATE_ITEM_GAP;
    }
    layout.len()
}

/// The `wp_viewport` mapping the Panel currently has installed.
///
/// `source` is the physical sub-rectangle of the buffer that is shown;
/// `destination` is the logical extent it is scaled into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewportMapping {
    source_w_physical: u32,
    source_h_physical: u32,
    destination_w_logical: i32,
    destination_h_logical: i32,
}

impl ViewportMapping {
    /// True when the mapping must be re-sent to the compositor.
    ///
    /// Comparing whole mappings instead of eight positional arguments makes an
    /// argument-order mistake a compile error rather than a silent no-op that
    /// leaves a stale `wp_viewport` mapping in place.
    fn differs_from(self, other: Self) -> bool {
        self != other
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            if !self.canvas.is_null() {
                optics_gfx_canvas_release(self.canvas);
                self.canvas = ptr::null_mut();
            }
        }
    }
}

fn candidate_number_label(index: usize) -> std::borrow::Cow<'static, [u8]> {
    match index {
        0 => std::borrow::Cow::Borrowed(b"1"),
        1 => std::borrow::Cow::Borrowed(b"2"),
        2 => std::borrow::Cow::Borrowed(b"3"),
        3 => std::borrow::Cow::Borrowed(b"4"),
        4 => std::borrow::Cow::Borrowed(b"5"),
        5 => std::borrow::Cow::Borrowed(b"6"),
        6 => std::borrow::Cow::Borrowed(b"7"),
        7 => std::borrow::Cow::Borrowed(b"8"),
        8 => std::borrow::Cow::Borrowed(b"9"),
        9 => std::borrow::Cow::Borrowed(b"0"),
        _ => std::borrow::Cow::Owned((index + 1).to_string().into_bytes()),
    }
}

fn candidate_row_height(layout: &[(TextMetrics, TextMetrics)]) -> f32 {
    let measured = layout
        .iter()
        .fold(CANDIDATE_FONT_SIZE, |height, (num, text)| {
            height.max(num.height).max(text.height)
        });
    PANEL_ROW_HEIGHT.max((measured + CANDIDATE_ROW_EXTRA_LEADING).ceil())
}

// ── Raw Wayland surface requests via wayland-sys ──────────────────────────

/// Detach the surface's buffer and commit.
///
/// # Safety
/// `wl_surface` must be a live `wl_surface` proxy or null. The caller must own
/// the surface for the duration of the call.
unsafe fn wl_surface_detach_and_commit(wl_surface: *mut c_void) {
    if wl_surface.is_null() {
        return;
    }
    let surface = wl_surface as *mut wl_proxy;
    // SAFETY: the caller guarantees `surface` is a live wl_surface proxy; the
    // opcode/argument arrays match the protocol's attach and commit requests.
    unsafe {
        let mut attach_args = [
            wl_argument { o: ptr::null() },
            wl_argument { i: 0 },
            wl_argument { i: 0 },
        ];
        wl_proxy_marshal_array(surface, 1, attach_args.as_mut_ptr());
        let mut commit_args: [wl_argument; 0] = [];
        wl_proxy_marshal_array(surface, 6, commit_args.as_mut_ptr());
    }
}

/// Set the surface's buffer scale.
///
/// # Safety
/// `wl_surface` must be a live `wl_surface` proxy or null.
unsafe fn wl_surface_set_buffer_scale(wl_surface: *mut c_void, scale: i32) {
    if wl_surface.is_null() {
        return;
    }
    let surface = wl_surface as *mut wl_proxy;
    // SAFETY: the caller guarantees `surface` is live; opcode 8 is
    // set_buffer_scale with a single int argument.
    unsafe {
        let mut args = [wl_argument { i: scale }];
        wl_proxy_marshal_array(surface, 8, args.as_mut_ptr());
    }
}

/// Attach `buffer`, damage the full extent, and commit.
///
/// # Safety
/// `wl_surface` must be a live `wl_surface` proxy or null, and `buffer` must be
/// a live `wl_buffer` proxy or null.
unsafe fn wl_surface_attach_commit(
    wl_surface: *mut c_void,
    buffer: *mut c_void,
    width: u32,
    height: u32,
) {
    if wl_surface.is_null() {
        return;
    }
    let surface = wl_surface as *mut wl_proxy;
    // SAFETY: the caller guarantees both proxies are live; the opcodes and
    // argument arrays match attach (1), damage_buffer (9), and commit (6).
    // `damage_buffer` takes buffer-local pixels, which is the coordinate
    // space the panel rasterises in; `damage` (opcode 2) would take
    // surface-local logical units and silently under- or over-cover at a
    // buffer scale other than 1.
    unsafe {
        let mut attach_args = [
            wl_argument { o: buffer },
            wl_argument { i: 0 },
            wl_argument { i: 0 },
        ];
        wl_proxy_marshal_array(surface, 1, attach_args.as_mut_ptr());
        let mut damage_args = [
            wl_argument { i: 0 },
            wl_argument { i: 0 },
            wl_argument { u: width },
            wl_argument { u: height },
        ];
        wl_proxy_marshal_array(surface, 9, damage_args.as_mut_ptr());
        let mut commit_args: [wl_argument; 0] = [];
        wl_proxy_marshal_array(surface, 6, commit_args.as_mut_ptr());
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────

/// True iff an `optics_gfx` call reported success.
///
/// `optics_gfx_result` is a real `#[repr(u32)]` C enum in the bindings, so it is
/// compared directly. The previous helper was generic over `T` and recovered
/// the discriminant with `transmute_copy`, which silently reinterpreted the
/// first four bytes of whatever it was handed — unsound for any argument that
/// was not `optics_gfx_result`, and invisible to the type checker when a call site
/// changed.
fn gfx_result_is_ok(r: optics_gfx_result) -> bool {
    r == optics_gfx_result::OPTICS_GFX_OK
}

fn gfx_last_error_string(function: &str) -> String {
    let mut info: optics_gfx_error_info = unsafe { std::mem::zeroed() };
    unsafe { optics_gfx_get_last_error(&mut info) };
    let msg = if info.message.is_null() {
        "(no message)".to_string()
    } else {
        unsafe { std::ffi::CStr::from_ptr(info.message) }
            .to_string_lossy()
            .into_owned()
    };
    format!("{function} failed: {msg}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_number_label_matches_selection_keys() {
        let labels: Vec<_> = (0..10)
            .map(|i| String::from_utf8_lossy(&candidate_number_label(i)).into_owned())
            .collect::<Vec<_>>();
        assert_eq!(labels, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]);
        assert_eq!(String::from_utf8_lossy(&candidate_number_label(10)), "11");
    }

    #[test]
    fn layout_cache_key_tracks_content_without_cloning_candidates() {
        let a = vec!["候选".to_string(), "candidate".to_string()];
        let b = vec!["候选".to_string(), "candidate".to_string()];
        let c = vec!["候选".to_string(), "different".to_string()];

        assert_eq!(LayoutCacheKey::new(&a, 1.0), LayoutCacheKey::new(&b, 1.0));
        assert_ne!(LayoutCacheKey::new(&a, 1.0), LayoutCacheKey::new(&c, 1.0));
        assert_ne!(LayoutCacheKey::new(&a, 1.0), LayoutCacheKey::new(&a, 2.0));
    }

    #[test]
    fn candidate_row_height_expands_for_tall_fallback_metrics() {
        let layout = [(
            TextMetrics {
                width: 6.0,
                height: 10.0,
                baseline: 8.0,
            },
            TextMetrics {
                width: 18.0,
                height: 31.0,
                baseline: 24.0,
            },
        )];

        assert_eq!(candidate_row_height(&[]), PANEL_ROW_HEIGHT);
        assert_eq!(candidate_row_height(&layout), 35.0);
    }

    #[test]
    fn viewport_mapping_changes_when_scale_changes_but_logical_size_does_not() {
        // Same logical destination, doubled physical source: a scale change.
        let installed = ViewportMapping {
            source_w_physical: 100,
            source_h_physical: 40,
            destination_w_logical: 100,
            destination_h_logical: 40,
        };
        let desired = ViewportMapping {
            source_w_physical: 200,
            source_h_physical: 80,
            destination_w_logical: 100,
            destination_h_logical: 40,
        };
        assert!(desired.differs_from(installed));
    }

    #[test]
    fn viewport_mapping_is_stable_when_source_and_destination_match() {
        let same = ViewportMapping {
            source_w_physical: 200,
            source_h_physical: 80,
            destination_w_logical: 100,
            destination_h_logical: 40,
        };
        assert!(!same.differs_from(same));
    }

    #[test]
    fn retained_extent_grows_quantized_and_shrinks_with_hysteresis() {
        assert_eq!(retained_extent(0, 500, 64), 512);
        assert_eq!(retained_extent(512, 530, 64), 576);
        assert_eq!(retained_extent(1024, 600, 64), 1024);
        assert_eq!(retained_extent(1024, 512, 64), 512);
        assert_eq!(retained_extent(2048, 700, 64), 704);
    }

    #[test]
    fn retained_extent_never_returns_zero() {
        assert_eq!(retained_extent(0, 0, 64), 64);
        assert_eq!(retained_extent(0, u32::MAX, 64), u32::MAX);
    }

    #[test]
    fn visible_candidate_count_keeps_first_item_and_caps_runaway_pages() {
        let item = |w: f32| {
            (
                TextMetrics {
                    width: 8.0,
                    height: 16.0,
                    baseline: 12.0,
                },
                TextMetrics {
                    width: w,
                    height: 16.0,
                    baseline: 12.0,
                },
            )
        };
        // A modest page fits entirely.
        let small: Vec<_> = (0..5).map(|_| item(40.0)).collect();
        assert_eq!(visible_candidate_count(&small), 5);
        // A page wider than the cap keeps a prefix, not everything — and
        // never zero.
        let huge: Vec<_> = (0..4_000).map(|_| item(40.0)).collect();
        let visible = visible_candidate_count(&huge);
        assert!(visible > 0);
        assert!(visible < huge.len());
        // The kept prefix must actually fit: recompute its width.
        let mut width = PANEL_PADDING;
        for (num_m, m) in huge[..visible].iter() {
            width += CANDIDATE_ITEM_X_PADDING * 2.0
                + num_m.width
                + CANDIDATE_NUMBER_GAP
                + m.width
                + CANDIDATE_ITEM_GAP;
        }
        width = width - CANDIDATE_ITEM_GAP + PANEL_PADDING;
        assert!(width <= MAX_PANEL_LOGICAL_WIDTH + 100.0); // one item may exceed alone
        // A single gigantic candidate is still shown (clamped later by
        // ensure_candidate_size's fold clamp).
        let one = vec![item(99_999.0)];
        assert_eq!(visible_candidate_count(&one), 1);
        // Empty layout: nothing visible.
        assert_eq!(visible_candidate_count(&[]), 0);
    }

    #[test]
    fn unavailable_shm_skips_canvas_allocation_and_draw() {
        let mut panel = Panel {
            canvas: ptr::null_mut(),
            canvas_w: 0,
            canvas_h: 0,
            canvas_scale: 1.0,
            text: TextRaster::default(),
            width: 0,
            height: 0,
            scale: 1.0,
            font: PanelFontConfig::default(),
            viewport: None,
            viewport_source_w_physical: 0,
            viewport_source_h_physical: 0,
            content_w_logical: 0,
            content_h_logical: 0,
            wl_surface: ptr::null_mut(),
            shm_pool: None,
            last_layout_key: None,
            last_layout: Vec::new(),
            visible_candidates: 0,
            banner_text: None,
            banner_truncated: false,
        };

        assert!(!panel.draw_candidates(&["candidate".to_string()], 0, 1));
        assert!(panel.canvas.is_null());
    }

    #[test]
    fn gfx_last_error_string_is_readable() {
        let s = gfx_last_error_string("test_function");
        assert!(s.contains("test_function"));
    }

    /// Alpha of one pixel in the canvas framebuffer.
    ///
    /// # Safety
    /// `canvas` must be a live CPU canvas already ended for this frame.
    unsafe fn alpha_at(canvas: *mut optics_gfx_canvas, x: u32, y: u32) -> u8 {
        let (mut w, mut h, mut stride) = (0u32, 0u32, 0u32);
        let px = unsafe { optics_gfx_canvas_cpu_pixels(canvas, &mut w, &mut h, &mut stride) };
        if px.is_null() || x >= w || y >= h {
            return 0;
        }
        unsafe { *px.add((y * stride + x * 4 + 3) as usize) }
    }

    /// A shrinking panel must not composite the previous frame's corner arcs.
    ///
    /// The panel body is drawn over `content_w - 2` logical px inside a canvas
    /// whose size is the *retained*, usually wider, framebuffer extent. Rounding
    /// is carried by that body's 8 px arcs, which leave the four extreme corners
    /// transparent. If the pass loads instead of clearing, the previous frame's
    /// pixels survive outside the new body and its corner arcs blend over the
    /// new body's corners, so the panel reads as square on the right and keeps
    /// vertical remnants below it.
    ///
    /// The assertions are deliberately three-sided: transparency alone would
    /// also hold for a blank canvas, so the interior and the antialiased edge are
    /// checked too.
    #[test]
    fn shrinking_panel_keeps_rounded_corners() {
        // SAFETY: a private CPU canvas, released before the test returns.
        unsafe {
            let mut canvas: *mut optics_gfx_canvas = ptr::null_mut();
            let desc = gfx_sys::optics_gfx_canvas_desc {
                type_: gfx_sys::optics_gfx_struct_type::OPTICS_GFX_TYPE_CANVAS_DESC,
                backend: gfx_sys::optics_gfx_canvas_backend_kind::OPTICS_GFX_CANVAS_BACKEND_CPU,
                width: 256,
                height: 64,
                scale: 1.0,
                ..Default::default()
            };
            let created = optics_gfx_canvas_create(&desc, &mut canvas);
            assert!(gfx_result_is_ok(created) && !canvas.is_null());

            // Mirror the Panel's own body geometry: rect (1,1,w-2,h-2), r=8.
            let draw_body = |w: f32, h: f32| {
                assert!(begin_panel_pass(canvas));
                draw_rounded_background(
                    canvas,
                    optics_gfx_rect {
                        x: 1.0,
                        y: 1.0,
                        w: w - 2.0,
                        h: h - 2.0,
                    },
                    8.0,
                    optics_gfx_color_rgba(28, 28, 32, 255),
                );
                assert!(gfx_result_is_ok(optics_gfx_canvas_end(canvas)));
            };

            // A wide page fills most of the retained buffer...
            draw_body(240.0, 40.0);
            // ...then the next page is much narrower: body spans x 1..=79, y 1..=39.
            draw_body(80.0, 40.0);

            // 1. All four corners of the narrow body are transparent, so the
            //    compositor shows a rounded corner rather than a square one.
            for (x, y, name) in [
                (0u32, 0u32, "top-left"),
                (79, 0, "top-right"),
                (0, 39, "bottom-left"),
                (79, 39, "bottom-right"),
            ] {
                assert_eq!(
                    alpha_at(canvas, x, y),
                    0,
                    "{name} corner is not rounded: the previous frame's arc survived"
                );
            }

            // 2. The body is actually painted — guards against asserting
            //    transparency on an empty canvas.
            assert_eq!(
                alpha_at(canvas, 40, 20),
                255,
                "panel body interior is not opaque (nothing was drawn)"
            );

            // 3. The rounded corner is antialiased, not a hard clip. Locate
            //    partial coverage anywhere on the top-left arc instead of
            //    pinning one pixel: the exact boundary pixel belongs to the
            //    rasteriser's coverage convention, not to the Panel contract.
            let arc_antialiased = (1..=9).any(|x| {
                (1..=9).any(|y| {
                    let alpha = alpha_at(canvas, x, y);
                    alpha > 0 && alpha < 255
                })
            });
            assert!(
                arc_antialiased,
                "top-left corner arc has no partially covered pixels"
            );

            // 4. Nothing from the wider frame survives past the new body.
            let stale = (80..256).filter(|&x| alpha_at(canvas, x, 20) > 0).count();
            assert_eq!(
                stale, 0,
                "{stale} px of the previous frame leaked past the body"
            );

            optics_gfx_canvas_release(canvas);
        }
    }
}
