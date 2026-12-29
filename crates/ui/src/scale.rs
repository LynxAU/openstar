//! The size the UI is laid out at, and the scale that brings it to the window (`FUN_1400e63a0`, run each UI frame).
//!
//! Windows, the mouse and what the addons are told are all in the UI's own units. Only what comes from the picture (the
//! mouse, a place of the world on the screen) and what goes to it (the draw list) is in pixels, `scale` to the unit.

/// The least and the most the UI is wide (`ui + 0x38` and `+ 0x3c`, set at `0x1400e2f9c`), and the least it is high
/// (`+ 0x40`).
const MIN_WIDTH: f32 = 1366.0;
const MAX_WIDTH: f32 = 8192.0;
const MIN_HEIGHT: f32 = 768.0;

/// What the client multiplies `ui.scale` by, from a table by the performance setting. **PROVISIONAL**: the table was not
/// read, so 1 for every setting.
const PERFORMANCE_SCALE: f32 = 1.0;

/// The UI's size, the picture's, and the scale between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplaySize {
    /// The UI's (`ui + 0x50`, `+ 0x54`).
    pub width: f32,
    pub height: f32,
    /// The picture's, in pixels.
    pub raw_width: f32,
    pub raw_height: f32,
    /// Pixels to a unit of the UI (`+ 0x58`).
    pub scale: f32,
}

impl DisplaySize {
    /// A UI laid out in the picture's own pixels.
    pub const fn unscaled(width: f32, height: f32) -> DisplaySize {
        DisplaySize { width, height, raw_width: width, raw_height: height, scale: 1.0 }
    }

    /// The UI's size on a picture of `raw` pixels with the console variable `ui.scale` at `ui_scale`.
    ///
    /// **PROVISIONAL**: [`PERFORMANCE_SCALE`]; the least `raw / s` can be, a global that was not read (1 here); that the
    /// side worked out from the other is cut to a whole number as `raw / s` is; and the branch with margins (`ui + 0xb09`,
    /// `+ 0xbe8` to `+ 0xbf4`), which is left out as what sets it was not read.
    pub fn of(raw: (f32, f32), ui_scale: f32) -> DisplaySize {
        let s = PERFORMANCE_SCALE * ui_scale;
        let w = (raw.0 / s).trunc().max(1.0);
        let h = (raw.1 / s).trunc().max(1.0);
        let mut width = w.clamp(MIN_WIDTH, MAX_WIDTH);
        let mut height = (h * width / w).trunc();
        if height < MIN_HEIGHT {
            height = MIN_HEIGHT;
            width = (w * height / h).trunc();
        }
        DisplaySize { width, height, raw_width: raw.0, raw_height: raw.1, scale: w * s / width }
    }

    /// A place of the picture in the UI's units.
    pub fn to_ui(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x / self.scale, y / self.scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(raw: (f32, f32), ui_scale: f32) -> (f32, f32, f32) {
        let d = DisplaySize::of(raw, ui_scale);
        assert_eq!((d.raw_width, d.raw_height), raw);
        // Whatever the scale, the UI covers the picture to within a unit or so.
        assert!((d.width * d.scale - raw.0).abs() < 2.0 && (d.height * d.scale - raw.1).abs() < 2.0, "{d:?}");
        (d.width, d.height, d.scale)
    }

    #[test]
    fn a_large_window_has_a_unit_to_the_pixel() {
        // Seen in the real client.
        assert_eq!(of((1920.0, 1057.0), 1.0), (1920.0, 1057.0, 1.0));
        assert_eq!(of((1920.0, 1080.0), 1.0), (1920.0, 1080.0, 1.0));
        assert_eq!(of((1366.0, 768.0), 1.0), (1366.0, 768.0, 1.0));
    }

    #[test]
    fn a_small_window_shrinks_the_ui() {
        // Too narrow: 1366 wide, and as high as the window's shape has it.
        assert_eq!(of((1024.0, 768.0), 1.0), (1366.0, 1024.0, 1024.0 / 1366.0));
        // Too low as well: 768 high, and the width to match.
        assert_eq!(of((1280.0, 600.0), 1.0), (1638.0, 768.0, 1280.0 / 1638.0));
        // Wide enough but too low.
        assert_eq!(of((1920.0, 600.0), 1.0), (2457.0, 768.0, 1920.0 / 2457.0));
    }

    #[test]
    fn ui_scale_at_both_ends() {
        assert_eq!(of((1920.0, 1080.0), 0.75), (2560.0, 1440.0, 0.75));
        assert_eq!(of((3840.0, 2160.0), 1.5), (2560.0, 1440.0, 1.5));
        // 1920 has no room for 1.5: 1280 would be less than the least width.
        assert_eq!(of((1920.0, 1080.0), 1.5), (1366.0, 768.0, 1920.0 / 1366.0));
    }

    #[test]
    fn a_huge_window_stops_at_the_most() {
        assert_eq!(of((16384.0, 4096.0), 1.0), (8192.0, 2048.0, 2.0));
    }

    #[test]
    fn a_pixel_of_the_picture_is_a_place_in_the_ui() {
        let d = DisplaySize::of((1920.0, 1080.0), 0.75);
        assert_eq!(d.to_ui((960.0, 540.0)), (1280.0, 720.0));
    }
}
