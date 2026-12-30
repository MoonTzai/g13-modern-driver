//! Crisp 1-bit CJK + Unicode pixel font renderer for the 160x43 Logitech G13 LCD.
//! Uses Windows GDI `SimSun` at 12px with `NONANTIALIASED_QUALITY` (which taps into
//! Windows' built-in hand-tuned 12x12 bitmap glyphs in SimSun's EBDT table!) and caches
//! every rendered glyph in RAM so rendering costs ~microseconds with zero external font files.

use std::collections::HashMap;
use std::ptr;

use g13_core::LcdBuffer;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GetTextExtentPoint32W,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TextOutW, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DEFAULT_CHARSET, DIB_RGB_COLORS, FF_DONTCARE, FW_NORMAL, HBITMAP, HDC, HFONT,
    NONANTIALIASED_QUALITY, OPAQUE, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_PITCH,
};
use windows_sys::Win32::Foundation::SIZE;

const CANVAS_W: usize = 24;
const CANVAS_H: usize = 16;

#[derive(Clone)]
pub struct CachedGlyph {
    pub width: usize,
    pub height: usize,
    /// Row-major bit rows (`row[y]` bit `x` = pixel on)
    pub rows: [u32; CANVAS_H],
}

pub struct CjkFontRenderer {
    hdc: HDC,
    hbmp: HBITMAP,
    hfont: HFONT,
    bits_ptr: *mut u8,
    cache: HashMap<char, CachedGlyph>,
    pixel_height: i32,
}

// SAFETY: Only owned and accessed on the render thread.
unsafe impl Send for CjkFontRenderer {}

