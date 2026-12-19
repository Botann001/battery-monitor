use crate::model::{BatteryReading, ChargingState, DeviceStatus};
use crate::theme::{self, ACCENT_CYAN, ACCENT_VIOLET};
use tray_icon::Icon;

const SIZE: usize = 32;

/// Generates a high-contrast 32x32 RGBA tray icon designed to stay crisp and
/// legible even when Windows scales it down to 16x16 or 24x24 in the taskbar.
pub fn render_tray_icon(primary: Option<&DeviceStatus>, low_threshold: u8) -> Icon {
    let (text, fill_frac, bar_left, bar_right, is_charging, is_low) = match primary {
        Some(dev) => {
            let charging = dev.charging == ChargingState::ChargingOrWired;
            let low = dev.is_low(low_threshold);
            let frac = dev.bar_fraction().unwrap_or(0.0).clamp(0.0, 1.0);
            let (left, right) = if charging {
                (ACCENT_CYAN, ACCENT_VIOLET)
            } else if matches!(dev.battery, BatteryReading::Unknown { .. }) {
                (theme::BATT_UNKNOWN, theme::BATT_UNKNOWN)
            } else {
                (theme::health_color((frac + 0.16).min(1.0)), theme::health_color(frac))
            };
            (dev.tray_badge_text(), frac, left, right, charging, low)
        }
        None => (
            "--".to_string(),
            0.0,
            theme::BATT_UNKNOWN,
            theme::BATT_UNKNOWN,
            false,
            false,
        ),
    };

    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    // Deep opaque dark pill maximizes contrast against bright digits on any taskbar wallpaper.
    let bg = [9, 13, 22, 255];
    let track = [30, 41, 59, 255];
    let fg = [241, 245, 249, 255]; // crisp off-white (#F1F5F9)

    for y in 0..SIZE {
        for x in 0..SIZE {
            if in_rounded_rect(x, y, 0, 0, SIZE, SIZE, 6) {
                let is_border = !in_rounded_rect(x, y, 1, 1, SIZE - 2, SIZE - 2, 5);
                if is_border {
                    let color = if is_charging {
                        let t = x as f32 / (SIZE - 1) as f32;
                        lerp_rgba(ACCENT_CYAN, ACCENT_VIOLET, t)
                    } else if is_low {
                        [244, 63, 94, 255]
                    } else {
                        [100, 116, 139, 255]
                    };
                    set_px(&mut rgba, x, y, color);
                } else {
                    set_px(&mut rgba, x, y, bg);
                }
            }
        }
    }

    // Thick, vivid gradient battery bar (rows 23..30, cols 2..30 -> 28x7)
    let bar_x = 2usize;
    let bar_y = 23usize;
    let bar_w = 28usize;
    let bar_h = 7usize;
    let filled_w = ((bar_w as f32) * fill_frac).round() as usize;

    for y in bar_y..(bar_y + bar_h) {
        for x in bar_x..(bar_x + bar_w) {
            // Tiny rounding on outer bar corners
            if !in_rounded_rect(x, y, bar_x, bar_y, bar_w, bar_h, 2) {
                continue;
            }
            if x < bar_x + filled_w {
                let t = (x - bar_x) as f32 / (bar_w - 1).max(1) as f32;
                let denom = (filled_w.saturating_sub(1)).max(1) as f32;
                let local_t = ((x - bar_x) as f32 / denom).clamp(0.0, 1.0);
                let c = lerp_rgba(bar_left, bar_right, if is_charging { t } else { local_t });
                set_px(&mut rgba, x, y, c);
            } else {
                set_px(&mut rgba, x, y, track);
            }
        }
    }

    // High-contrast bold glyphs filling y=3..20 (17px tall!)
    if text.len() == 3 {
        // "100": 3x7 bold with scale_x=2, scale_y=2 -> 6px wide each, 2px gap -> 22px wide centered
        let char_w = 6;
        let gap = 2;
        let total_w = 3 * char_w + 2 * gap;
        let start_x = (SIZE - total_w) / 2;
        draw_text_3x7(&mut rgba, &text, start_x, 5, 2, 2, fg);
    } else if text.len() == 2 {
        // Two chars: scale_x=2, scale_y=2 on 6x8 thick bitmap -> 12px + 2px + 12px = 26px wide, 16px tall!
        let char_w = 12;
        let gap = 2;
        let total_w = 2 * char_w + gap;
        let start_x = (SIZE - total_w) / 2;
        draw_text_6x8(&mut rgba, &text, start_x, 4, 2, fg);
    } else {
        // Single char (e.g. "9", "F", "M", "L", "E"): scale=2 on 6x8 centered
        let start_x = (SIZE - 12) / 2;
        draw_text_6x8(&mut rgba, &text, start_x, 4, 2, fg);
    }

    // Bright cyan charging corner indicator (only when charging)
    if is_charging {
        for y in 2..6 {
            for x in 26..30 {
                if (x - 26) + (y - 2) <= 4 {
                    set_px(&mut rgba, x, y, [34, 211, 238, 255]);
                }
            }
        }
    }

    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).expect("valid 32x32 RGBA tray icon")
}

