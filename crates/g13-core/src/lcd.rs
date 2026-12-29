//! 160x43 monochrome LCD framebuffer with embedded-graphics `DrawTarget` support.
//! Verified pixel layout on live Logitech G13:
//! - Width:  160 px
//! - Height: 43 px (packed into 6 horizontal bands of 8 vertical bits)
//! - Byte index = (y / 8) * 160 + x, bit = y % 8 (LSB = top pixel of band)
//! - HID Output Report = 992 bytes: [0x03, 0x00 x 31, 960B framebuffer]

use core::convert::Infallible;
use embedded_graphics_core::{
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    pixelcolor::BinaryColor,
    Pixel,
};

use crate::protocol::REPORT_ID_LCD;

pub const LCD_WIDTH: usize = 160;
pub const LCD_HEIGHT: usize = 43;
pub const LCD_BANDS: usize = 6; // ceil(43 / 8)
pub const LCD_BYTES: usize = LCD_WIDTH * LCD_BANDS; // 960
pub const LCD_HEADER_LEN: usize = 32;
pub const LCD_REPORT_LEN: usize = LCD_HEADER_LEN + LCD_BYTES; // 992

#[derive(Clone, PartialEq, Eq)]
pub struct LcdBuffer {
    pub pixels: [u8; LCD_BYTES],
}

impl Default for LcdBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl LcdBuffer {
    pub const fn new() -> Self {
        Self {
            pixels: [0u8; LCD_BYTES],
        }
    }

    #[inline]
    pub fn clear_all(&mut self, on: bool) {
        self.pixels.fill(if on { 0xFF } else { 0x00 });
    }

    #[inline]
    pub fn set_pixel(&mut self, x: usize, y: usize, on: bool) {
        if x >= LCD_WIDTH || y >= LCD_HEIGHT {
            return;
        }
        let idx = (y / 8) * LCD_WIDTH + x;
        let mask = 1u8 << (y % 8);
        if on {
            self.pixels[idx] |= mask;
        } else {
            self.pixels[idx] &= !mask;
        }
    }

    #[inline]
    pub fn get_pixel(&self, x: usize, y: usize) -> bool {
        if x >= LCD_WIDTH || y >= LCD_HEIGHT {
            return false;
        }
        let idx = (y / 8) * LCD_WIDTH + x;
        let mask = 1u8 << (y % 8);
        (self.pixels[idx] & mask) != 0
    }

    /// Invert every pixel in the framebuffer (useful for high-contrast alerts).
    pub fn invert(&mut self) {
        for b in &mut self.pixels {
            *b = !*b;
        }
    }

    /// Pack into the 992-byte HID output report ready for `WriteFile` or USB EP 0x02.
    pub fn to_hid_report(&self) -> [u8; LCD_REPORT_LEN] {
        let mut out = [0u8; LCD_REPORT_LEN];
        out[0] = REPORT_ID_LCD;
        out[LCD_HEADER_LEN..].copy_from_slice(&self.pixels);
        out
    }

    /// Pack directly into a caller-supplied 992-byte buffer (zero allocation for MCU/firmware).
    pub fn write_hid_report(&self, out: &mut [u8; LCD_REPORT_LEN]) {
        out[0] = REPORT_ID_LCD;
        out[1..LCD_HEADER_LEN].fill(0);
        out[LCD_HEADER_LEN..].copy_from_slice(&self.pixels);
    }
}

impl OriginDimensions for LcdBuffer {
    fn size(&self) -> Size {
        Size::new(LCD_WIDTH as u32, LCD_HEIGHT as u32)
    }
}

impl DrawTarget for LcdBuffer {
    type Color = BinaryColor;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if point.x >= 0 && point.y >= 0 {
                self.set_pixel(point.x as usize, point.y as usize, color.is_on());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_packing_matches_g13_layout() {
        let mut lcd = LcdBuffer::new();
        lcd.set_pixel(0, 0, true);
        lcd.set_pixel(159, 42, true);
        assert_eq!(lcd.pixels[0], 0x01);
        // y=42 -> band 5 (5*160 + 159 = 959), bit = 42 % 8 = 2 -> 0x04
        assert_eq!(lcd.pixels[959], 0x04);

        let report = lcd.to_hid_report();
        assert_eq!(report[0], 0x03);
        assert_eq!(report[32], 0x01);
        assert_eq!(report[991], 0x04);
    }
}
