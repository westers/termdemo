use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

pub struct PixelFramebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<(u8, u8, u8)>,
}

impl PixelFramebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![(0, 0, 0); (width * height) as usize],
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.pixels
            .resize((width * height) as usize, (0, 0, 0));
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.pixels.fill((0, 0, 0));
    }
}

/// How pixel colours are sent to the terminal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorMode {
    /// 24-bit colour escape sequences.
    TrueColor,
    /// The 256-colour palette, for terminals without 24-bit support.
    Indexed256,
}

impl ColorMode {
    /// Guess from the environment. Truecolor is assumed unless the terminal
    /// is one known to lack it: plenty of capable terminals do not set
    /// `COLORTERM` (over ssh, for instance), so its absence proves nothing.
    pub fn detect() -> Self {
        Self::from_env(
            std::env::var("COLORTERM").ok().as_deref(),
            std::env::var("TERM_PROGRAM").ok().as_deref(),
        )
    }

    fn from_env(colorterm: Option<&str>, term_program: Option<&str>) -> Self {
        let advertised = colorterm
            .map(|v| v.contains("truecolor") || v.contains("24bit"))
            .unwrap_or(false);
        if advertised {
            ColorMode::TrueColor
        } else if term_program == Some("Apple_Terminal") {
            // Terminal.app gained 24-bit colour only recently, and sets
            // COLORTERM where it has it.
            ColorMode::Indexed256
        } else {
            ColorMode::TrueColor
        }
    }

    fn color(self, (r, g, b): (u8, u8, u8)) -> Color {
        match self {
            ColorMode::TrueColor => Color::Rgb(r, g, b),
            ColorMode::Indexed256 => Color::Indexed(nearest_indexed(r, g, b)),
        }
    }
}

/// Channel values of the 6x6x6 colour cube in the 256-colour palette.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// Closest entry in the 256-colour palette: either a colour-cube entry
/// (16..=231) or a step of the grey ramp (232..=255), whichever is nearer.
fn nearest_indexed(r: u8, g: u8, b: u8) -> u8 {
    let level = |v: u8| -> usize {
        (0..6)
            .min_by_key(|&i| (CUBE_LEVELS[i] as i32 - v as i32).abs())
            .unwrap()
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (CUBE_LEVELS[ri], CUBE_LEVELS[gi], CUBE_LEVELS[bi]);
    let cube_index = 16 + 36 * ri + 6 * gi + bi;

    let average = (r as i32 + g as i32 + b as i32) / 3;
    let grey_step = ((average - 8 + 5) / 10).clamp(0, 23);
    let grey = (8 + 10 * grey_step) as u8;

    let distance = |c: (u8, u8, u8)| {
        let (dr, dg, db) = (c.0 as i32 - r as i32, c.1 as i32 - g as i32, c.2 as i32 - b as i32);
        dr * dr + dg * dg + db * db
    };
    if distance((grey, grey, grey)) < distance(cube) {
        (232 + grey_step) as u8
    } else {
        cube_index as u8
    }
}

pub struct HalfBlockWidget<'a> {
    pub framebuffer: &'a PixelFramebuffer,
    pub color_mode: ColorMode,
}

impl<'a> Widget for HalfBlockWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let fb = self.framebuffer;
        if fb.width == 0 || fb.height == 0 {
            return;
        }

        for row in 0..area.height {
            let top_y = (row as u32) * 2;
            let bot_y = top_y + 1;

            for col in 0..area.width.min(fb.width as u16) {
                let top_pixel = if top_y < fb.height {
                    let idx = (top_y * fb.width + col as u32) as usize;
                    fb.pixels.get(idx).copied().unwrap_or((0, 0, 0))
                } else {
                    (0, 0, 0)
                };

                let bot_pixel = if bot_y < fb.height {
                    let idx = (bot_y * fb.width + col as u32) as usize;
                    fb.pixels.get(idx).copied().unwrap_or((0, 0, 0))
                } else {
                    (0, 0, 0)
                };

                let cell = buf.get_mut(area.x + col, area.y + row);
                cell.set_symbol("\u{2580}"); // ▀
                cell.set_style(
                    Style::default()
                        .fg(self.color_mode.color(top_pixel))
                        .bg(self.color_mode.color(bot_pixel)),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_mapping_hits_exact_entries() {
        assert_eq!(nearest_indexed(0, 0, 0), 16);
        assert_eq!(nearest_indexed(255, 255, 255), 231);
        assert_eq!(nearest_indexed(255, 0, 0), 196);
        assert_eq!(nearest_indexed(0, 255, 0), 46);
        assert_eq!(nearest_indexed(0, 0, 255), 21);
        // Mid grey is in the grey ramp, not the coarser cube
        assert_eq!(nearest_indexed(128, 128, 128), 244);
        assert_eq!(nearest_indexed(8, 8, 8), 232);
    }

    #[test]
    fn palette_mapping_stays_in_range_for_all_inputs() {
        for r in (0..=255).step_by(5) {
            for g in (0..=255).step_by(5) {
                for b in (0..=255).step_by(5) {
                    assert!(nearest_indexed(r as u8, g as u8, b as u8) >= 16);
                }
            }
        }
    }

    #[test]
    fn detection_prefers_truecolor_unless_known_otherwise() {
        use ColorMode::*;
        assert_eq!(ColorMode::from_env(Some("truecolor"), None), TrueColor);
        assert_eq!(ColorMode::from_env(Some("24bit"), Some("Apple_Terminal")), TrueColor);
        assert_eq!(ColorMode::from_env(None, Some("Apple_Terminal")), Indexed256);
        assert_eq!(ColorMode::from_env(None, None), TrueColor);
        assert_eq!(ColorMode::from_env(Some(""), Some("iTerm.app")), TrueColor);
    }
}
