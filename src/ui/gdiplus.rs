use std::f32::consts::{PI, TAU};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use super::glass::{Color, Rect, mix};
use crate::win::Handle;

const OK: i32 = 0;
const FILL_MODE_ALTERNATE: i32 = 0;
const SMOOTHING_ANTI_ALIAS: i32 = 4;
const WRAP_TILE_FLIP_XY: i32 = 3;
const UNIT_PIXEL: i32 = 2;
const LINE_CAP_ROUND: i32 = 2;
pub const PIXEL_FORMAT_32BPP_RGB: i32 = 0x0002_2009;
pub const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000e_200b;
const COMBINE_MODE_REPLACE: i32 = 0;
const FLUSH_INTENTION_SYNC: i32 = 1;

static READY: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: Handle,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PointF {
    x: f32,
    y: f32,
}

#[link(name = "gdiplus")]
unsafe extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: Handle) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(hdc: Handle, graphics: *mut Handle) -> i32;
    fn GdipDeleteGraphics(graphics: Handle) -> i32;
    fn GdipFlush(graphics: Handle, intention: i32) -> i32;
    fn GdipSetSmoothingMode(graphics: Handle, mode: i32) -> i32;
    fn GdipSetClipRectI(
        graphics: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        combine_mode: i32,
    ) -> i32;
    fn GdipResetClip(graphics: Handle) -> i32;
    fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *mut u8,
        bitmap: *mut Handle,
    ) -> i32;
    fn GdipGetImageGraphicsContext(image: Handle, graphics: *mut Handle) -> i32;
    fn GdipDisposeImage(image: Handle) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut Handle) -> i32;
    fn GdipCreateLineBrush(
        point1: *const PointF,
        point2: *const PointF,
        color1: u32,
        color2: u32,
        wrap_mode: i32,
        brush: *mut Handle,
    ) -> i32;
    fn GdipCreatePath(fill_mode: i32, path: *mut Handle) -> i32;
    fn GdipDeletePath(path: Handle) -> i32;
    fn GdipAddPathArc(
        path: Handle,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        start_angle: f32,
        sweep_angle: f32,
    ) -> i32;
    fn GdipAddPathEllipse(path: Handle, x: f32, y: f32, width: f32, height: f32) -> i32;
    fn GdipAddPathBezier(
        path: Handle,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
        x4: f32,
        y4: f32,
    ) -> i32;
    fn GdipClosePathFigure(path: Handle) -> i32;
    fn GdipCreatePathGradientFromPath(path: Handle, brush: *mut Handle) -> i32;
    fn GdipSetPathGradientCenterColor(brush: Handle, color: u32) -> i32;
    fn GdipSetPathGradientSurroundColorsWithCount(
        brush: Handle,
        colors: *const u32,
        count: *mut i32,
    ) -> i32;
    fn GdipSetPathGradientCenterPoint(brush: Handle, point: *const PointF) -> i32;
    fn GdipSetPathGradientFocusScales(brush: Handle, x_scale: f32, y_scale: f32) -> i32;
    fn GdipDeleteBrush(brush: Handle) -> i32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut Handle) -> i32;
    fn GdipSetPenStartCap(pen: Handle, cap: i32) -> i32;
    fn GdipSetPenEndCap(pen: Handle, cap: i32) -> i32;
    fn GdipDeletePen(pen: Handle) -> i32;
    fn GdipFillPath(graphics: Handle, brush: Handle, path: Handle) -> i32;
    fn GdipDrawPath(graphics: Handle, pen: Handle, path: Handle) -> i32;
    fn GdipFillEllipse(
        graphics: Handle,
        brush: Handle,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipDrawEllipse(
        graphics: Handle,
        pen: Handle,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipDrawArc(
        graphics: Handle,
        pen: Handle,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        start_angle: f32,
        sweep_angle: f32,
    ) -> i32;
    fn GdipDrawLine(graphics: Handle, pen: Handle, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
}

/// Manages the process-wide GDI+ token for the lifetime of the UI event loop.
pub struct Session {
    token: usize,
    active: bool,
}

impl Session {
    pub fn start() -> Self {
        let mut token = 0_usize;
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: null_mut(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        // GdiplusStartup initializes GDI+ synchronously and writes a token when returning OK.
        let status = unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
        let active = status == OK;
        READY.store(active, Ordering::Release);
        Self { token, active }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.active {
            READY.store(false, Ordering::Release);
            // All GDI+ wrappers and sprite caches drop before Session shuts GDI+ down.
            unsafe { GdiplusShutdown(self.token) };
        }
    }
}

fn available() -> bool {
    READY.load(Ordering::Acquire)
}

/// Converts a Win32 COLORREF (0x00BBGGRR) to GDI+ ARGB (0xAARRGGBB).
pub const fn argb(alpha: u8, color: Color) -> u32 {
    let r = color & 0xff;
    let g = (color >> 8) & 0xff;
    let b = (color >> 16) & 0xff;
    ((alpha as u32) << 24) | (r << 16) | (g << 8) | b
}

pub const fn white_argb(alpha: u8) -> u32 {
    ((alpha as u32) << 24) | 0x00ff_ffff
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbKind {
    SmartClean,
    Apps,
    DiskAnalyzer,
    SystemRepair,
}

#[derive(Clone, Copy)]
pub struct OrbStyle {
    pub kind: OrbKind,
    pub primary: Color,
    pub secondary: Color,
}

#[derive(Clone, Copy)]
pub struct GlowStyle {
    pub start: Color,
    pub end: Color,
    pub rim: u32,
}

#[derive(Clone, Copy)]
pub struct LiquidGlassStyle {
    pub tint_top: u32,
    pub tint_bottom: u32,
    pub rim_outer: u32,
    pub rim_specular: u32,
    pub rim_bottom: u32,
    pub shadow_alpha: u8,
}

#[derive(Clone, Copy)]
pub struct RingStyle {
    pub ratio: f32,
    pub primary: Color,
    pub secondary: Color,
    pub track: u32,
    pub stroke_width: f32,
}

#[derive(Clone, Copy)]
pub struct ScannerStyle {
    pub primary: Color,
    pub secondary: Color,
    pub elapsed_secs: f32,
}

#[derive(Clone, Copy)]
struct ArcStyle {
    start_deg: f32,
    sweep_deg: f32,
    color: u32,
    width: f32,
}

pub struct Graphics(Handle);

impl Drop for Graphics {
    fn drop(&mut self) {
        // Only valid GpGraphics pointers created by GDI+ are stored in this wrapper.
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

/// Owns a GpBitmap backed by a caller-owned premultiplied ARGB DIB buffer and its context.
pub struct BitmapGraphics {
    graphics: Option<Graphics>,
    image: Handle,
}

impl BitmapGraphics {
    /// Safety: `scan0` must remain valid and writable for `width * height * 4` bytes until drop.
    pub unsafe fn from_pargb_scan0(width: i32, height: i32, scan0: *mut u8) -> Option<Self> {
        unsafe { Self::from_scan0(width, height, scan0, PIXEL_FORMAT_32BPP_PARGB) }
    }

    /// Creates a GDI+ graphics context backed by an opaque 32-bit top-down RGB DIB.
    /// Safety: `scan0` must remain valid and writable for `width * height * 4` bytes until drop.
    pub unsafe fn from_rgb32_scan0(width: i32, height: i32, scan0: *mut u8) -> Option<Self> {
        unsafe { Self::from_scan0(width, height, scan0, PIXEL_FORMAT_32BPP_RGB) }
    }

    unsafe fn from_scan0(width: i32, height: i32, scan0: *mut u8, format: i32) -> Option<Self> {
        if !available() || width <= 0 || height <= 0 || scan0.is_null() {
            return None;
        }
        let mut image = null_mut();
        // Top-down DIB uses a positive stride equal to width * 4 bytes.
        let status = unsafe {
            GdipCreateBitmapFromScan0(width, height, width * 4, format, scan0, &mut image)
        };
        if status != OK || image.is_null() {
            return None;
        }
        let mut gfx = null_mut();
        let g_status = unsafe { GdipGetImageGraphicsContext(image, &mut gfx) };
        if g_status != OK || gfx.is_null() {
            unsafe { GdipDisposeImage(image) };
            return None;
        }
        unsafe { GdipSetSmoothingMode(gfx, SMOOTHING_ANTI_ALIAS) };
        Some(Self {
            graphics: Some(Graphics(gfx)),
            image,
        })
    }

    pub fn graphics(&self) -> &Graphics {
        self.graphics.as_ref().expect("active bitmap graphics")
    }
}

impl Drop for BitmapGraphics {
    fn drop(&mut self) {
        // Release the GpGraphics context before disposing its backing GpBitmap.
        self.graphics.take();
        if !self.image.is_null() {
            unsafe { GdipDisposeImage(self.image) };
        }
    }
}

struct Path(Handle);

impl Path {
    fn new() -> Option<Self> {
        let mut handle = null_mut();
        let status = unsafe { GdipCreatePath(FILL_MODE_ALTERNATE, &mut handle) };
        (status == OK && !handle.is_null()).then_some(Self(handle))
    }

    fn rounded_rect(rect: Rect, radius: f32) -> Option<Self> {
        let w = rect.width().max(1) as f32;
        let h = rect.height().max(1) as f32;
        let r = radius.clamp(0.5, (w * 0.5).min(h * 0.5));
        let d = (r * 2.0).max(1.0);
        let x = rect.left as f32;
        let y = rect.top as f32;
        let path = Self::new()?;
        // Four quarter arcs form a closed rounded rectangle in clockwise order.
        unsafe {
            GdipAddPathArc(path.0, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path.0, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path.0, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path.0, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(path.0);
        }
        Some(path)
    }

    fn ellipse(x: f32, y: f32, w: f32, h: f32) -> Option<Self> {
        let path = Self::new()?;
        unsafe {
            GdipAddPathEllipse(path.0, x, y, w.max(0.5), h.max(0.5));
        }
        Some(path)
    }

    fn sparkle(cx: f32, cy: f32, radius: f32) -> Option<Self> {
        let path = Self::new()?;
        let r = radius.max(2.0);
        let c = r * 0.14;
        // Symmetric concave cubic Beziers match the glowing Super Mac star emblem.
        unsafe {
            GdipAddPathBezier(
                path.0,
                cx,
                cy - r,
                cx + c,
                cy - c,
                cx + c,
                cy - c,
                cx + r,
                cy,
            );
            GdipAddPathBezier(
                path.0,
                cx + r,
                cy,
                cx + c,
                cy + c,
                cx + c,
                cy + c,
                cx,
                cy + r,
            );
            GdipAddPathBezier(
                path.0,
                cx,
                cy + r,
                cx - c,
                cy + c,
                cx - c,
                cy + c,
                cx - r,
                cy,
            );
            GdipAddPathBezier(
                path.0,
                cx - r,
                cy,
                cx - c,
                cy - c,
                cx - c,
                cy - c,
                cx,
                cy - r,
            );
            GdipClosePathFigure(path.0);
        }
        Some(path)
    }

    fn shield(cx: f32, cy: f32, size: f32) -> Option<Self> {
        let path = Self::new()?;
        let w = size * 0.86;
        let h = size;
        let top = cy - h * 0.50;
        let mid_y = cy - h * 0.24;
        let bot = cy + h * 0.52;
        unsafe {
            GdipAddPathBezier(
                path.0,
                cx,
                top,
                cx + w * 0.18,
                top + h * 0.10,
                cx + w * 0.36,
                mid_y - h * 0.04,
                cx + w * 0.50,
                mid_y,
            );
            GdipAddPathBezier(
                path.0,
                cx + w * 0.50,
                mid_y,
                cx + w * 0.50,
                cy + h * 0.18,
                cx + w * 0.30,
                cy + h * 0.40,
                cx,
                bot,
            );
            GdipAddPathBezier(
                path.0,
                cx,
                bot,
                cx - w * 0.30,
                cy + h * 0.40,
                cx - w * 0.50,
                cy + h * 0.18,
                cx - w * 0.50,
                mid_y,
            );
            GdipAddPathBezier(
                path.0,
                cx - w * 0.50,
                mid_y,
                cx - w * 0.36,
                mid_y - h * 0.04,
                cx - w * 0.18,
                top + h * 0.10,
                cx,
                top,
            );
            GdipClosePathFigure(path.0);
        }
        Some(path)
    }
}

impl Drop for Path {
    fn drop(&mut self) {
        unsafe { GdipDeletePath(self.0) };
    }
}

struct Brush(Handle);

impl Brush {
    fn solid(color: u32) -> Option<Self> {
        let mut handle = null_mut();
        let status = unsafe { GdipCreateSolidFill(color, &mut handle) };
        (status == OK && !handle.is_null()).then_some(Self(handle))
    }

    fn linear(x1: f32, y1: f32, x2: f32, y2: f32, c1: u32, c2: u32) -> Option<Self> {
        // GDI+ fails if start and end points are identical.
        let p1 = PointF { x: x1, y: y1 };
        let dx = x2 - x1;
        let dy = y2 - y1;
        let p2 = if dx.abs() < 0.5 && dy.abs() < 0.5 {
            PointF {
                x: x1 + 1.0,
                y: y1 + 1.0,
            }
        } else {
            PointF { x: x2, y: y2 }
        };
        let mut handle = null_mut();
        let status =
            unsafe { GdipCreateLineBrush(&p1, &p2, c1, c2, WRAP_TILE_FLIP_XY, &mut handle) };
        (status == OK && !handle.is_null()).then_some(Self(handle))
    }

    fn radial(path: &Path, cx: f32, cy: f32, center: u32, edge: u32) -> Option<Self> {
        let mut handle = null_mut();
        let status = unsafe { GdipCreatePathGradientFromPath(path.0, &mut handle) };
        if status != OK || handle.is_null() {
            return None;
        }
        let brush = Self(handle);
        let center_pt = PointF { x: cx, y: cy };
        let mut count = 1_i32;
        // Center and surround colors are copied synchronously by GDI+.
        unsafe {
            GdipSetPathGradientCenterPoint(brush.0, &center_pt);
            GdipSetPathGradientCenterColor(brush.0, center);
            GdipSetPathGradientSurroundColorsWithCount(brush.0, &edge, &mut count);
            GdipSetPathGradientFocusScales(brush.0, 0.0, 0.0);
        }
        Some(brush)
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        unsafe { GdipDeleteBrush(self.0) };
    }
}

struct Pen(Handle);

impl Pen {
    fn round(color: u32, width: f32) -> Option<Self> {
        let mut handle = null_mut();
        let status = unsafe { GdipCreatePen1(color, width.max(0.5), UNIT_PIXEL, &mut handle) };
        if status != OK || handle.is_null() {
            return None;
        }
        unsafe {
            GdipSetPenStartCap(handle, LINE_CAP_ROUND);
            GdipSetPenEndCap(handle, LINE_CAP_ROUND);
        }
        Some(Self(handle))
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        unsafe { GdipDeletePen(self.0) };
    }
}

impl Graphics {
    /// Creates an anti-aliased GDI+ Graphics wrapper over a valid HDC.
    /// Drop this wrapper before issuing GDI text calls or releasing the HDC.
    pub fn from_hdc(dc: Handle) -> Option<Self> {
        if !available() || dc.is_null() {
            return None;
        }
        let mut handle = null_mut();
        let status = unsafe { GdipCreateFromHDC(dc, &mut handle) };
        if status != OK || handle.is_null() {
            return None;
        }
        unsafe { GdipSetSmoothingMode(handle, SMOOTHING_ANTI_ALIAS) };
        Some(Self(handle))
    }

    pub fn flush(&self) {
        unsafe { GdipFlush(self.0, FLUSH_INTENTION_SYNC) };
    }

    pub fn set_clip_rect(&self, rect: Rect) {
        unsafe {
            GdipSetClipRectI(
                self.0,
                rect.left,
                rect.top,
                rect.width().max(0),
                rect.height().max(0),
                COMBINE_MODE_REPLACE,
            );
        }
    }

    pub fn reset_clip(&self) {
        unsafe { GdipResetClip(self.0) };
    }

    pub fn draw_ellipse_stroke(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: u32, width: f32) {
        if rx < 1.0 || ry < 1.0 {
            return;
        }
        let Some(pen) = Pen::round(color, width) else {
            return;
        };
        unsafe { GdipDrawEllipse(self.0, pen.0, cx - rx, cy - ry, rx * 2.0, ry * 2.0) };
    }

    pub fn fill_radial_glow(&self, cx: f32, cy: f32, rx: f32, ry: f32, center: u32, edge: u32) {
        if rx < 1.0 || ry < 1.0 {
            return;
        }
        let Some(path) = Path::ellipse(cx - rx, cy - ry, rx * 2.0, ry * 2.0) else {
            return;
        };
        let Some(brush) = Brush::radial(&path, cx, cy, center, edge) else {
            return;
        };
        unsafe { GdipFillPath(self.0, brush.0, path.0) };
    }

    pub fn fill_round_rect(&self, rect: Rect, radius: f32, fill: u32) {
        let Some(path) = Path::rounded_rect(rect, radius) else {
            return;
        };
        let Some(brush) = Brush::solid(fill) else {
            return;
        };
        unsafe { GdipFillPath(self.0, brush.0, path.0) };
    }

    pub fn fill_round_rect_gradient(
        &self,
        rect: Rect,
        radius: f32,
        start: u32,
        end: u32,
        vertical: bool,
    ) {
        let Some(path) = Path::rounded_rect(rect, radius) else {
            return;
        };
        let (x2, y2) = if vertical {
            (rect.left as f32, rect.bottom as f32)
        } else {
            (rect.right as f32, rect.top as f32)
        };
        let Some(brush) = Brush::linear(rect.left as f32, rect.top as f32, x2, y2, start, end)
        else {
            return;
        };
        unsafe { GdipFillPath(self.0, brush.0, path.0) };
    }

    fn fill_round_rect_diagonal(&self, rect: Rect, radius: f32, start: u32, end: u32) {
        let Some(path) = Path::rounded_rect(rect, radius) else {
            return;
        };
        let Some(brush) = Brush::linear(
            rect.left as f32,
            rect.top as f32,
            rect.right as f32,
            rect.bottom as f32,
            start,
            end,
        ) else {
            return;
        };
        unsafe { GdipFillPath(self.0, brush.0, path.0) };
    }

    pub fn stroke_round_rect(&self, rect: Rect, radius: f32, stroke: u32, width: f32) {
        let Some(path) = Path::rounded_rect(rect, radius) else {
            return;
        };
        let Some(pen) = Pen::round(stroke, width) else {
            return;
        };
        unsafe { GdipDrawPath(self.0, pen.0, path.0) };
    }

    /// Draws a frosted-glass rounded card with gradient surface, top highlight, and crisp rim.
    pub fn glass_card(
        &self,
        rect: Rect,
        radius: f32,
        top: u32,
        bottom: u32,
        rim: u32,
        highlight_alpha: u8,
    ) {
        if rect.width() < 2 || rect.height() < 2 {
            return;
        }
        self.fill_round_rect_gradient(rect, radius, top, bottom, true);
        if highlight_alpha > 0 {
            let inset = radius.clamp(4.0, (rect.width() as f32 * 0.28).max(4.0));
            let x1 = rect.left as f32 + inset;
            let x2 = rect.right as f32 - inset;
            let y = rect.top as f32 + 1.25;
            if x2 > x1 + 2.0 {
                self.draw_line(x1, y, x2, y, white_argb(highlight_alpha), 1.0);
            }
        }
        let stroke_rect = Rect::new(
            rect.left,
            rect.top,
            rect.width().saturating_sub(1),
            rect.height().saturating_sub(1),
        );
        self.stroke_round_rect(stroke_rect, radius, rim, 1.0);
    }

    /// Renders an authentic Apple Liquid Glass full capsule with refractive perimeter highlights.
    pub fn draw_liquid_glass_capsule(&self, rect: Rect, style: LiquidGlassStyle) {
        self.draw_liquid_glass_rounded(rect, rect.height() as f32 * 0.5, style);
    }

    /// Renders an authentic Apple Liquid Glass rounded surface with delicate curved specular rims.
    /// Avoids harsh opaque half-height sheen slabs so ambient nebula colors refract cleanly through.
    pub fn draw_liquid_glass_rounded(&self, rect: Rect, radius: f32, style: LiquidGlassStyle) {
        if rect.width() < 4 || rect.height() < 4 {
            return;
        }
        let max_r = (rect.width().min(rect.height()) as f32) * 0.5;
        let r = radius.clamp(1.0, max_r);
        let d = r * 2.0;

        // Subtle soft depth cushion underneath the floating glass.
        if style.shadow_alpha > 0 {
            let shadow = Rect::new(
                rect.left,
                rect.top + 2,
                rect.width(),
                rect.height().saturating_sub(1),
            );
            self.fill_round_rect(shadow, r, argb(style.shadow_alpha, 0x0006_0410));
        }

        // Translucent refractive glass interior.
        self.fill_round_rect_gradient(rect, r, style.tint_top, style.tint_bottom, true);

        // Full perimeter optical hairline rim.
        let sr = Rect::new(
            rect.left,
            rect.top,
            rect.width().saturating_sub(1),
            rect.height().saturating_sub(1),
        );
        self.stroke_round_rect(sr, r, style.rim_outer, 1.0);

        // Asymmetric curved top-left specular refraction (signature Liquid Glass edge light).
        if (style.rim_specular >> 24) > 0
            && let Some(pen) = Pen::round(style.rim_specular, 1.25)
        {
            let x = sr.left as f32;
            let y = sr.top as f32;
            let w = sr.width() as f32;
            unsafe {
                GdipDrawArc(self.0, pen.0, x, y, d, d, 186.0, 84.0);
                let line_start = x + r;
                let line_end = x + w - r;
                if line_end > line_start + 1.0 {
                    GdipDrawLine(self.0, pen.0, line_start, y, line_end, y);
                }
            }
        }

        // Subtle bottom-right refractive bounce arc.
        if (style.rim_bottom >> 24) > 0
            && let Some(pen) = Pen::round(style.rim_bottom, 1.0)
        {
            let x = sr.left as f32 + sr.width() as f32 - d;
            let y = sr.top as f32 + sr.height() as f32 - d;
            unsafe {
                GdipDrawArc(self.0, pen.0, x, y, d, d, 8.0, 78.0);
            }
        }
    }

    pub fn draw_capsule_pill(
        &self,
        rect: Rect,
        top: u32,
        bottom: u32,
        rim: u32,
        highlight_alpha: u8,
    ) {
        let radius = rect.height() as f32 * 0.5;
        self.glass_card(rect, radius, top, bottom, rim, highlight_alpha);
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let Some(brush) = Brush::solid(color) else {
            return;
        };
        unsafe { GdipFillEllipse(self.0, brush.0, cx - r, cy - r, r * 2.0, r * 2.0) };
    }

    fn fill_circle_gradient(&self, cx: f32, cy: f32, r: f32, c1: u32, c2: u32) {
        let Some(brush) = Brush::linear(cx - r, cy - r, cx + r, cy + r, c1, c2) else {
            return;
        };
        unsafe { GdipFillEllipse(self.0, brush.0, cx - r, cy - r, r * 2.0, r * 2.0) };
    }

    fn stroke_circle(&self, cx: f32, cy: f32, r: f32, color: u32, width: f32) {
        let Some(pen) = Pen::round(color, width) else {
            return;
        };
        unsafe { GdipDrawEllipse(self.0, pen.0, cx - r, cy - r, r * 2.0, r * 2.0) };
    }

    fn draw_arc(&self, cx: f32, cy: f32, r: f32, style: ArcStyle) {
        if r < 1.0 || style.sweep_deg.abs() < 0.5 {
            return;
        }
        let Some(pen) = Pen::round(style.color, style.width) else {
            return;
        };
        unsafe {
            GdipDrawArc(
                self.0,
                pen.0,
                cx - r,
                cy - r,
                r * 2.0,
                r * 2.0,
                style.start_deg,
                style.sweep_deg,
            );
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        let Some(pen) = Pen::round(color, width) else {
            return;
        };
        unsafe { GdipDrawLine(self.0, pen.0, x1, y1, x2, y2) };
    }

    /// Draws the signature circular Scan/Map CTA sphere without expensive per-frame PathGradientBrush.
    /// Outer radial bloom is composited by the caller via cached radial glow sprites.
    pub fn draw_scan_orb_button(&self, cx: f32, cy: f32, r: f32, style: GlowStyle) {
        self.fill_circle_gradient(cx, cy, r, argb(254, style.start), argb(254, style.end));
        // Inner lower-right depth rim tint.
        self.draw_arc(
            cx,
            cy,
            r - 3.5,
            ArcStyle {
                start_deg: 24.0,
                sweep_deg: 112.0,
                color: argb(95, mix(style.end, 0x0010_0820, 0.45)),
                width: 3.0,
            },
        );
        // Upper dome glass sheen using a fast linear-gradient ellipse.
        let sheen_rx = r * 0.68;
        let sheen_ry = r * 0.40;
        let sheen_cy = cy - r * 0.42;
        if let Some(brush) = Brush::linear(
            cx,
            sheen_cy - sheen_ry,
            cx,
            sheen_cy + sheen_ry,
            white_argb(104),
            white_argb(0),
        ) {
            unsafe {
                GdipFillEllipse(
                    self.0,
                    brush.0,
                    cx - sheen_rx,
                    sheen_cy - sheen_ry,
                    sheen_rx * 2.0,
                    sheen_ry * 2.0,
                );
            }
        }
        self.draw_arc(
            cx,
            cy,
            r - 2.6,
            ArcStyle {
                start_deg: 204.0,
                sweep_deg: 108.0,
                color: white_argb(145),
                width: 2.0,
            },
        );
        self.stroke_circle(cx, cy, r - 0.6, style.rim, 1.6);
    }

    /// Renders a high-detail translucent obsidian-glass orb once into a premultiplied ARGB sprite.
    pub fn draw_orb_sprite_content(&self, cx: f32, cy: f32, radius: f32, style: OrbStyle) {
        let halo_r = radius * 1.62;
        let halo_mid = mix(style.primary, style.secondary, 0.44);
        self.fill_radial_glow(
            cx,
            cy,
            halo_r,
            halo_r,
            argb(110, halo_mid),
            argb(0, halo_mid),
        );

        // Deep obsidian-glass core behind refractive caustics for stronger 3D depth.
        self.fill_circle_gradient(
            cx,
            cy,
            radius,
            argb(185, mix(style.primary, 0x00ff_ffff, 0.32)),
            argb(170, mix(style.secondary, 0x0014_0c2a, 0.42)),
        );
        self.fill_radial_glow(
            cx,
            cy + radius * 0.08,
            radius * 0.78,
            radius * 0.78,
            argb(95, mix(style.primary, 0x000e_0a1c, 0.68)),
            argb(0, mix(style.primary, 0x000e_0a1c, 0.68)),
        );
        // Bottom-right secondary caustic bounce.
        self.fill_radial_glow(
            cx + radius * 0.32,
            cy + radius * 0.34,
            radius * 0.74,
            radius * 0.66,
            argb(150, style.secondary),
            argb(0, style.secondary),
        );
        // Top-left primary caustic bloom.
        self.fill_radial_glow(
            cx - radius * 0.30,
            cy - radius * 0.32,
            radius * 0.64,
            radius * 0.48,
            white_argb(185),
            white_argb(0),
        );
        // Double-layer specular dome highlight arcs.
        self.draw_arc(
            cx,
            cy,
            radius * 0.89,
            ArcStyle {
                start_deg: 194.0,
                sweep_deg: 98.0,
                color: white_argb(210),
                width: (radius * 0.056).clamp(1.2, 3.6),
            },
        );
        self.draw_arc(
            cx,
            cy,
            radius * 0.82,
            ArcStyle {
                start_deg: 204.0,
                sweep_deg: 58.0,
                color: white_argb(105),
                width: (radius * 0.028).clamp(0.9, 1.8),
            },
        );
        // Bottom Fresnel rim glow.
        self.draw_arc(
            cx,
            cy,
            radius * 0.90,
            ArcStyle {
                start_deg: 22.0,
                sweep_deg: 86.0,
                color: argb(175, style.secondary),
                width: (radius * 0.042).clamp(1.0, 2.6),
            },
        );
        self.stroke_circle(
            cx,
            cy,
            radius - 0.6,
            white_argb(138),
            (radius * 0.032).clamp(1.0, 2.0),
        );
        self.stroke_circle(
            cx,
            cy,
            radius * 0.94,
            argb(72, mix(style.primary, 0x00ff_ffff, 0.45)),
            (radius * 0.018).clamp(0.7, 1.2),
        );

        match style.kind {
            OrbKind::SmartClean => {
                self.draw_orb_sparkle(cx, cy, radius, style.primary, style.secondary)
            }
            OrbKind::Apps => self.draw_orb_tiles(cx, cy, radius, style.primary, style.secondary),
            OrbKind::DiskAnalyzer => {
                self.draw_orb_rings(cx, cy, radius, style.primary, style.secondary)
            }
            OrbKind::SystemRepair => {
                self.draw_orb_shield(cx, cy, radius, style.primary, style.secondary)
            }
        }
    }

    fn draw_orb_sparkle(&self, cx: f32, cy: f32, radius: f32, primary: Color, secondary: Color) {
        let glow_color = mix(primary, secondary, 0.55);
        self.fill_radial_glow(
            cx,
            cy,
            radius * 0.68,
            radius * 0.68,
            argb(190, glow_color),
            argb(0, glow_color),
        );
        if let Some(outer) = Path::sparkle(cx, cy, radius * 0.58)
            && let Some(brush) = Brush::linear(
                cx - radius * 0.5,
                cy - radius * 0.5,
                cx + radius * 0.5,
                cy + radius * 0.5,
                argb(248, secondary),
                argb(250, primary),
            )
        {
            unsafe { GdipFillPath(self.0, brush.0, outer.0) };
        }
        if let Some(core) = Path::sparkle(cx, cy, radius * 0.35)
            && let Some(brush) = Brush::solid(white_argb(240))
        {
            unsafe { GdipFillPath(self.0, brush.0, core.0) };
        }
    }

    fn draw_orb_tiles(&self, cx: f32, cy: f32, radius: f32, primary: Color, secondary: Color) {
        let s = radius * 0.72;
        let layers = [
            (-0.22_f32, -0.14_f32, 128_u8),
            (-0.06, -0.04, 178),
            (0.10, 0.08, 240),
        ];
        for (idx, (ox, oy, alpha)) in layers.into_iter().enumerate() {
            let rect = Rect::new(
                (cx + ox * radius - s * 0.45).round() as i32,
                (cy + oy * radius - s * 0.45).round() as i32,
                (s * 0.90).round() as i32,
                (s * 0.90).round() as i32,
            );
            let fill_a = if idx == 2 { primary } else { secondary };
            let fill_b = if idx == 2 { secondary } else { primary };
            self.fill_round_rect_diagonal(
                rect,
                s * 0.24,
                argb(alpha, fill_a),
                argb(alpha.saturating_sub(24), fill_b),
            );
            self.stroke_round_rect(rect, s * 0.24, white_argb(142), 1.1);
        }
    }

    fn draw_orb_rings(&self, cx: f32, cy: f32, radius: f32, primary: Color, secondary: Color) {
        let stroke = (radius * 0.115).clamp(2.2, 6.0);
        self.draw_arc(
            cx,
            cy,
            radius * 0.62,
            ArcStyle {
                start_deg: 115.0,
                sweep_deg: 155.0,
                color: argb(242, primary),
                width: stroke,
            },
        );
        self.draw_arc(
            cx,
            cy,
            radius * 0.42,
            ArcStyle {
                start_deg: 128.0,
                sweep_deg: 138.0,
                color: argb(222, primary),
                width: stroke * 0.9,
            },
        );
        self.draw_arc(
            cx,
            cy,
            radius * 0.62,
            ArcStyle {
                start_deg: 298.0,
                sweep_deg: 145.0,
                color: argb(242, secondary),
                width: stroke,
            },
        );
        self.draw_arc(
            cx,
            cy,
            radius * 0.42,
            ArcStyle {
                start_deg: 310.0,
                sweep_deg: 120.0,
                color: argb(222, secondary),
                width: stroke * 0.9,
            },
        );
        self.fill_radial_glow(
            cx,
            cy,
            radius * 0.28,
            radius * 0.28,
            white_argb(150),
            argb(0, secondary),
        );
    }

    fn draw_orb_shield(&self, cx: f32, cy: f32, radius: f32, primary: Color, secondary: Color) {
        if let Some(shield) = Path::shield(cx, cy, radius * 1.12)
            && let Some(brush) = Brush::linear(
                cx - radius * 0.4,
                cy - radius * 0.5,
                cx + radius * 0.4,
                cy + radius * 0.5,
                argb(224, primary),
                argb(240, secondary),
            )
        {
            unsafe { GdipFillPath(self.0, brush.0, shield.0) };
            if let Some(pen) = Pen::round(white_argb(190), (radius * 0.032).clamp(1.0, 1.8)) {
                unsafe { GdipDrawPath(self.0, pen.0, shield.0) };
            }
        }
        let pen_w = (radius * 0.115).clamp(2.0, 5.2);
        let x1 = cx - radius * 0.22;
        let y1 = cy + radius * 0.02;
        let x2 = cx - radius * 0.05;
        let y2 = cy + radius * 0.19;
        let x3 = cx + radius * 0.26;
        let y3 = cy - radius * 0.17;
        self.draw_line(x1, y1, x2, y2, white_argb(248), pen_w);
        self.draw_line(x2, y2, x3, y3, white_argb(248), pen_w);
    }

    /// Draws fast multi-layered orbital radar ripples, degree ticks, tapered comet arc,
    /// and counter-rotating energy arcs. Returns the comet tip `(x, y)` for cached glow blitting.
    pub fn draw_orbital_scanner_rings(
        &self,
        cx: f32,
        cy: f32,
        outer_radius: f32,
        style: ScannerStyle,
    ) -> (f32, f32) {
        let elapsed = style.elapsed_secs;
        // 3 staggered smooth expanding sonar ripple rings.
        for phase_offset in [0.0_f32, 0.333, 0.666] {
            let p = (elapsed * 0.44 + phase_offset).fract();
            let ripple_r = outer_radius * (0.62 + p * 0.66);
            let alpha = ((1.0 - p).powi(3) * 74.0).round() as u8;
            if alpha > 2 {
                self.stroke_circle(
                    cx,
                    cy,
                    ripple_r,
                    argb(alpha, mix(style.primary, style.secondary, p)),
                    1.5,
                );
            }
        }

        // Subtle precision degree ticks outside the primary track.
        let tick_inner = outer_radius * 1.075;
        let tick_outer = outer_radius * 1.125;
        for i in 0..24 {
            let angle = (i as f32 / 24.0) * TAU + elapsed * 0.14;
            let (sin_a, cos_a) = angle.sin_cos();
            let alpha = if i % 6 == 0 { 88 } else { 36 };
            self.draw_line(
                cx + tick_inner * cos_a,
                cy + tick_inner * sin_a,
                cx + tick_outer * cos_a,
                cy + tick_outer * sin_a,
                white_argb(alpha),
                if i % 6 == 0 { 1.6 } else { 1.0 },
            );
        }

        let track_w = (outer_radius * 0.068).clamp(5.0, 9.5);
        self.stroke_circle(cx, cy, outer_radius, white_argb(24), track_w);

        // Single-pass tapered comet arc (12 segments, zero double-wide overlapping strokes).
        let comet_head_deg = (elapsed * 138.0) % 360.0;
        let segments = 12_usize;
        let total_sweep = 132.0_f32;
        let seg_sweep = total_sweep / segments as f32;
        for i in 0..segments {
            let frac = i as f32 / (segments - 1) as f32;
            let start = comet_head_deg - total_sweep + i as f32 * seg_sweep;
            let c = if frac > 0.78 {
                mix(style.primary, 0x00ff_ffff, (frac - 0.78) / 0.22 * 0.72)
            } else {
                mix(style.secondary, style.primary, frac / 0.78)
            };
            let core_alpha = (25.0 + frac * frac * 230.0).round() as u8;
            let seg_w = track_w * (0.35 + frac * 0.70);
            self.draw_arc(
                cx,
                cy,
                outer_radius,
                ArcStyle {
                    start_deg: start,
                    sweep_deg: seg_sweep + 1.4,
                    color: argb(core_alpha, c),
                    width: seg_w,
                },
            );
        }

        let rad = comet_head_deg * PI / 180.0;
        let tip_x = cx + outer_radius * rad.cos();
        let tip_y = cy + outer_radius * rad.sin();
        self.fill_circle(tip_x, tip_y, track_w * 0.52, white_argb(255));

        // Counter-rotating inner dual energy arcs + 2 orbiting satellite dots.
        let inner_r = outer_radius * 0.77;
        let inner_head = -(elapsed * 196.0) % 360.0;
        let inner_w = (outer_radius * 0.032).clamp(2.2, 4.2);
        self.draw_arc(
            cx,
            cy,
            inner_r,
            ArcStyle {
                start_deg: inner_head,
                sweep_deg: 64.0,
                color: argb(235, style.secondary),
                width: inner_w,
            },
        );
        self.draw_arc(
            cx,
            cy,
            inner_r,
            ArcStyle {
                start_deg: inner_head + 180.0,
                sweep_deg: 64.0,
                color: argb(195, style.primary),
                width: inner_w,
            },
        );
        for sat_offset in [0.0_f32, PI] {
            let sat_angle = -(elapsed * 196.0) * PI / 180.0 + sat_offset;
            let sx = cx + inner_r * sat_angle.cos();
            let sy = cy + inner_r * sat_angle.sin();
            self.fill_circle(sx, sy, inner_w * 0.95, white_argb(235));
        }

        (tip_x, tip_y)
    }

    /// Draws a circular live telemetry donut gauge (Disk / Memory / CPU).
    pub fn draw_ring_gauge(&self, cx: f32, cy: f32, radius: f32, style: RingStyle) {
        self.stroke_circle(cx, cy, radius, style.track, style.stroke_width);
        let sweep = (style.ratio.clamp(0.0, 1.0) * 360.0).max(0.0);
        if sweep < 1.0 {
            return;
        }
        let segments = ((sweep / 18.0).ceil() as usize).clamp(1, 20);
        let seg_sweep = sweep / segments as f32;
        for i in 0..segments {
            let t = if segments <= 1 {
                0.0
            } else {
                i as f32 / (segments - 1) as f32
            };
            let color = mix(style.primary, style.secondary, t);
            let start = -90.0 + i as f32 * seg_sweep;
            self.draw_arc(
                cx,
                cy,
                radius,
                ArcStyle {
                    start_deg: start,
                    sweep_deg: seg_sweep + 1.0,
                    color: argb(248, color),
                    width: style.stroke_width,
                },
            );
        }
    }

    /// Draws an 8-spoke rotating radial activity spinner with continuous floating-point fade.
    pub fn draw_activity_spinner(&self, cx: f32, cy: f32, radius: f32, phase: f32, color: Color) {
        let spokes = 8_usize;
        let inner = radius * 0.44;
        let stroke = (radius * 0.19).clamp(1.2, 2.2);
        let head = phase.rem_euclid(1.0) * spokes as f32;
        for i in 0..spokes {
            let angle = (i as f32 / spokes as f32) * TAU - PI * 0.5;
            let dist = (head - i as f32).rem_euclid(spokes as f32);
            let fade = (1.0 - dist / spokes as f32).powi(2);
            let alpha = (42.0 + fade * 213.0).round() as u8;
            let x1 = cx + inner * angle.cos();
            let y1 = cy + inner * angle.sin();
            let x2 = cx + radius * angle.cos();
            let y2 = cy + radius * angle.sin();
            self.draw_line(x1, y1, x2, y2, argb(alpha, color), stroke);
        }
    }

    /// Draws a crisp emerald circular checkmark badge for completed scan stages.
    pub fn draw_check_badge(&self, cx: f32, cy: f32, radius: f32, bg: Color, check: Color) {
        self.fill_circle(cx, cy, radius, argb(245, bg));
        let pen_w = (radius * 0.22).clamp(1.5, 2.6);
        let x1 = cx - radius * 0.36;
        let y1 = cy + radius * 0.04;
        let x2 = cx - radius * 0.08;
        let y2 = cy + radius * 0.34;
        let x3 = cx + radius * 0.40;
        let y3 = cy - radius * 0.26;
        self.draw_line(x1, y1, x2, y2, argb(255, check), pen_w);
        self.draw_line(x2, y2, x3, y3, argb(255, check), pen_w);
    }

    /// Draws a dotted circular outline for pending scan stages.
    pub fn draw_dotted_circle(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        let dots = 10_usize;
        let dot_r = (radius * 0.14).clamp(0.9, 1.5);
        for i in 0..dots {
            let angle = (i as f32 / dots as f32) * TAU;
            self.fill_circle(
                cx + radius * angle.cos(),
                cy + radius * angle.sin(),
                dot_r,
                color,
            );
        }
    }

    /// SF-Symbol-inspired magnifying glass vector icon.
    pub fn draw_search_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.24).clamp(1.3, 2.0);
        let lr = r * 0.62;
        let lx = cx - r * 0.14;
        let ly = cy - r * 0.14;
        self.stroke_circle(lx, ly, lr, color, stroke);
        let d = lr * 0.72;
        self.draw_line(lx + d, ly + d, cx + r * 0.86, cy + r * 0.86, color, stroke);
    }

    /// Crisp rounded `×` clear button icon.
    pub fn draw_close_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.30).clamp(1.3, 1.9);
        let d = r * 0.62;
        self.draw_line(cx - d, cy - d, cx + d, cy + d, color, stroke);
        self.draw_line(cx + d, cy - d, cx - d, cy + d, color, stroke);
    }

    /// Circular refresh arrow icon.
    pub fn draw_refresh_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.24).clamp(1.3, 1.8);
        let ar = r * 0.78;
        self.draw_arc(
            cx,
            cy,
            ar,
            ArcStyle {
                start_deg: -55.0,
                sweep_deg: 280.0,
                color,
                width: stroke,
            },
        );
        // Arrowhead at the top-right end (-55°).
        let ang = -55.0_f32.to_radians();
        let tx = cx + ar * ang.cos();
        let ty = cy + ar * ang.sin();
        self.draw_line(tx, ty, tx - r * 0.42, ty - r * 0.04, color, stroke);
        self.draw_line(tx, ty, tx - r * 0.02, ty - r * 0.44, color, stroke);
    }

    /// Upward arrow icon for navigating to a parent folder.
    pub fn draw_chevron_up_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.26).clamp(1.3, 1.9);
        let top = cy - r * 0.64;
        let bot = cy + r * 0.68;
        self.draw_line(cx, bot, cx, top, color, stroke);
        self.draw_line(cx, top, cx - r * 0.56, top + r * 0.56, color, stroke);
        self.draw_line(cx, top, cx + r * 0.56, top + r * 0.56, color, stroke);
    }

    /// Minimal outline shield icon for Admin and protected system items.
    pub fn draw_shield_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        if let Some(path) = Path::shield(cx, cy, r * 1.88)
            && let Some(pen) = Pen::round(color, (r * 0.24).clamp(1.2, 1.8))
        {
            unsafe { GdipDrawPath(self.0, pen.0, path.0) };
        }
    }

    /// Minimal geometric gear icon for Settings.
    pub fn draw_gear_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.23).clamp(1.2, 1.7);
        self.stroke_circle(cx, cy, r * 0.46, color, stroke);
        for i in 0..6 {
            let a = (i as f32 / 6.0) * TAU;
            let (s, c) = a.sin_cos();
            self.draw_line(
                cx + r * 0.56 * c,
                cy + r * 0.56 * s,
                cx + r * 0.88 * c,
                cy + r * 0.88 * s,
                color,
                stroke,
            );
        }
    }

    /// Minimal globe icon for the external portfolio link.
    pub fn draw_globe_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.22).clamp(1.2, 1.7);
        self.stroke_circle(cx, cy, r * 0.88, color, stroke);
        self.draw_line(cx - r * 0.86, cy, cx + r * 0.86, cy, color, stroke * 0.85);
        self.draw_ellipse_stroke(cx, cy, r * 0.44, r * 0.88, color, stroke * 0.85);
    }

    /// Minimal git-branch icon for the open-source repository link.
    pub fn draw_git_branch_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.23).clamp(1.2, 1.7);
        let nr = (r * 0.24).max(1.2);
        let lx = cx - r * 0.42;
        let rx = cx + r * 0.46;
        self.fill_circle(lx, cy - r * 0.56, nr, color);
        self.fill_circle(lx, cy + r * 0.56, nr, color);
        self.fill_circle(rx, cy - r * 0.24, nr, color);
        self.draw_line(lx, cy - r * 0.56, lx, cy + r * 0.56, color, stroke);
        self.draw_line(rx, cy - r * 0.24, rx, cy + r * 0.14, color, stroke);
        self.draw_line(rx, cy + r * 0.14, lx, cy + r * 0.44, color, stroke);
    }

    /// Crisp vector folder icon for Disk Analyzer directory rows.
    pub fn draw_folder_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.22).clamp(1.2, 1.7);
        let w = r * 1.72;
        let h = r * 1.24;
        let left = cx - w * 0.5;
        let top = cy - h * 0.38;
        let body = Rect::new(
            left.round() as i32,
            top.round() as i32,
            w.round() as i32,
            h.round() as i32,
        );
        self.fill_round_rect(
            body,
            (r * 0.28).max(2.0),
            (color & 0x00ff_ffff) | (46_u32 << 24),
        );
        self.stroke_round_rect(body, (r * 0.28).max(2.0), color, stroke);
        // Subtle folder top-left tab line.
        let tab_y = top - r * 0.20;
        self.draw_line(left + r * 0.14, top, left + r * 0.24, tab_y, color, stroke);
        self.draw_line(
            left + r * 0.24,
            tab_y,
            left + w * 0.42,
            tab_y,
            color,
            stroke,
        );
        self.draw_line(left + w * 0.42, tab_y, left + w * 0.52, top, color, stroke);
    }

    /// Crisp vector document icon for Disk Analyzer file rows.
    pub fn draw_file_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.22).clamp(1.2, 1.7);
        let w = r * 1.28;
        let h = r * 1.62;
        let body = Rect::new(
            (cx - w * 0.5).round() as i32,
            (cy - h * 0.5).round() as i32,
            w.round() as i32,
            h.round() as i32,
        );
        self.fill_round_rect(
            body,
            (r * 0.24).max(2.0),
            (color & 0x00ff_ffff) | (42_u32 << 24),
        );
        self.stroke_round_rect(body, (r * 0.24).max(2.0), color, stroke);
        // Two clean inner text lines.
        let lx = cx - w * 0.28;
        let rx = cx + w * 0.28;
        self.draw_line(lx, cy - h * 0.12, rx, cy - h * 0.12, color, stroke * 0.85);
        self.draw_line(
            lx,
            cy + h * 0.16,
            cx + w * 0.10,
            cy + h * 0.16,
            color,
            stroke * 0.85,
        );
    }

    /// Minimal rounded alert emblem for the confirmation dock.
    pub fn draw_warning_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let stroke = (r * 0.20).clamp(1.3, 1.9);
        self.stroke_circle(cx, cy, r * 0.92, color, stroke);
        self.draw_line(cx, cy - r * 0.44, cx, cy + r * 0.10, color, stroke * 1.1);
        self.fill_circle(cx, cy + r * 0.44, stroke * 0.62, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::glass::rgb;

    #[test]
    fn converts_win32_colorref_to_gdiplus_argb() {
        let color = rgb(0x12, 0x34, 0x56);
        assert_eq!(argb(0xab, color), 0xab12_3456);
        assert_eq!(white_argb(0x80), 0x80ff_ffff);
    }
}