impl CjkFontRenderer {
    pub fn new(pixel_height: i32) -> Option<Self> {
        unsafe {
            let hdc = CreateCompatibleDC(ptr::null_mut());
            if hdc.is_null() {
                return None;
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: CANVAS_W as i32,
                    biHeight: -(CANVAS_H as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };

            let mut bits: *mut core::ffi::c_void = ptr::null_mut();
            let hbmp = CreateDIBSection(
                hdc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if hbmp.is_null() || bits.is_null() {
                DeleteDC(hdc);
                return None;
            }
            SelectObject(hdc, hbmp);

            // "SimSun" (宋体) has built-in crisp 12px bitmap glyphs on every Windows 10/11 install
            let face: Vec<u16> = "SimSun\0".encode_utf16().collect();
            let hfont = CreateFontW(
                -pixel_height,
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                NONANTIALIASED_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                face.as_ptr(),
            );
            if hfont.is_null() {
                DeleteObject(hbmp);
                DeleteDC(hdc);
                return None;
            }
            SelectObject(hdc, hfont);
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, 0x00000000);
            SetTextColor(hdc, 0x00FFFFFF);

            Some(Self {
                hdc,
                hbmp,
                hfont,
                bits_ptr: bits as *mut u8,
                cache: HashMap::with_capacity(256),
                pixel_height,
            })
        }
    }

    pub fn glyph(&mut self, ch: char) -> CachedGlyph {
        if let Some(g) = self.cache.get(&ch) {
            return g.clone();
        }
        let g = self.rasterize(ch);
        if self.cache.len() > 2048 {
            self.cache.clear();
        }
        self.cache.insert(ch, g.clone());
        g
    }

    fn rasterize(&self, ch: char) -> CachedGlyph {
        let mut utf16 = [0u16; 2];
        let slice = ch.encode_utf16(&mut utf16);

        unsafe {
            // Clear DIB buffer to black
            ptr::write_bytes(self.bits_ptr, 0, CANVAS_W * CANVAS_H * 4);

            let mut sz = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(self.hdc, slice.as_ptr(), slice.len() as i32, &mut sz);
            TextOutW(self.hdc, 0, 0, slice.as_ptr(), slice.len() as i32);

            let w = (sz.cx.max(3) as usize).min(CANVAS_W);
            let h = (sz.cy.max(self.pixel_height) as usize).min(CANVAS_H);
            let mut rows = [0u32; CANVAS_H];

            for y in 0..h {
                let mut bits = 0u32;
                for x in 0..w {
                    let off = (y * CANVAS_W + x) * 4;
                    let b = *self.bits_ptr.add(off);
                    let g = *self.bits_ptr.add(off + 1);
                    let r = *self.bits_ptr.add(off + 2);
                    if (r as u16 + g as u16 + b as u16) > 128 {
                        bits |= 1u32 << x;
                    }
                }
                rows[y] = bits;
            }

            CachedGlyph {
                width: w,
                height: h,
                rows,
            }
        }
    }

    /// Measure total pixel width of a UTF-8 string (supporting CJK + ASCII).
    pub fn measure_width(&mut self, text: &str) -> i32 {
        let mut w = 0i32;
        for ch in text.chars() {
            w += self.glyph(ch).width as i32;
        }
        w
    }

    /// Draw UTF-8 text (Chinese / Japanese / English / symbols) clipped to `[clip_x..clip_x+clip_w]`.
    pub fn draw_text_clipped(
        &mut self,
        lcd: &mut LcdBuffer,
        text: &str,
        start_x: i32,
        start_y: i32,
        clip_x: i32,
        clip_w: i32,
        on: bool,
    ) {
        let mut cursor_x = start_x;
        let clip_right = clip_x + clip_w;

        for ch in text.chars() {
            let g = self.glyph(ch);
            if cursor_x + (g.width as i32) >= clip_x && cursor_x < clip_right {
                for y in 0..g.height {
                    let row = g.rows[y];
                    if row == 0 {
                        continue;
                    }
                    let py = start_y + y as i32;
                    if py < 0 || py >= g13_core::LCD_HEIGHT as i32 {
                        continue;
                    }
                    for x in 0..g.width {
                        if (row & (1u32 << x)) != 0 {
                            let px = cursor_x + x as i32;
                            if px >= clip_x && px < clip_right {
                                lcd.set_pixel(px as usize, py as usize, on);
                            }
                        }
                    }
                }
            }
            cursor_x += g.width as i32;
            if cursor_x >= clip_right {
                break;
            }
        }
    }

    /// Draw scrolling marquee text when `text` is wider than `clip_w`.
    pub fn draw_marquee(
        &mut self,
        lcd: &mut LcdBuffer,
        text: &str,
        clip_x: i32,
        start_y: i32,
        clip_w: i32,
        tick: u64,
        on: bool,
    ) {
        let total_w = self.measure_width(text);
        if total_w <= clip_w {
            self.draw_text_clipped(lcd, text, clip_x, start_y, clip_x, clip_w, on);
            return;
        }
        let gap = 28i32;
        let cycle = (total_w + gap) as u64;
        // Pause ~1s at start, then scroll smoothly (~1px per 2 ticks @ 30fps = 15px/s)
        let scroll_px = ((tick / 2) % cycle) as i32;
        let x1 = clip_x - scroll_px;
        self.draw_text_clipped(lcd, text, x1, start_y, clip_x, clip_w, on);
        self.draw_text_clipped(lcd, text, x1 + total_w + gap, start_y, clip_x, clip_w, on);
    }

    /// Draw short text (e.g. 1-2 CJK characters) tightly & centered inside a narrow HUD cell (`cell_w` px).
    /// Trims blank left/right glyph bearings so two 12px Chinese characters fit completely inside a 22px cell!
    pub fn draw_compact_in_cell(
        &mut self,
        lcd: &mut LcdBuffer,
        text: &str,
        cell_x: i32,
        start_y: i32,
        cell_w: i32,
        on: bool,
    ) {
        let mut items: Vec<(CachedGlyph, usize, usize)> = Vec::new();
        for ch in text.chars().take(2) {
            let g = self.glyph(ch);
            let mut min_x = g.width;
            let mut max_x = 0usize;
            for y in 0..g.height {
                let row = g.rows[y];
                if row == 0 {
                    continue;
                }
                for x in 0..g.width {
                    if (row & (1u32 << x)) != 0 {
                        if x < min_x {
                            min_x = x;
                        }
                        if x > max_x {
                            max_x = x;
                        }
                    }
                }
            }
            if min_x <= max_x {
                items.push((g, min_x, max_x - min_x + 1));
            }
        }
        if items.is_empty() {
            return;
        }

        let ink_sum: i32 = items.iter().map(|(_, _, w)| *w as i32).sum();
        let gap: i32 = if items.len() <= 1 {
            0
        } else if ink_sum + 1 <= cell_w {
            1
        } else {
            0
        };
        let total_w = ink_sum + gap * ((items.len() as i32) - 1);
        let mut cursor_x = cell_x + ((cell_w - total_w) / 2).max(0);
        let clip_right = cell_x + cell_w;

        for (i, (g, min_x, ink_w)) in items.into_iter().enumerate() {
            for y in 0..g.height {
                let row = g.rows[y];
                if row == 0 {
                    continue;
                }
                let py = start_y + y as i32;
                if py < 0 || py >= g13_core::LCD_HEIGHT as i32 {
                    continue;
                }
                for dx in 0..ink_w {
                    let sx = min_x + dx;
                    if (row & (1u32 << sx)) != 0 {
                        let px = cursor_x + dx as i32;
                        if px >= cell_x && px < clip_right {
                            lcd.set_pixel(px as usize, py as usize, on);
                        }
                    }
                }
            }
            cursor_x += ink_w as i32;
            if i == 0 {
                cursor_x += gap;
            }
        }
    }
}

impl Drop for CjkFontRenderer {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.hfont);
            DeleteObject(self.hbmp);
            DeleteDC(self.hdc);
        }
    }
}
