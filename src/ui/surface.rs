use std::ptr::null_mut;

use super::gdiplus::{self, OrbKind, OrbStyle, RingStyle};
use super::glass::{Color, Rect, Theme, mix};
use crate::win::Handle;

const SRCCOPY: u32 = 0x00cc_0020;
const DIB_RGB_COLORS: u32 = 0;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const NEBULA_W: i32 = 320;
const NEBULA_H: i32 = 200;
const GLOW_SPRITE_SIZE: i32 = 128;

#[repr(C)]
#[derive(Clone, Copy)]
struct BlendFunction {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(source: Handle) -> Handle;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut u8,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
    fn GdiFlush() -> i32;
    fn BitBlt(
        target: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        source: Handle,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
}

#[link(name = "msimg32")]
unsafe extern "system" {
    fn AlphaBlend(
        dest: Handle,
        dx: i32,
        dy: i32,
        dw: i32,
        dh: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: BlendFunction,
    ) -> i32;
}

/// Allocates a top-down 32-bit DIB section and selects it into a compatible memory DC.
fn create_dib32(
    ref_dc: Handle,
    width: i32,
    height: i32,
) -> Option<(Handle, Handle, Handle, *mut u8)> {
    let w = width.max(1);
    let h = height.max(1);
    let info = BitmapInfo {
        header: BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: w,
            bi_height: -h,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: (w * h * 4) as u32,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        colors: [0],
    };
    let mut bits: *mut u8 = null_mut();
    unsafe {
        let owns_screen = ref_dc.is_null();
        let screen = if owns_screen {
            GetDC(null_mut())
        } else {
            ref_dc
        };
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let dc = if !bitmap.is_null() {
            CreateCompatibleDC(screen)
        } else {
            null_mut()
        };
        if owns_screen {
            ReleaseDC(null_mut(), screen);
        }
        if bitmap.is_null() || dc.is_null() || bits.is_null() {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
            return None;
        }
        let old = SelectObject(dc, bitmap);
        Some((dc, bitmap, old, bits))
    }
}

/// Persistent window-sized 32-bit top-down DIB backbuffer with a single reusable GDI+ context.
/// Eliminates per-frame DDB locking and `Graphics::from_hdc` overhead.
pub struct Backbuffer {
    dc: Handle,
    bitmap: Handle,
    old: Handle,
    bits: *mut u8,
    gfx: Option<gdiplus::BitmapGraphics>,
    width: i32,
    height: i32,
}

impl Default for Backbuffer {
    fn default() -> Self {
        Self {
            dc: null_mut(),
            bitmap: null_mut(),
            old: null_mut(),
            bits: null_mut(),
            gfx: None,
            width: 0,
            height: 0,
        }
    }
}

impl Backbuffer {
    pub fn ensure(&mut self, target_dc: Handle, width: i32, height: i32) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        if !self.dc.is_null() && !self.bitmap.is_null() && self.width == w && self.height == h {
            return true;
        }
        self.release();
        let Some((dc, bitmap, old, bits)) = create_dib32(target_dc, w, h) else {
            return false;
        };
        // Safety: `bits` stays valid until `release()` drops `gfx` before deleting `bitmap`.
        let gfx = unsafe { gdiplus::BitmapGraphics::from_rgb32_scan0(w, h, bits) };
        self.dc = dc;
        self.bitmap = bitmap;
        self.old = old;
        self.bits = bits;
        self.gfx = gfx;
        self.width = w;
        self.height = h;
        true
    }

    pub fn dc(&self) -> Handle {
        self.dc
    }

    pub fn graphics(&self) -> Option<&gdiplus::Graphics> {
        self.gfx.as_ref().map(gdiplus::BitmapGraphics::graphics)
    }

    pub fn gdi_flush(&self) {
        unsafe { GdiFlush() };
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn present(&self, target_dc: Handle, dirty: Rect) {
        if self.dc.is_null() {
            return;
        }
        let left = dirty.left.clamp(0, self.width);
        let top = dirty.top.clamp(0, self.height);
        let right = dirty.right.clamp(left, self.width);
        let bottom = dirty.bottom.clamp(top, self.height);
        let w = right - left;
        let h = bottom - top;
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            BitBlt(target_dc, left, top, w, h, self.dc, left, top, SRCCOPY);
        }
    }

