use std::ptr::null_mut;

use super::gdiplus::{self, OrbKind, OrbStyle};
use super::glass::{Rect, Theme};
use crate::win::Handle;

const SRCCOPY: u32 = 0x00cc_0020;
const DIB_RGB_COLORS: u32 = 0;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;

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
    fn CreateCompatibleBitmap(dc: Handle, width: i32, height: i32) -> Handle;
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

/// Persistent window-sized memory DC reused across frames to eliminate allocation jitter.
pub struct Backbuffer {
    dc: Handle,
    bitmap: Handle,
    old: Handle,
    width: i32,
    height: i32,
}

impl Default for Backbuffer {
    fn default() -> Self {
        Self {
            dc: null_mut(),
            bitmap: null_mut(),
            old: null_mut(),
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
        // Create a compatible DC and bitmap owned solely by this Backbuffer.
        unsafe {
            let dc = CreateCompatibleDC(target_dc);
            if dc.is_null() {
                return false;
            }
            let bitmap = CreateCompatibleBitmap(target_dc, w, h);
            if bitmap.is_null() {
                DeleteDC(dc);
                return false;
            }
            let old = SelectObject(dc, bitmap);
            self.dc = dc;
            self.bitmap = bitmap;
            self.old = old;
            self.width = w;
            self.height = h;
        }
        true
    }

    pub fn dc(&self) -> Handle {
        self.dc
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
        // Restore the original bitmap before deleting the bitmap and DC.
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
        self.width = 0;
        self.height = 0;
    }
}

impl Drop for Backbuffer {
    fn drop(&mut self) {
        self.release();
    }
}

/// Cached 32-bit top-down premultiplied ARGB sprite blitted via hardware-accelerated AlphaBlend.
pub struct Sprite {
    dc: Handle,
    bitmap: Handle,
    old: Handle,
    width: i32,
    height: i32,
}

impl Sprite {
    fn new_pargb(
        width: i32,
        height: i32,
        draw: impl FnOnce(&gdiplus::Graphics),
    ) -> Option<Self> {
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
        // Passing null HWND to GetDC acquires the desktop reference DC for CreateDIBSection.
        let (dc, bitmap, old) = unsafe {
            let screen = GetDC(null_mut());
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let dc = if !bitmap.is_null() {
                CreateCompatibleDC(screen)
            } else {
                null_mut()
            };
            ReleaseDC(null_mut(), screen);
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
            (dc, bitmap, old)
        };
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

    fn blit_scaled_centered(
        &self,
        target_dc: Handle,
        cx: i32,
        cy: i32,
        size: i32,
        alpha: u8,
    ) {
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct BackdropKey {
    width: i32,
    height: i32,
    mode_idx: usize,
    contrast: bool,
}

/// Caches the heavy obsidian nebula glow and floating sidebar glass once per resize/mode switch.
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
        paint: impl FnOnce(Handle),
    ) {
        let next = BackdropKey {
            width: width.max(1),
            height: height.max(1),
            mode_idx,
            contrast,
        };
        if self.key == next && self.current.width() == next.width {
            return;
        }
        if self.key.width == next.width
            && self.key.height == next.height
            && self.key.contrast == next.contrast
            && self.current.width() == next.width
        {
            std::mem::swap(&mut self.current, &mut self.previous);
            self.has_previous = true;
        } else {
            self.has_previous = false;
        }
        if self.current.ensure(target_dc, next.width, next.height) {
            paint(self.current.dc());
            self.key = next;
        }
    }

    pub fn blit(&self, target_dc: Handle, crossfade: f32) {
        let t = crossfade.clamp(0.0, 1.0);
        if self.has_previous && t < 0.995 && self.previous.width() == self.current.width() {
            self.previous.blit_opaque(target_dc, 255);
            let alpha = (t * 255.0).round() as u8;
            self.current.blit_opaque(target_dc, alpha);
        } else {
            self.current.blit_opaque(target_dc, 255);
        }
    }
}

/// Pre-rendered high-DPI glass orb sprites for all four modes (zero per-frame orb rasterization).
#[derive(Default)]
pub struct OrbCache {
    dpi: i32,
    contrast: bool,
    hero: [Option<Sprite>; 4],
    header: [Option<Sprite>; 4],
    nav: [Option<Sprite>; 4],
    brand: Option<Sprite>,
}

impl OrbCache {
    pub fn ensure(&mut self, dpi: i32, theme: &Theme) {
        if self.dpi == dpi && self.contrast == theme.contrast && self.brand.is_some() {
            return;
        }
        self.dpi = dpi;
        self.contrast = theme.contrast;
        let s = |v: i32| (v * dpi / 96).max(8);
        let kinds = [
            OrbKind::SmartClean,
            OrbKind::Apps,
            OrbKind::DiskAnalyzer,
            OrbKind::SystemRepair,
        ];
        let hero_size = s(176);
        let header_size = s(76);
        let nav_size = s(36);
        for (idx, kind) in kinds.into_iter().enumerate() {
            let (primary, secondary) = theme.mode_accents(idx);
            let style = OrbStyle {
                kind,
                primary,
                secondary,
            };
            self.hero[idx] = Sprite::new_pargb(hero_size, hero_size, |g| {
                let c = hero_size as f32 * 0.5;
                g.draw_orb_sprite_content(c, c, s(48) as f32, style);
            });
            self.header[idx] = Sprite::new_pargb(header_size, header_size, |g| {
                let c = header_size as f32 * 0.5;
                g.draw_orb_sprite_content(c, c, s(21) as f32, style);
            });
            self.nav[idx] = Sprite::new_pargb(nav_size, nav_size, |g| {
                let c = nav_size as f32 * 0.5;
                g.draw_orb_sprite_content(c, c, s(10) as f32, style);
            });
        }
        let brand_size = s(48);
        let (b1, b2) = theme.mode_accents(0);
        self.brand = Sprite::new_pargb(brand_size, brand_size, |g| {
            g.draw_brand_tile_content(brand_size as f32, b1, b2);
        });
    }

    pub fn draw_hero(&self, dc: Handle, mode_idx: usize, cx: i32, cy: i32, size: i32) {
        if let Some(sprite) = self.hero.get(mode_idx).and_then(Option::as_ref) {
            sprite.blit_scaled_centered(dc, cx, cy, size, 255);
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

    pub fn draw_brand(&self, dc: Handle, cx: i32, cy: i32) {
        if let Some(sprite) = self.brand.as_ref() {
            sprite.blit_centered(dc, cx, cy, 255);
        }
    }
}
