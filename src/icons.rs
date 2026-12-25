use crate::model::DeviceKind;
use crate::theme::{self, ACCENT_CYAN, ACCENT_VIOLET, BG_TRACK};
use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// Paints the subtle cyan-violet dark glass ambient background inside `rect`.
pub fn paint_glass_backdrop(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::ZERO, theme::BG_BASE);

    // Smooth radial triangle-fan glows (zero concentric banding rings!)
    let cyan_center = Pos2::new(rect.left() + rect.width() * 0.14, rect.top() + 14.0);
    paint_radial_glow(painter, cyan_center, 190.0, ACCENT_CYAN, 30);

    let violet_center = Pos2::new(rect.right() - rect.width() * 0.14, rect.bottom() - 18.0);
    paint_radial_glow(painter, violet_center, 210.0, ACCENT_VIOLET, 34);

    // Top 2px cyan -> violet gradient hairline
    let strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0));
    paint_horizontal_gradient(painter, strip, 0.0, ACCENT_CYAN, ACCENT_VIOLET);

    // Subtle glass inner border
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::ZERO,
        Stroke::new(1.0, theme::BORDER_GLASS),
        eframe::egui::StrokeKind::Inside,
    );
}

fn paint_radial_glow(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    color: Color32,
    center_alpha: u8,
) {
    let segments: u32 = 36;
    let mut mesh = eframe::egui::Mesh::default();
    let inner = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), center_alpha);
    let outer = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    mesh.colored_vertex(center, inner);
    for i in 0..=segments {
        let ang = (i as f32 / segments as f32) * std::f32::consts::TAU;
        mesh.colored_vertex(
            Pos2::new(center.x + radius * ang.cos(), center.y + radius * ang.sin()),
            outer,
        );
    }
    for i in 1..=segments {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints a smooth rounded horizontal gradient bar across `rect`.
pub fn paint_horizontal_gradient(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    left: Color32,
    right: Color32,
) {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let steps = (w.ceil() as usize).clamp(4, 36);
    let slice_w = w / steps as f32;
    let r = radius.min(h * 0.5).min(w * 0.5);

    for i in 0..steps {
        let t = if steps == 1 {
            0.0
        } else {
            i as f32 / (steps - 1) as f32
        };
        let x0 = rect.left() + i as f32 * slice_w;
        let x1 = if i + 1 == steps {
            rect.right()
        } else {
            x0 + slice_w + 0.6 // slight overlap prevents hairline seams at fractional DPI
        };
        let cx = (x0 + x1) * 0.5;
        let dx_left = cx - (rect.left() + r);
        let dx_right = cx - (rect.right() - r);
        let inset_y = if r > 0.0 && dx_left < 0.0 {
            let d = (-dx_left).min(r);
            r - (r * r - d * d).max(0.0).sqrt()
        } else if r > 0.0 && dx_right > 0.0 {
            let d = dx_right.min(r);
            r - (r * r - d * d).max(0.0).sqrt()
        } else {
            0.0
        };
        let slice = Rect::from_min_max(
            Pos2::new(x0, rect.top() + inset_y),
            Pos2::new(x1, rect.bottom() - inset_y),
        );
        if slice.height() > 0.2 {
            painter.rect_filled(slice, CornerRadius::ZERO, theme::lerp_color(left, right, t));
        }
    }
}

/// Renders the recessed battery track + green→yellow→red (or cyan→violet charging) fill.
pub fn paint_battery_bar(
    painter: &Painter,
    rect: Rect,
    frac: Option<f32>,
    is_charging: bool,
) {
    let radius = rect.height() * 0.5;
    painter.rect_filled(rect, CornerRadius::same(radius.round() as u8), BG_TRACK);
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius.round() as u8),
        Stroke::new(0.75, Color32::from_rgba_unmultiplied(148, 163, 184, 30)),
        eframe::egui::StrokeKind::Inside,
    );

    let Some(f) = frac else {
        return;
    };
    let clamped = f.clamp(0.0, 1.0);
    if clamped <= 0.0 {
        return;
    }

    let fill_w = (rect.width() * clamped).max(rect.height());
    let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w.min(rect.width()), rect.height()));

    let (left_c, right_c) = if is_charging {
        (ACCENT_CYAN, ACCENT_VIOLET)
    } else {
        // Health gradient reflects level smoothly: green (high) -> yellow (mid) -> red (low)
        let left = theme::health_color((clamped + 0.18).min(1.0));
        let right = theme::health_color(clamped);
        (left, right)
    };

    // Soft outer glow under filled bar
    let glow_rect = fill_rect.expand2(Vec2::new(0.0, 1.5));
    let glow_c = Color32::from_rgba_unmultiplied(right_c.r(), right_c.g(), right_c.b(), 36);
    painter.rect_filled(glow_rect, CornerRadius::same(radius.round() as u8 + 1), glow_c);

    paint_horizontal_gradient(painter, fill_rect, radius, left_c, right_c);

    // Subtle specular sheen along top edge of bar
    let sheen = Rect::from_min_max(
        Pos2::new(fill_rect.left() + radius, fill_rect.top() + 1.0),
        Pos2::new(
            (fill_rect.right() - radius).max(fill_rect.left() + radius),
            fill_rect.top() + 2.2,
        ),
    );
    if sheen.width() > 2.0 {
        painter.rect_filled(
            sheen,
            CornerRadius::same(1),
            Color32::from_rgba_unmultiplied(226, 232, 240, 52),
        );
    }
}