    pub fn present_full(&self, target_dc: Handle) {
        if self.dc.is_null() {
            return;
        }
        unsafe {
            BitBlt(
                target_dc,
                0,
                0,
                self.width,
                self.height,
                self.dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }

    fn blit_opaque(&self, target_dc: Handle, alpha: u8) {
        if self.dc.is_null() || alpha == 0 {
            return;
        }
        unsafe {
            if alpha == 255 {
                BitBlt(
                    target_dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    self.dc,
                    0,
                    0,
                    SRCCOPY,
                );
            } else {
                let blend = BlendFunction {
                    blend_op: AC_SRC_OVER,
                    blend_flags: 0,
                    source_constant_alpha: alpha,
                    alpha_format: 0,
                };
                AlphaBlend(
                    target_dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    self.dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    blend,
                );
            }
        }
    }

    fn release(&mut self) {
        // Critical teardown order: drop BitmapGraphics before restoring/deleting the DIB.
        self.gfx = None;
        unsafe {
            if !self.dc.is_null() {
                if !self.old.is_null() {
                    SelectObject(self.dc, self.old);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                DeleteDC(self.dc);
            }
        }
        self.dc = null_mut();
        self.bitmap = null_mut();
        self.old = null_mut();
        self.bits = null_mut();
        self.width = 0;
        self.height = 0;
    }
}

impl Drop for Backbuffer {
    fn drop(&mut self) {
        self.release();
    }
}

/// Cached 32-bit top-down premultiplied ARGB sprite blitted via AlphaBlend.
pub struct Sprite {
    dc: Handle,
    bitmap: Handle,
    old: Handle,
    width: i32,
    height: i32,
}

impl Sprite {
    fn new_pargb(width: i32, height: i32, draw: impl FnOnce(&gdiplus::Graphics)) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let (dc, bitmap, old, bits) = create_dib32(null_mut(), w, h)?;
        // BitmapGraphics wraps the live DIB buffer; it must drop before returning the sprite.
        if let Some(bg) = unsafe { gdiplus::BitmapGraphics::from_pargb_scan0(w, h, bits) } {
            draw(bg.graphics());
        } else {
            unsafe {
                SelectObject(dc, old);
                DeleteObject(bitmap);
                DeleteDC(dc);
            }
            return None;
        }
        Some(Self {
            dc,
            bitmap,
            old,
            width: w,
            height: h,
        })
    }

    /// Generates a smooth cubic-falloff premultiplied BGRA radial glow sprite in pure Rust.
    pub fn new_radial_glow(size: i32, color: Color) -> Option<Self> {
        let s = size.max(8);
        let (dc, bitmap, old, bits) = create_dib32(null_mut(), s, s)?;
        let r_col = (color & 0xff) as f32;
        let g_col = ((color >> 8) & 0xff) as f32;
        let b_col = ((color >> 16) & 0xff) as f32;
        let len = (s * s * 4) as usize;
        // Safety: `bits` points to a newly created top-down `s * s * 4` DIB buffer.
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let half = (s as f32 - 1.0) * 0.5;
        let inv_half = 1.0 / half.max(1.0);
        for y in 0..s {
            let dy = (y as f32 - half) * inv_half;
            let row_off = (y * s * 4) as usize;
            for x in 0..s {
                let dx = (x as f32 - half) * inv_half;
                let d2 = dx * dx + dy * dy;
                let i = row_off + (x * 4) as usize;
                if d2 >= 1.0 {
                    pixels[i] = 0;
                    pixels[i + 1] = 0;
                    pixels[i + 2] = 0;
                    pixels[i + 3] = 0;
                } else {
                    let f = (1.0 - d2).powi(3);
                    let a = (f * 255.0).round() as u8;
                    pixels[i] = (b_col * f).round() as u8;
                    pixels[i + 1] = (g_col * f).round() as u8;
                    pixels[i + 2] = (r_col * f).round() as u8;
                    pixels[i + 3] = a;
                }
            }
        }
        Some(Self {
            dc,
            bitmap,
            old,
            width: s,
            height: s,
        })
    }

    /// Generates an opaque obsidian vertical gradient + 3-lobe ambient nebula with 2x2 dithering.
    /// Runs in < 0.4ms on the CPU, eliminating slow GDI+ full-window PathGradientBrush stalls.
    pub fn new_nebula(
        width: i32,
        height: i32,
        bg: Color,
        accent_a: Color,
        accent_b: Color,
    ) -> Option<Self> {
        let w = width.max(16);
        let h = height.max(16);
        let (dc, bitmap, old, bits) = create_dib32(null_mut(), w, h)?;
        let top = mix(bg, accent_a, 0.14);
        let (top_r, top_g, top_b) = unpack_rgb(top);
        let (bg_r, bg_g, bg_b) = unpack_rgb(bg);
        let (a_r, a_g, a_b) = unpack_rgb(accent_a);
        let (b_r, b_g, b_b) = unpack_rgb(accent_b);

        // 2x2 Bayer dithering pattern to eliminate dark-gradient banding.
        const BAYER: [[f32; 2]; 2] = [[-0.5, 0.25], [0.5, -0.25]];
        let lobes = [
            (
                0.62_f32, 0.08_f32, 0.48_f32, 0.48_f32, 0.30_f32, a_r, a_g, a_b,
            ),
            (
                0.28_f32, 0.90_f32, 0.42_f32, 0.42_f32, 0.21_f32, b_r, b_g, b_b,
            ),
            (
                0.90_f32, 0.56_f32, 0.32_f32, 0.40_f32, 0.15_f32, b_r, b_g, b_b,
            ),
        ];

        let len = (w * h * 4) as usize;
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let inv_w = 1.0 / (w as f32 - 1.0).max(1.0);
        let inv_h = 1.0 / (h as f32 - 1.0).max(1.0);

        for y in 0..h {
            let fy = y as f32 * inv_h;
            let base_r = top_r + (bg_r - top_r) * fy;
            let base_g = top_g + (bg_g - top_g) * fy;
            let base_b = top_b + (bg_b - top_b) * fy;
            let row_off = (y * w * 4) as usize;
            let bayer_row = BAYER[(y & 1) as usize];
            for x in 0..w {
                let fx = x as f32 * inv_w;
                let mut r = base_r;
                let mut g = base_g;
                let mut b = base_b;
                for &(cx, cy, rx, ry, strength, lr, lg, lb) in &lobes {
                    let dx = (fx - cx) / rx;
                    let dy = (fy - cy) / ry;
                    let d2 = dx * dx + dy * dy;
                    if d2 < 1.0 {
                        let wgt = (1.0 - d2).powi(2) * strength;
                        r += (lr - r) * wgt;
                        g += (lg - g) * wgt;
                        b += (lb - b) * wgt;
                    }
                }
                let dither = bayer_row[(x & 1) as usize] * 0.9;
                let i = row_off + (x * 4) as usize;
                pixels[i] = (b + dither).clamp(0.0, 255.0).round() as u8;
                pixels[i + 1] = (g + dither).clamp(0.0, 255.0).round() as u8;
                pixels[i + 2] = (r + dither).clamp(0.0, 255.0).round() as u8;
                pixels[i + 3] = 255;
            }
        }
        Some(Self {
            dc,
            bitmap,
            old,
            width: w,
            height: h,
        })
    }

    fn blit_centered(&self, target_dc: Handle, cx: i32, cy: i32, alpha: u8) {
        if self.dc.is_null() || alpha == 0 {
            return;
        }
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: alpha,
            alpha_format: AC_SRC_ALPHA,
        };
        let x = cx - self.width / 2;
        let y = cy - self.height / 2;
        unsafe {
            AlphaBlend(
                target_dc,
                x,
                y,
                self.width,
                self.height,
                self.dc,
                0,
                0,
                self.width,
                self.height,
                blend,
            );
        }
    }

    fn blit_scaled_centered(&self, target_dc: Handle, cx: i32, cy: i32, size: i32, alpha: u8) {
        if self.dc.is_null() || alpha == 0 || size <= 0 {
            return;
        }
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: alpha,
            alpha_format: AC_SRC_ALPHA,
        };
        let x = cx - size / 2;
        let y = cy - size / 2;
        unsafe {
            AlphaBlend(
                target_dc,
                x,
                y,
                size,
                size,
                self.dc,
                0,
                0,
                self.width,
                self.height,
                blend,
            );
        }
    }