fn lerp_rgba(a: eframe::egui::Color32, b: eframe::egui::Color32, t: f32) -> [u8; 4] {
    let c = theme::lerp_color(a, b, t);
    [c.r(), c.g(), c.b(), 255]
}

fn set_px(buf: &mut [u8], x: usize, y: usize, color: [u8; 4]) {
    if x >= SIZE || y >= SIZE {
        return;
    }
    let idx = (y * SIZE + x) * 4;
    buf[idx..idx + 4].copy_from_slice(&color);
}

fn in_rounded_rect(x: usize, y: usize, rx: usize, ry: usize, rw: usize, rh: usize, r: usize) -> bool {
    if x < rx || y < ry || x >= rx + rw || y >= ry + rh {
        return false;
    }
    let lx = x - rx;
    let ly = y - ry;
    let dx = if lx < r {
        r - lx
    } else if lx >= rw - r {
        lx - (rw - r - 1)
    } else {
        0
    };
    let dy = if ly < r {
        r - ly
    } else if ly >= rh - r {
        ly - (rh - r - 1)
    } else {
        0
    };
    dx * dx + dy * dy <= r * r
}

fn draw_text_6x8(buf: &mut [u8], text: &str, x0: usize, y0: usize, scale: usize, color: [u8; 4]) {
    let mut cx = x0;
    for ch in text.chars() {
        let rows = glyph_6x8(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..6 {
                if (bits >> (5 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            set_px(buf, cx + rx * scale + sx, y0 + ry * scale + sy, color);
                        }
                    }
                }
            }
        }
        cx += 6 * scale + 2;
    }
}

fn draw_text_3x7(
    buf: &mut [u8],
    text: &str,
    x0: usize,
    y0: usize,
    scale_x: usize,
    scale_y: usize,
    color: [u8; 4],
) {
    let mut cx = x0;
    for ch in text.chars() {
        let rows = glyph_3x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..3 {
                if (bits >> (2 - rx)) & 1 == 1 {
                    for sy in 0..scale_y {
                        for sx in 0..scale_x {
                            set_px(buf, cx + rx * scale_x + sx, y0 + ry * scale_y + sy, color);
                        }
                    }
                }
            }
        }
        cx += 3 * scale_x + 2;
    }
}

// Heavy bold 6x8 glyphs (mostly 2px-equivalent strokes once scaled by 2!)
fn glyph_6x8(ch: char) -> [u8; 8] {
    match ch {
        '0' => [0b011110, 0b110011, 0b110011, 0b110011, 0b110011, 0b110011, 0b110011, 0b011110],
        '1' => [0b001100, 0b011100, 0b001100, 0b001100, 0b001100, 0b001100, 0b001100, 0b111111],
        '2' => [0b011110, 0b110011, 0b000011, 0b001110, 0b011000, 0b110000, 0b110000, 0b111111],
        '3' => [0b011110, 0b110011, 0b000011, 0b001110, 0b000011, 0b000011, 0b110011, 0b011110],
        '4' => [0b000110, 0b001110, 0b011110, 0b110110, 0b111111, 0b000110, 0b000110, 0b000110],
        '5' => [0b111111, 0b110000, 0b110000, 0b111110, 0b000011, 0b000011, 0b110011, 0b011110],
        '6' => [0b011110, 0b110000, 0b110000, 0b111110, 0b110011, 0b110011, 0b110011, 0b011110],
        '7' => [0b111111, 0b111111, 0b000011, 0b000110, 0b001100, 0b001100, 0b011000, 0b011000],
        '8' => [0b011110, 0b110011, 0b110011, 0b011110, 0b110011, 0b110011, 0b110011, 0b011110],
        '9' => [0b011110, 0b110011, 0b110011, 0b011111, 0b000011, 0b000011, 0b000110, 0b011100],
        'C' => [0b011110, 0b110011, 0b110000, 0b110000, 0b110000, 0b110000, 0b110011, 0b011110],
        'H' => [0b110011, 0b110011, 0b110011, 0b111111, 0b111111, 0b110011, 0b110011, 0b110011],
        'F' => [0b111111, 0b110000, 0b110000, 0b111110, 0b110000, 0b110000, 0b110000, 0b110000],
        'M' => [0b110011, 0b111111, 0b111111, 0b101101, 0b110011, 0b110011, 0b110011, 0b110011],
        'L' => [0b110000, 0b110000, 0b110000, 0b110000, 0b110000, 0b110000, 0b111111, 0b111111],
        'E' => [0b111111, 0b110000, 0b110000, 0b111110, 0b110000, 0b110000, 0b110000, 0b111111],
        '-' => [0b000000, 0b000000, 0b000000, 0b111111, 0b111111, 0b000000, 0b000000, 0b000000],
        _ => [0b011110, 0b110011, 0b000110, 0b001100, 0b001100, 0b000000, 0b001100, 0b001100],
    }
}

fn glyph_3x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b001, 0b111, 0b100, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b001, 0b111, 0b001, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b101, 0b111, 0b001, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b100, 0b111, 0b001, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b100, 0b111, 0b101, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b101, 0b111, 0b101, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b101, 0b111, 0b001, 0b001, 0b111],
        _ => [0b000, 0b000, 0b000, 0b111, 0b000, 0b000, 0b000],
    }
}