pub fn draw_device_icon(painter: &Painter, rect: Rect, kind: DeviceKind, color: Color32) {
    match kind {
        DeviceKind::Keyboard => draw_keyboard(painter, rect, color),
        DeviceKind::Gamepad => draw_gamepad(painter, rect, color),
        DeviceKind::Mouse => draw_mouse(painter, rect, color),
        DeviceKind::Audio => draw_audio(painter, rect, color),
        DeviceKind::BluetoothOther => draw_bluetooth(painter, rect, color),
    }
}

fn draw_keyboard(painter: &Painter, r: Rect, c: Color32) {
    let body = Rect::from_center_size(r.center(), Vec2::new(r.width() * 0.94, r.height() * 0.62));
    painter.rect_stroke(body, CornerRadius::same(2), Stroke::new(1.3, c), eframe::egui::StrokeKind::Inside);
    let cols = 4;
    let kw = (body.width() - 6.0) / (cols as f32 * 1.35);
    let gap_x = (body.width() - 5.0 - cols as f32 * kw) / (cols - 1) as f32;
    let stroke = Stroke::new(1.2, c);
    for row in 0..2 {
        let cy = body.top() + body.height() * (0.31 + row as f32 * 0.24);
        for col in 0..cols {
            let cx = body.left() + 2.5 + col as f32 * (kw + gap_x);
            painter.line_segment([Pos2::new(cx, cy), Pos2::new(cx + kw, cy)], stroke);
        }
    }
    // Spacebar line
    let sb_y = body.top() + body.height() * 0.78;
    painter.line_segment(
        [Pos2::new(body.left() + body.width() * 0.24, sb_y), Pos2::new(body.right() - body.width() * 0.24, sb_y)],
        Stroke::new(1.3, c),
    );
}

fn draw_gamepad(painter: &Painter, r: Rect, c: Color32) {
    let body = Rect::from_center_size(r.center(), Vec2::new(r.width() * 0.94, r.height() * 0.60));
    painter.rect_stroke(
        body,
        CornerRadius::same((body.height() * 0.45).round() as u8),
        Stroke::new(1.3, c),
        eframe::egui::StrokeKind::Inside,
    );
    // Crisp D-pad cross on left
    let dpad = Pos2::new(body.left() + body.width() * 0.30, body.center().y);
    let arm = (body.height() * 0.22).max(1.8);
    let s = Stroke::new(1.3, c);
    painter.line_segment([Pos2::new(dpad.x - arm, dpad.y), Pos2::new(dpad.x + arm, dpad.y)], s);
    painter.line_segment([Pos2::new(dpad.x, dpad.y - arm), Pos2::new(dpad.x, dpad.y + arm)], s);
    // Two hollow action button rings on right (pure line art)
    let ab = Pos2::new(body.right() - body.width() * 0.28, body.center().y);
    let dot_r = (body.height() * 0.11).max(1.0);
    painter.circle_stroke(Pos2::new(ab.x - arm * 0.65, ab.y + arm * 0.45), dot_r, Stroke::new(1.1, c));
    painter.circle_stroke(Pos2::new(ab.x + arm * 0.65, ab.y - arm * 0.45), dot_r, Stroke::new(1.1, c));
}