    /// Blits a premultiplied radial glow sprite stretched to elliptical radii `(rx, ry)`.
    pub fn blit_glow(&self, target_dc: Handle, cx: i32, cy: i32, rx: i32, ry: i32, alpha: u8) {
        if self.dc.is_null() || alpha == 0 || rx <= 0 || ry <= 0 {
            return;
        }
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: alpha,
            alpha_format: AC_SRC_ALPHA,
        };
        unsafe {
            AlphaBlend(
                target_dc,
                cx - rx,
                cy - ry,
                rx * 2,
                ry * 2,
                self.dc,
                0,
                0,
                self.width,
                self.height,
                blend,
            );
        }
    }

    /// Smoothly stretches an opaque sprite across the full destination surface.
    pub fn blit_stretch_opaque(&self, target_dc: Handle, dst_w: i32, dst_h: i32) {
        if self.dc.is_null() || dst_w <= 0 || dst_h <= 0 {
            return;
        }
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: 0,
        };
        unsafe {
            AlphaBlend(
                target_dc,
                0,
                0,
                dst_w,
                dst_h,
                self.dc,
                0,
                0,
                self.width,
                self.height,
                blend,
            );
        }
    }
}

impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                if !self.old.is_null() {
                    SelectObject(self.dc, self.old);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                DeleteDC(self.dc);
            }
        }
    }
}

