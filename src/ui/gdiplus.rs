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
    fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: Handle,
    ) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(hdc: Handle, graphics: *mut Handle) -> i32;
    fn GdipDeleteGraphics(graphics: Handle) -> i32;
    fn GdipSetSmoothingMode(graphics: Handle, mode: i32) -> i32;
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
    fn GdipDrawLine(
        graphics: Handle,
        pen: Handle,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> i32;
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
        // GdiplusStartup initializes GDI+ synchronously and writes a valid token when returning OK.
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
            // All Graphics, Brush, Pen, and Path wrappers are dropped before Session exits.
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

pub fn white_argb(alpha: u8) -> u32 {
    ((alpha as u32) << 24) | 0x00ff_ffff
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbKind {
    Apps,
    SmartClean,
    DiskAnalyzer,
    SystemRepair,
}

#[derive(Clone, Copy)]
pub struct OrbStyle {
    pub kind: OrbKind,
    pub primary: Color,
    pub secondary: Color,
    pub pulse: f32,
}

#[derive(Clone, Copy)]
pub struct GlowStyle {
    pub start: Color,
    pub end: Color,
    pub glow_strength: f32,
    pub rim: u32,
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
struct ArcStyle {
    start_deg: f32,
    sweep_deg: f32,
    color: u32,
    width: f32,
}

pub struct Graphics(Handle);

impl Drop for Graphics {
    fn drop(&mut self) {
        // Only valid GpGraphics pointers created by GdipCreateFromHDC are stored here.
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

struct Path(Handle);

impl Path {
    fn new() -> Option<Self> {
        let mut handle = null_mut();
        // GdipCreatePath allocates a new GpPath owned by this wrapper.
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
        // Four symmetric concave cubic Beziers create the luminous Super Mac star emblem.
        unsafe {
            GdipAddPathBezier(path.0, cx, cy - r, cx + c, cy - c, cx + c, cy - c, cx + r, cy);
            GdipAddPathBezier(path.0, cx + r, cy, cx + c, cy + c, cx + c, cy + c, cx, cy + r);
            GdipAddPathBezier(path.0, cx, cy + r, cx - c, cy + c, cx - c, cy + c, cx - r, cy);
            GdipAddPathBezier(path.0, cx - r, cy, cx - c, cy - c, cx - c, cy - c, cx, cy - r);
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
        // Symmetric shield silhouette using smooth cubic Beziers.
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
        // GDI+ fails with OutOfMemory if start and end points are identical.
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
    /// Creates an anti-aliased GDI+ Graphics wrapper targeting a valid HDC.
    /// The caller must drop this wrapper before releasing the HDC or issuing GDI text calls.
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

    fn stroke_round_rect(&self, rect: Rect, radius: f32, stroke: u32, width: f32) {
        let Some(path) = Path::rounded_rect(rect, radius) else {
            return;
        };
        let Some(pen) = Pen::round(stroke, width) else {
            return;
        };
        unsafe { GdipDrawPath(self.0, pen.0, path.0) };
    }

    /// Draws a frosted-glass rounded card with a gradient fill, subtle top specular line, and rim.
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
            let inset = radius.clamp(4.0, (rect.width() as f32 * 0.25).max(4.0));
            let x1 = rect.left as f32 + inset;
            let x2 = rect.right as f32 - inset;
            let y = rect.top as f32 + 1.25;
            if x2 > x1 + 2.0
                && let Some(pen) = Pen::round(white_argb(highlight_alpha), 1.0)
            {
                unsafe { GdipDrawLine(self.0, pen.0, x1, y, x2, y) };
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

    /// Draws a glowing pill button with an inner top radial sheen and crisp rim.
    pub fn draw_glow_pill(&self, rect: Rect, radius: f32, style: GlowStyle) {
        let cx = rect.left as f32 + rect.width() as f32 * 0.5;
        let cy = rect.top as f32 + rect.height() as f32 * 0.5;
        let w = rect.width() as f32;
        let h = rect.height() as f32;
        self.fill_round_rect_diagonal(rect, radius, argb(248, style.start), argb(248, style.end));
        if style.glow_strength > 0.01 {
            let alpha = (style.glow_strength.clamp(0.0, 1.0) * 90.0).round() as u8;
            self.fill_radial_glow(
                cx,
                cy - h * 0.25,
                (w * 0.48).max(1.0),
                (h * 0.55).max(1.0),
                white_argb(alpha),
                white_argb(0),
            );
        }
        let top_sheen = Rect::new(
            rect.left + 2,
            rect.top + 2,
            rect.width().saturating_sub(4),
            (rect.height() / 2).max(2),
        );
        self.fill_round_rect_gradient(
            top_sheen,
            (radius - 2.0).max(2.0),
            white_argb(66),
            white_argb(0),
            true,
        );
        let stroke_rect = Rect::new(
            rect.left,
            rect.top,
            rect.width().saturating_sub(1),
            rect.height().saturating_sub(1),
        );
        self.stroke_round_rect(stroke_rect, radius, style.rim, 1.25);
    }

    /// Draws the signature circular glowing Scan/Map orb button.
    pub fn draw_scan_orb_button(&self, cx: f32, cy: f32, r: f32, style: GlowStyle) {
        let glow_alpha = (style.glow_strength.clamp(0.0, 1.0) * 125.0).round() as u8;
        let mid = mix(style.start, style.end, 0.45);
        self.fill_radial_glow(
            cx,
            cy,
            r * 1.38,
            r * 1.38,
            argb(glow_alpha, mid),
            argb(0, mid),
        );
        self.fill_circle_gradient(cx, cy, r, argb(252, style.start), argb(252, style.end));
        // Soft top-left specular crescent inside the circular button.
        let sheen_r = r * 0.80;
        self.fill_radial_glow(
            cx - r * 0.24,
            cy - r * 0.28,
            sheen_r * 0.85,
            sheen_r * 0.60,
            white_argb(85),
            white_argb(0),
        );
        self.draw_arc(
            cx,
            cy,
            r - 2.5,
            ArcStyle {
                start_deg: 200.0,
                sweep_deg: 110.0,
                color: white_argb(92),
                width: 1.6,
            },
        );
        self.stroke_circle(cx, cy, r - 0.5, style.rim, 1.4);
    }

    /// Draws a translucent Super Mac glass sphere orb with radial halo and mode-specific emblem.
    pub fn draw_hero_orb(&self, cx: f32, cy: f32, radius: f32, style: OrbStyle) {
        let p = style.pulse.clamp(0.0, 1.0);
        let halo_r = radius * (1.72 + p * 0.14);
        let halo_alpha = (72.0 + p * 38.0).round() as u8;
        let halo_mid = mix(style.primary, style.secondary, 0.42);
        self.fill_radial_glow(
            cx,
            cy,
            halo_r,
            halo_r,
            argb(halo_alpha, halo_mid),
            argb(0, halo_mid),
        );

        // Translucent frosted glass shell.
        self.fill_circle_gradient(
            cx,
            cy,
            radius,
            argb(122, mix(style.primary, 0x00ff_ffff, 0.30)),
            argb(98, mix(style.secondary, 0x001a_1230, 0.25)),
        );
        // Subtle inner secondary bounce glow at bottom-right.
        self.fill_radial_glow(
            cx + radius * 0.30,
            cy + radius * 0.34,
            radius * 0.72,
            radius * 0.66,
            argb(105, style.secondary),
            argb(0, style.secondary),
        );
        // Top-left bright specular reflection matching glass refraction.
        self.fill_radial_glow(
            cx - radius * 0.30,
            cy - radius * 0.32,
            radius * 0.62,
            radius * 0.48,
            white_argb(128),
            white_argb(0),
        );
        self.draw_arc(
            cx,
            cy,
            radius * 0.89,
            ArcStyle {
                start_deg: 198.0,
                sweep_deg: 92.0,
                color: white_argb(165),
                width: (radius * 0.05).clamp(1.2, 2.8),
            },
        );
        self.draw_arc(
            cx,
            cy,
            radius * 0.90,
            ArcStyle {
                start_deg: 24.0,
                sweep_deg: 78.0,
                color: argb(115, style.secondary),
                width: (radius * 0.032).clamp(1.0, 2.0),
            },
        );
        self.stroke_circle(
            cx,
            cy,
            radius - 0.6,
            white_argb(95),
            (radius * 0.03).clamp(1.0, 1.8),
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
            radius * 0.64,
            radius * 0.64,
            argb(175, glow_color),
            argb(0, glow_color),
        );
        if let Some(outer) = Path::sparkle(cx, cy, radius * 0.56)
            && let Some(brush) = Brush::linear(
                cx - radius * 0.5,
                cy - radius * 0.5,
                cx + radius * 0.5,
                cy + radius * 0.5,
                argb(240, secondary),
                argb(245, primary),
            )
        {
            unsafe { GdipFillPath(self.0, brush.0, outer.0) };
        }
        if let Some(core) = Path::sparkle(cx, cy, radius * 0.34)
            && let Some(brush) = Brush::solid(white_argb(228))
        {
            unsafe { GdipFillPath(self.0, brush.0, core.0) };
        }
    }

    fn draw_orb_tiles(&self, cx: f32, cy: f32, radius: f32, primary: Color, secondary: Color) {
        let s = radius * 0.72;
        let layers = [
            (-0.22_f32, -0.14_f32, 110_u8),
            (-0.06, -0.04, 155),
            (0.10, 0.08, 225),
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
                argb(alpha.saturating_sub(25), fill_b),
            );
            self.stroke_round_rect(rect, s * 0.24, white_argb(120), 1.1);
        }
    }

    fn draw_orb_rings(&self, cx: f32, cy: f32, radius: f32, primary: Color, secondary: Color) {
        let stroke = (radius * 0.11).clamp(2.2, 6.0);
        self.draw_arc(
            cx,
            cy,
            radius * 0.62,
            ArcStyle {
                start_deg: 115.0,
                sweep_deg: 155.0,
                color: argb(235, primary),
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
                color: argb(215, primary),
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
                color: argb(235, secondary),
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
                color: argb(215, secondary),
                width: stroke * 0.9,
            },
        );
        self.fill_radial_glow(
            cx,
            cy,
            radius * 0.26,
            radius * 0.26,
            white_argb(140),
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
                argb(210, primary),
                argb(230, secondary),
            )
        {
            unsafe { GdipFillPath(self.0, brush.0, shield.0) };
            if let Some(pen) = Pen::round(white_argb(175), (radius * 0.032).clamp(1.0, 1.8)) {
                unsafe { GdipDrawPath(self.0, pen.0, shield.0) };
            }
        }
        let pen_w = (radius * 0.11).clamp(2.0, 5.2);
        let x1 = cx - radius * 0.22;
        let y1 = cy + radius * 0.02;
        let x2 = cx - radius * 0.05;
        let y2 = cy + radius * 0.19;
        let x3 = cx + radius * 0.26;
        let y3 = cy - radius * 0.17;
        self.draw_line(x1, y1, x2, y2, white_argb(242), pen_w);
        self.draw_line(x2, y2, x3, y3, white_argb(242), pen_w);
    }

    /// Draws the live Super Mac dual-ring orbital scanner with radar ripples and glowing comet tip.
    pub fn draw_orbital_scanner(
        &self,
        cx: f32,
        cy: f32,
        outer_radius: f32,
        style: OrbStyle,
        elapsed_secs: f32,
    ) {
        // Two staggered expanding translucent radar ripple rings.
        for phase_offset in [0.0_f32, 0.5] {
            let p = (elapsed_secs * 0.42 + phase_offset).fract();
            let ripple_r = outer_radius * (0.58 + p * 0.62);
            let alpha = ((1.0 - p).powi(2) * 58.0).round() as u8;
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

        // Subtle outer track ring.
        let track_w = (outer_radius * 0.068).clamp(5.0, 9.0);
        self.stroke_circle(cx, cy, outer_radius, white_argb(28), track_w);

        // Outer clockwise gradient comet arc (118 degrees total sweep) with soft bloom.
        let comet_head_deg = (elapsed_secs * 128.0) % 360.0;
        let segments = 14_usize;
        let total_sweep = 118.0_f32;
        let seg_sweep = total_sweep / segments as f32;
        for i in 0..segments {
            let frac = i as f32 / (segments - 1) as f32;
            let start = comet_head_deg - total_sweep + i as f32 * seg_sweep;
            let c = mix(style.secondary, style.primary, frac);
            let glow_alpha = (frac * 54.0).round() as u8;
            let core_alpha = (72.0 + frac * 183.0).round() as u8;
            self.draw_arc(
                cx,
                cy,
                outer_radius,
                ArcStyle {
                    start_deg: start,
                    sweep_deg: seg_sweep + 1.2,
                    color: argb(glow_alpha, c),
                    width: track_w * 2.2,
                },
            );
            self.draw_arc(
                cx,
                cy,
                outer_radius,
                ArcStyle {
                    start_deg: start,
                    sweep_deg: seg_sweep + 1.2,
                    color: argb(core_alpha, c),
                    width: track_w,
                },
            );
        }

        // Bright white glowing comet tip at the leading edge of the outer arc.
        let rad = comet_head_deg * PI / 180.0;
        let tip_x = cx + outer_radius * rad.cos();
        let tip_y = cy + outer_radius * rad.sin();
        self.fill_radial_glow(
            tip_x,
            tip_y,
            track_w * 2.1,
            track_w * 2.1,
            white_argb(190),
            argb(0, style.primary),
        );
        self.fill_circle(tip_x, tip_y, track_w * 0.48, white_argb(255));

        // Inner counter-clockwise accent arc (58 degrees sweep).
        let inner_r = outer_radius * 0.78;
        let inner_head = -(elapsed_secs * 182.0) % 360.0;
        let inner_w = (outer_radius * 0.030).clamp(2.2, 4.0);
        self.draw_arc(
            cx,
            cy,
            inner_r,
            ArcStyle {
                start_deg: inner_head,
                sweep_deg: 58.0,
                color: argb(220, style.secondary),
                width: inner_w,
            },
        );

        // Centered gently breathing floating orb.
        let bob = (elapsed_secs * 2.3).sin() * (outer_radius * 0.028);
        let orb_r = outer_radius * 0.49;
        let pulse = 0.5 + 0.5 * (elapsed_secs * 2.8).sin();
        self.draw_hero_orb(
            cx,
            cy + bob,
            orb_r,
            OrbStyle {
                pulse,
                ..style
            },
        );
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
                    color: argb(245, color),
                    width: style.stroke_width,
                },
            );
        }
    }

    /// Draws an 8-spoke rotating radial activity spinner matching Super Mac's active stage card.
    pub fn draw_activity_spinner(&self, cx: f32, cy: f32, radius: f32, phase: f32, color: Color) {
        let spokes = 8_usize;
        let inner = radius * 0.44;
        let stroke = (radius * 0.19).clamp(1.2, 2.2);
        let head = (phase * spokes as f32) as usize % spokes;
        for i in 0..spokes {
            let angle = (i as f32 / spokes as f32) * TAU - PI * 0.5;
            let dist = (head + spokes - i) % spokes;
            let fade = 1.0 - (dist as f32 / spokes as f32);
            let alpha = (55.0 + fade * 195.0).round() as u8;
            let x1 = cx + inner * angle.cos();
            let y1 = cy + inner * angle.sin();
            let x2 = cx + radius * angle.cos();
            let y2 = cy + radius * angle.sin();
            self.draw_line(x1, y1, x2, y2, argb(alpha, color), stroke);
        }
    }

    /// Draws a crisp emerald circular checkmark badge for completed scan stages.
    pub fn draw_check_badge(&self, cx: f32, cy: f32, radius: f32, bg: Color, check: Color) {
        self.fill_circle(cx, cy, radius, argb(240, bg));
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
            self.fill_circle(cx + radius * angle.cos(), cy + radius * angle.sin(), dot_r, color);
        }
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