fn draw_mouse(painter: &Painter, r: Rect, c: Color32) {
    let body = Rect::from_center_size(r.center(), Vec2::new(r.width() * 0.56, r.height() * 0.84));
    painter.rect_stroke(
        body,
        CornerRadius::same((body.width() * 0.48).round() as u8),
        Stroke::new(1.5, c),
        eframe::egui::StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(body.center().x, body.top() + 3.2),
            Pos2::new(body.center().x, body.top() + 6.8),
        ],
        Stroke::new(1.5, c),
    );
}

fn draw_audio(painter: &Painter, r: Rect, c: Color32) {
    let center = Pos2::new(r.center().x, r.center().y + 1.0);
    let rad = r.width() * 0.35;
    let pts: Vec<Pos2> = (0..=12)
        .map(|i| {
            let ang = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
            Pos2::new(center.x + rad * ang.cos(), center.y + rad * ang.sin())
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(1.3, c)));
    let cup_l = Rect::from_min_size(Pos2::new(center.x - rad - 1.5, center.y - 0.5), Vec2::new(3.6, 5.8));
    let cup_r = Rect::from_min_size(Pos2::new(center.x + rad - 2.1, center.y - 0.5), Vec2::new(3.6, 5.8));
    painter.rect_stroke(cup_l, CornerRadius::same(1), Stroke::new(1.2, c), eframe::egui::StrokeKind::Inside);
    painter.rect_stroke(cup_r, CornerRadius::same(1), Stroke::new(1.2, c), eframe::egui::StrokeKind::Inside);
}

pub fn draw_bluetooth(painter: &Painter, r: Rect, c: Color32) {
    let cx = r.center().x;
    let top = r.top() + 2.0;
    let bot = r.bottom() - 2.0;
    let mid = r.center().y;
    let dx = r.width() * 0.24;
    let dy = (bot - top) * 0.24;
    let pts = vec![
        Pos2::new(cx - dx, mid - dy),
        Pos2::new(cx + dx, mid + dy),
        Pos2::new(cx, bot),
        Pos2::new(cx, top),
        Pos2::new(cx + dx, mid - dy),
        Pos2::new(cx - dx, mid + dy),
    ];
    painter.add(Shape::line(pts, Stroke::new(1.5, c)));
}

pub fn draw_lightning(painter: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let h = r.height();
    let p = |nx: f32, ny: f32| Pos2::new(r.left() + nx * w, r.top() + ny * h);
    let poly = vec![
        p(0.58, 0.04),
        p(0.18, 0.55),
        p(0.49, 0.55),
        p(0.38, 0.96),
        p(0.82, 0.43),
        p(0.51, 0.43),
    ];
    painter.add(Shape::convex_polygon(poly, c, Stroke::NONE));
}

pub fn draw_star(painter: &Painter, center: Pos2, outer_r: f32, color: Color32, filled: bool) {
    let inner_r = outer_r * 0.46;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rad = if i % 2 == 0 { outer_r } else { inner_r };
        pts.push(Pos2::new(center.x + rad * ang.cos(), center.y + rad * ang.sin()));
    }
    if filled {
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        let mut closed = pts;
        closed.push(closed[0]);
        painter.add(Shape::line(closed, Stroke::new(1.3, color)));
    }
}

pub fn draw_refresh(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let pts: Vec<Pos2> = (0..=16)
        .map(|i| {
            let ang = -0.3 + i as f32 * (std::f32::consts::TAU * 0.80) / 16.0;
            Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin())
        })
        .collect();
    if let Some(&end) = pts.last() {
        painter.add(Shape::line(pts, Stroke::new(1.5, color)));
        painter.line_segment([end, Pos2::new(end.x - 3.6, end.y - 0.8)], Stroke::new(1.5, color));
        painter.line_segment([end, Pos2::new(end.x - 0.6, end.y - 3.8)], Stroke::new(1.5, color));
    }
}