fn unpack_rgb(color: Color) -> (f32, f32, f32) {
    (
        (color & 0xff) as f32,
        ((color >> 8) & 0xff) as f32,
        ((color >> 16) & 0xff) as f32,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct BackdropKey {
    width: i32,
    height: i32,
    mode_idx: usize,
    contrast: bool,
}

/// Caches the fast procedural nebula backdrop and floating sidebar glass once per resize/mode switch.
#[derive(Default)]
pub struct BackdropCache {
    current: Backbuffer,
    previous: Backbuffer,
    has_previous: bool,
    key: BackdropKey,
}

impl BackdropCache {
    pub fn ensure(
        &mut self,
        target_dc: Handle,
        width: i32,
        height: i32,
        mode_idx: usize,
        contrast: bool,
        paint: impl FnOnce(&Backbuffer),
    ) {
        let next = BackdropKey {
            width: width.max(1),
            height: height.max(1),
            mode_idx,
            contrast,
        };
        if self.key == next
            && self.current.width() == next.width
            && self.current.height() == next.height
        {
            return;
        }
        if self.key.width == next.width
            && self.key.height == next.height
            && self.key.contrast == next.contrast
            && self.current.width() == next.width
            && self.current.height() == next.height
        {
            std::mem::swap(&mut self.current, &mut self.previous);
            self.has_previous = true;
        } else {
            self.has_previous = false;
        }
        if self.current.ensure(target_dc, next.width, next.height) {
            paint(&self.current);
            self.key = next;
        }
    }

    pub fn blit(&self, target_dc: Handle, crossfade: f32) {
        let t = crossfade.clamp(0.0, 1.0);
        if self.has_previous
            && t < 0.995
            && self.previous.width() == self.current.width()
            && self.previous.height() == self.current.height()
        {
            self.previous.blit_opaque(target_dc, 255);
            let alpha = (t * 255.0).round() as u8;
            self.current.blit_opaque(target_dc, alpha);
        } else {
            self.current.blit_opaque(target_dc, 255);
        }
    }
}

/// Placement and opacity parameters for cached radial glow sprite blits.
#[derive(Clone, Copy)]
pub struct GlowBlit {
    pub cx: i32,
    pub cy: i32,
    pub rx: i32,
    pub ry: i32,
    pub alpha: u8,
}

/// Pre-rendered high-DPI glass orb sprites and smooth radial glow sprites for all four modes.
#[derive(Default)]
pub struct OrbCache {
    dpi: i32,
    contrast: bool,
    hero_px: i32,
    hero: [Option<Sprite>; 4],
    header: [Option<Sprite>; 4],
    nav: [Option<Sprite>; 4],
    glow_primary: [Option<Sprite>; 4],
    glow_secondary: [Option<Sprite>; 4],
    glow_white: Option<Sprite>,
    glow_danger: Option<Sprite>,
}

impl OrbCache {
    pub fn ensure(&mut self, dpi: i32, theme: &Theme) {
        if self.dpi == dpi && self.contrast == theme.contrast && self.nav[0].is_some() {
            return;
        }
        self.dpi = dpi;
        self.contrast = theme.contrast;
        self.hero_px = 0;
        let s = |v: i32| (v * dpi / 96).max(8);
        let kinds = [
            OrbKind::SmartClean,
            OrbKind::Apps,
            OrbKind::DiskAnalyzer,
            OrbKind::SystemRepair,
        ];
        let header_size = s(84);
        let nav_size = s(38);
        for (idx, kind) in kinds.into_iter().enumerate() {
            let (primary, secondary) = theme.mode_accents(idx);
            let style = OrbStyle {
                kind,
                primary,
                secondary,
            };
            self.header[idx] = Sprite::new_pargb(header_size, header_size, |g| {
                let c = header_size as f32 * 0.5;
                g.draw_orb_sprite_content(c, c, s(23) as f32, style);
            });
            self.nav[idx] = Sprite::new_pargb(nav_size, nav_size, |g| {
                let c = nav_size as f32 * 0.5;
                g.draw_orb_sprite_content(c, c, s(11) as f32, style);
            });
            self.glow_primary[idx] = Sprite::new_radial_glow(GLOW_SPRITE_SIZE, primary);
            self.glow_secondary[idx] = Sprite::new_radial_glow(GLOW_SPRITE_SIZE, secondary);
        }
        self.glow_white =
            Sprite::new_radial_glow(GLOW_SPRITE_SIZE, super::glass::rgb(255, 255, 255));
        self.glow_danger = Sprite::new_radial_glow(GLOW_SPRITE_SIZE, theme.danger);
        self.ensure_hero_size(dpi, theme, s(232));
    }

    /// Re-rasterizes the hero orb sprite only when its quantized 8px size changes (always crisp 1:1).
    pub fn ensure_hero_size(&mut self, dpi: i32, theme: &Theme, target_px: i32) {
        let s = |v: i32| (v * dpi / 96).max(8);
        let quantized = ((target_px + 4) / 8 * 8).clamp(s(144), s(320));
        if self.hero_px == quantized && self.hero[0].is_some() {
            return;
        }
        self.hero_px = quantized;
        let radius = (quantized as f32 * 66.0 / 232.0).max(16.0);
        let kinds = [
            OrbKind::SmartClean,
            OrbKind::Apps,
            OrbKind::DiskAnalyzer,
            OrbKind::SystemRepair,
        ];
        for (idx, kind) in kinds.into_iter().enumerate() {
            let (primary, secondary) = theme.mode_accents(idx);
            let style = OrbStyle {
                kind,
                primary,
                secondary,
            };
            self.hero[idx] = Sprite::new_pargb(quantized, quantized, |g| {
                let c = quantized as f32 * 0.5;
                g.draw_orb_sprite_content(c, c, radius, style);
            });
        }
    }

    pub fn draw_hero_scaled(
        &self,
        dc: Handle,
        mode_idx: usize,
        cx: i32,
        cy: i32,
        size: i32,
        alpha: u8,
    ) {
        if let Some(sprite) = self.hero.get(mode_idx).and_then(Option::as_ref) {
            if (size - sprite.width).abs() <= 4 {
                sprite.blit_centered(dc, cx, cy, alpha);
            } else {
                sprite.blit_scaled_centered(dc, cx, cy, size, alpha);
            }
        }
    }

    pub fn draw_header(&self, dc: Handle, mode_idx: usize, cx: i32, cy: i32) {
        if let Some(sprite) = self.header.get(mode_idx).and_then(Option::as_ref) {
            sprite.blit_centered(dc, cx, cy, 255);
        }
    }

    pub fn draw_nav(&self, dc: Handle, mode_idx: usize, cx: i32, cy: i32) {
        if let Some(sprite) = self.nav.get(mode_idx).and_then(Option::as_ref) {
            sprite.blit_centered(dc, cx, cy, 255);
        }
    }

    pub fn draw_glow_primary(&self, dc: Handle, mode_idx: usize, blit: GlowBlit) {
        if let Some(sprite) = self.glow_primary.get(mode_idx).and_then(Option::as_ref) {
            sprite.blit_glow(dc, blit.cx, blit.cy, blit.rx, blit.ry, blit.alpha);
        }
    }

    pub fn draw_glow_secondary(&self, dc: Handle, mode_idx: usize, blit: GlowBlit) {
        if let Some(sprite) = self.glow_secondary.get(mode_idx).and_then(Option::as_ref) {
            sprite.blit_glow(dc, blit.cx, blit.cy, blit.rx, blit.ry, blit.alpha);
        }
    }

    pub fn draw_glow_white(&self, dc: Handle, blit: GlowBlit) {
        if let Some(sprite) = self.glow_white.as_ref() {
            sprite.blit_glow(dc, blit.cx, blit.cy, blit.rx, blit.ry, blit.alpha);
        }
    }

    pub fn draw_glow_danger(&self, dc: Handle, blit: GlowBlit) {
        if let Some(sprite) = self.glow_danger.as_ref() {
            sprite.blit_glow(dc, blit.cx, blit.cy, blit.rx, blit.ry, blit.alpha);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct TelemetryRingKey {
    dpi: i32,
    contrast: bool,
    radius: i32,
    stroke_w: i32,
    pcts: [u8; 3],
}

/// Caches the 3 hero telemetry donut gauges so idle hero frames skip 60 per-frame arc draws.
#[derive(Default)]
pub struct TelemetryRingCache {
    key: TelemetryRingKey,
    rings: [Option<Sprite>; 3],
}

impl TelemetryRingCache {
    pub fn ensure(&mut self, dpi: i32, theme: &Theme, radius: i32, stroke_w: i32, pcts: [u8; 3]) {
        let next = TelemetryRingKey {
            dpi,
            contrast: theme.contrast,
            radius: radius.max(8),
            stroke_w: stroke_w.max(2),
            pcts,
        };
        if self.key == next && self.rings[0].is_some() {
            return;
        }
        self.key = next;
        if theme.contrast {
            self.rings = [None, None, None];
            return;
        }
        let size = next.radius * 2 + next.stroke_w * 2 + 8;
        let colors = [
            (theme.info, mix(theme.info, theme.success, 0.4)),
            (theme.accent, mix(theme.accent, theme.danger, 0.45)),
            (theme.warning, mix(theme.warning, theme.danger, 0.55)),
        ];
        for (idx, (c1, c2)) in colors.into_iter().enumerate() {
            let ratio = pcts[idx] as f32 / 100.0;
            self.rings[idx] = Sprite::new_pargb(size, size, |g| {
                let c = size as f32 * 0.5;
                g.draw_ring_gauge(
                    c,
                    c,
                    next.radius as f32,
                    RingStyle {
                        ratio,
                        primary: c1,
                        secondary: c2,
                        track: gdiplus::white_argb(30),
                        stroke_width: next.stroke_w as f32,
                    },
                );
            });
        }
    }

    pub fn draw(&self, dc: Handle, idx: usize, cx: i32, cy: i32) {
        if let Some(sprite) = self.rings.get(idx).and_then(Option::as_ref) {
            sprite.blit_centered(dc, cx, cy, 255);
        }
    }
}

/// Blits the fast procedural nebula backdrop onto the given `Backbuffer`.
pub fn paint_nebula_backdrop(buf: &Backbuffer, bg: Color, accent_a: Color, accent_b: Color) {
    if let Some(nebula) = Sprite::new_nebula(NEBULA_W, NEBULA_H, bg, accent_a, accent_b) {
        nebula.blit_stretch_opaque(buf.dc(), buf.width(), buf.height());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::glass::rgb;

    #[test]
    fn creates_procedural_glow_and_nebula_sprites() {
        let glow = Sprite::new_radial_glow(32, rgb(176, 88, 252));
        assert!(glow.is_some());
        let nebula = Sprite::new_nebula(
            64,
            40,
            rgb(11, 10, 20),
            rgb(176, 88, 252),
            rgb(236, 78, 174),
        );
        assert!(nebula.is_some());
        assert_eq!(unpack_rgb(rgb(10, 20, 30)), (10.0, 20.0, 30.0));
    }
}