pub fn draw_close(painter: &Painter, center: Pos2, half: f32, color: Color32) {
    let s = Stroke::new(1.5, color);
    painter.line_segment([Pos2::new(center.x - half, center.y - half), Pos2::new(center.x + half, center.y + half)], s);
    painter.line_segment([Pos2::new(center.x + half, center.y - half), Pos2::new(center.x - half, center.y + half)], s);
}

pub fn draw_window_icon(painter: &Painter, r: Rect, c: Color32) {
    let box_r = Rect::from_center_size(r.center(), Vec2::new(r.width() * 0.82, r.height() * 0.72));
    painter.rect_stroke(box_r, CornerRadius::same(2), Stroke::new(1.4, c), eframe::egui::StrokeKind::Inside);
    painter.line_segment(
        [Pos2::new(box_r.left() + 1.0, box_r.top() + 3.8), Pos2::new(box_r.right() - 1.0, box_r.top() + 3.8)],
        Stroke::new(1.3, c),
    );
}

pub fn draw_power_icon(painter: &Painter, r: Rect, c: Color32) {
    let center = Pos2::new(r.center().x, r.center().y + 0.6);
    let rad = r.width() * 0.34;
    let pts: Vec<Pos2> = (0..=14)
        .map(|i| {
            let ang = -std::f32::consts::FRAC_PI_2 + 0.55 + i as f32 * (std::f32::consts::TAU - 1.1) / 14.0;
            Pos2::new(center.x + rad * ang.cos(), center.y + rad * ang.sin())
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(1.5, c)));
    painter.line_segment(
        [Pos2::new(center.x, center.y - rad - 1.4), Pos2::new(center.x, center.y - 0.5)],
        Stroke::new(1.5, c),
    );
}

pub fn draw_bell_icon(painter: &Painter, r: Rect, c: Color32) {
    let cx = r.center().x;
    let top = r.top() + 2.0;
    let bot = r.bottom() - 3.6;
    let pts = vec![
        Pos2::new(cx - 5.0, bot),
        Pos2::new(cx - 3.6, top + 3.5),
        Pos2::new(cx - 1.8, top + 0.8),
        Pos2::new(cx + 1.8, top + 0.8),
        Pos2::new(cx + 3.6, top + 3.5),
        Pos2::new(cx + 5.0, bot),
    ];
    painter.add(Shape::line(pts, Stroke::new(1.4, c)));
    painter.line_segment([Pos2::new(cx - 5.5, bot), Pos2::new(cx + 5.5, bot)], Stroke::new(1.4, c));
    painter.circle_filled(Pos2::new(cx, r.bottom() - 1.6), 1.3, c);
}

pub fn draw_exit_icon(painter: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5, c);
    let left = r.left() + 2.0;
    let top = r.top() + 2.2;
    let bot = r.bottom() - 2.2;
    let mid_x = r.center().x;
    let mid_y = r.center().y;
    painter.add(Shape::line(
        vec![Pos2::new(mid_x, top), Pos2::new(left, top), Pos2::new(left, bot), Pos2::new(mid_x, bot)],
        s,
    ));
    let right = r.right() - 1.8;
    painter.line_segment([Pos2::new(mid_x - 1.5, mid_y), Pos2::new(right, mid_y)], s);
    painter.line_segment([Pos2::new(right - 3.0, mid_y - 2.8), Pos2::new(right, mid_y)], s);
    painter.line_segment([Pos2::new(right - 3.0, mid_y + 2.8), Pos2::new(right, mid_y)], s);
}

pub fn draw_check_icon(painter: &Painter, center: Pos2, c: Color32) {
    let pts = vec![
        Pos2::new(center.x - 4.0, center.y + 0.2),
        Pos2::new(center.x - 1.2, center.y + 3.0),
        Pos2::new(center.x + 4.4, center.y - 3.2),
    ];
    painter.add(Shape::line(pts, Stroke::new(1.9, c)));
}
