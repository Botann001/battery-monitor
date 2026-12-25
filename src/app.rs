use crate::config::{self, AppConfig};
use crate::icons;
use crate::model::{BatteryReading, ChargingState, DeviceStatus, MonitorSnapshot};
use crate::monitor::{self, MonitorCommand, MonitorHandle};
use crate::notify::AlertTracker;
use crate::theme::{self, ACCENT_CYAN, ACCENT_VIOLET, ACCENT_VIOLET_SOFT};
use crate::tray_icon_gen;
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Layout, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, Vec2, ViewportBuilder, ViewportCommand,
};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, HWND_TOPMOST, SPI_GETWORKAREA, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos, ShowWindow,
    SystemParametersInfoW,
};
use windows::core::w;

const DASHBOARD_WIDTH: f32 = 388.0;
const DASHBOARD_CHROME_H: f32 = 166.0;
const CARD_HEIGHT_EST: f32 = 132.0;
const DASHBOARD_MIN_H: f32 = 276.0;
const DASHBOARD_MAX_H: f32 = 580.0;

const MENU_WIDTH: f32 = 244.0;
const MENU_HEIGHT: f32 = 228.0;

const TIP_WIDTH: f32 = 246.0;
const TIP_DELAY: Duration = Duration::from_millis(260);

#[derive(Clone, Copy, PartialEq, Eq)]
enum PopupMode {
    Hidden,
    Dashboard,
    ContextMenu,
    HoverTip,
}

#[derive(Clone, Copy)]
enum MenuIcon {
    Window,
    Refresh,
    Power,
    Bell,
    Exit,
}

pub fn run() -> eframe::Result<()> {
    let viewport = ViewportBuilder::default()
        .with_title("Battery Monitor")
        .with_inner_size([DASHBOARD_WIDTH, DASHBOARD_MIN_H])
        .with_min_inner_size([160.0, 48.0])
        .with_position([-10000.0, -10000.0])
        .with_decorations(false)
        .with_always_on_top()
        .with_resizable(false)
        .with_taskbar(false)
        .with_visible(false);

    let options = eframe::NativeOptions {
        viewport,
        centered: false,
        ..Default::default()
    };

    eframe::run_native(
        "Battery Monitor",
        options,
        Box::new(|cc| {
            theme::configure_fonts_and_visuals(&cc.egui_ctx);
            Ok(Box::new(BatteryApp::new(cc.egui_ctx.clone())))
        }),
    )
}

struct BatteryApp {
    tray: TrayIcon,
    tray_rx: Receiver<TrayIconEvent>,
    autostart_enabled: bool,
    config: AppConfig,
    monitor: MonitorHandle,
    snapshot: MonitorSnapshot,
    alerts: AlertTracker,
    mode: PopupMode,
    did_initial_hide: bool,
    dwm_styled: bool,
    saw_focus: bool,
    last_show: Instant,
    last_hide: Instant,
    last_tray_key: String,
    measured_list_h: Option<f32>,
    last_applied_dash_h: f32,
    hover_entered_at: Option<Instant>,
    hover_rect: Option<(i32, i32, i32, i32)>,
    last_error_banner: Option<String>,
    should_quit: bool,
    refreshing: bool,
}

impl BatteryApp {
    fn new(ctx: egui::Context) -> Self {
        let config = AppConfig::load();
        let autostart_enabled = config::is_autostart_enabled();

        let initial_icon = tray_icon_gen::render_tray_icon(None, config.low_threshold);
        // No native menu or plain-text OS tooltip — right-click opens our dark-glass
        // menu, and hover opens our custom dark-glass tooltip with cyan line icons.
        let tray = TrayIconBuilder::new()
            .with_icon(initial_icon)
            .with_menu_on_left_click(false)
            .build()
            .expect("gagal membuat system tray icon");

        let (tray_tx, tray_rx) = mpsc::channel::<TrayIconEvent>();
        let tray_tx = Mutex::new(tray_tx);
        let ctx_tray = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            // IMPORTANT: tray-icon stops populating TrayIconEvent::receiver() once
            // set_event_handler(Some(..)) is installed, so forward events ourselves.
            if let Ok(tx) = tray_tx.lock() {
                let _ = tx.send(event);
            }
            ctx_tray.request_repaint();
        }));
        let ctx_mon = ctx.clone();
        let monitor = monitor::spawn_monitor(move || {
            ctx_mon.request_repaint();
        });

        let now = Instant::now();
        Self {
            tray,
            tray_rx,
            autostart_enabled,
            config,
            monitor,
            snapshot: MonitorSnapshot::empty(),
            alerts: AlertTracker::new(),
            mode: PopupMode::Hidden,
            did_initial_hide: false,
            dwm_styled: false,
            saw_focus: false,
            last_show: now,
            last_hide: now - Duration::from_secs(1),
            last_tray_key: String::new(),
            measured_list_h: None,
            last_applied_dash_h: 0.0,
            hover_entered_at: None,
            hover_rect: None,
            last_error_banner: None,
            should_quit: false,
            refreshing: true,
        }
    }

    fn apply_dwm_styling_once(&mut self) {
        if self.dwm_styled {
            return;
        }
        unsafe {
            let Ok(hwnd) = FindWindowW(None, w!("Battery Monitor")) else {
                return;
            };
            if hwnd.0.is_null() {
                return;
            }
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const core::ffi::c_void,
                size_of_val(&corner) as u32,
            );
            // Subtle slate-violet DWM border (COLORREF 0x00BBGGRR)
            let border_color: u32 = 0x005B_3B_32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const _ as *const core::ffi::c_void,
                size_of_val(&border_color) as u32,
            );
            self.dwm_styled = true;
        }
    }

    fn process_events(&mut self, ctx: &egui::Context) {
        // 1. Drain monitor snapshots
        let mut got_snapshot = false;
        while let Ok(snap) = self.monitor.snap_rx.try_recv() {
            self.snapshot = snap;
            self.refreshing = false;
            got_snapshot = true;
        }
        if got_snapshot {
            self.alerts.evaluate(
                &self.snapshot.devices,
                self.config.low_threshold,
                self.config.notifications_enabled,
            );
            self.sync_tray_icon();
            if self.mode == PopupMode::Dashboard {
                self.position_dashboard(ctx);
            } else if self.mode == PopupMode::HoverTip {
                self.show_hover_tip(ctx);
            }
        }

        // 2. Drain forwarded tray icon events (left -> dashboard, right -> menu, hover -> tooltip)
        while let Ok(event) = self.tray_rx.try_recv() {
            match event {
                TrayIconEvent::Click {
                    button,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    self.hover_entered_at = None;
                    match button {
                        MouseButton::Left => self.toggle_mode(ctx, PopupMode::Dashboard),
                        MouseButton::Right => self.toggle_mode(ctx, PopupMode::ContextMenu),
                        _ => {}
                    }
                }
                TrayIconEvent::Enter { rect, .. } | TrayIconEvent::Move { rect, .. } => {
                    let bounds = (
                        rect.position.x as i32,
                        rect.position.y as i32,
                        (rect.position.x + rect.size.width as f64) as i32,
                        (rect.position.y + rect.size.height as f64) as i32,
                    );
                    self.hover_rect = Some(bounds);
                    if self.mode == PopupMode::Hidden && self.hover_entered_at.is_none() {
                        self.hover_entered_at = Some(Instant::now());
                    }
                }
                TrayIconEvent::Leave { .. } => {
                    self.hover_entered_at = None;
                    self.hover_rect = None;
                    if self.mode == PopupMode::HoverTip {
                        self.hide(ctx);
                    }
                }
                _ => {}
            }
        }

        // 3. Delayed hover tooltip show (avoids flicker when sweeping across taskbar)
        if self.mode == PopupMode::Hidden {
            if let Some(entered_at) = self.hover_entered_at {
                if entered_at.elapsed() >= TIP_DELAY {
                    if self.is_cursor_over_tray() {
                        self.show_hover_tip(ctx);
                    } else {
                        self.hover_entered_at = None;
                    }
                }
            }
        } else if self.mode == PopupMode::HoverTip && !self.is_cursor_over_tray() {
            self.hover_entered_at = None;
            self.hide(ctx);
        }

        // 4. Intercept OS close request (hide to tray unless explicit Quit)
        if ctx.input(|i| i.viewport().close_requested()) && !self.should_quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide(ctx);
        }
    }

    fn is_cursor_over_tray(&self) -> bool {
        let Some((l, t, r, b)) = self.hover_rect else {
            return false;
        };
        let Some((cx, cy)) = get_cursor_pos() else {
            return false;
        };
        // Small margin handles fractional DPI rounding safely
        cx >= l - 4 && cx <= r + 4 && cy >= t - 4 && cy <= b + 4
    }

    fn desired_hover_tip_height(&self) -> f32 {
        let rows = self.snapshot.devices.len().max(1) as f32;
        20.0 + 20.0 + rows * 26.0 - 4.0
    }

    fn show_hover_tip(&mut self, ctx: &egui::Context) {
        self.apply_dwm_styling_once();
        self.mode = PopupMode::HoverTip;
        self.saw_focus = false;
        self.last_show = Instant::now();

        let w = TIP_WIDTH;
        let h = self.desired_hover_tip_height();
        let ppp = ctx.pixels_per_point().max(1.0);
        let phys_w = (w * ppp).round() as i32;
        let phys_h = (h * ppp).round() as i32;

        let work = get_work_area();
        let center_x = self
            .hover_rect
            .map(|(l, _, r, _)| (l + r) / 2)
            .or_else(|| get_cursor_pos().map(|(x, _)| x))
            .unwrap_or(work.map(|wr| wr.right - phys_w).unwrap_or(100));

        let mut phys_x = center_x - phys_w / 2;
        let mut phys_y = work
            .map(|wr| wr.bottom - phys_h - (10.0 * ppp).round() as i32)
            .unwrap_or(100);

        if let Some(wr) = work {
            let pad = (8.0 * ppp).round() as i32;
            phys_x = phys_x.clamp(wr.left + pad, (wr.right - phys_w - pad).max(wr.left + pad));
            phys_y = phys_y.clamp(wr.top + pad, (wr.bottom - phys_h - pad).max(wr.top + pad));
        }

        // Show without stealing focus from the user's active window/game.
        let shown_no_activate = unsafe {
            FindWindowW(None, w!("Battery Monitor")).ok().is_some_and(|hwnd| {
                !hwnd.0.is_null()
                    && SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        phys_x,
                        phys_y,
                        phys_w,
                        phys_h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )
                    .is_ok()
            })
        };
        if !shown_no_activate {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(
                phys_x as f32 / ppp,
                phys_y as f32 / ppp,
            )));
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        ctx.request_repaint();
    }

    fn toggle_mode(&mut self, ctx: &egui::Context, target: PopupMode) {
        if self.mode == target {
            self.hide(ctx);
        } else if matches!(self.mode, PopupMode::Hidden | PopupMode::HoverTip)
            && (self.mode == PopupMode::HoverTip || self.last_hide.elapsed() > Duration::from_millis(160))
            || matches!(self.mode, PopupMode::Dashboard | PopupMode::ContextMenu)
        {
            self.show_mode(ctx, target);
        }
    }

    fn show_mode(&mut self, ctx: &egui::Context, target: PopupMode) {
        self.apply_dwm_styling_once();
        self.mode = target;
        self.saw_focus = false;
        self.last_show = Instant::now();
        match target {
            PopupMode::Dashboard => self.position_dashboard(ctx),
            PopupMode::ContextMenu => self.position_context_menu(ctx),
            PopupMode::HoverTip => {
                self.show_hover_tip(ctx);
                return;
            }
            PopupMode::Hidden => {}
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.mode = PopupMode::Hidden;
        self.saw_focus = false;
        self.last_hide = Instant::now();
        unsafe {
            if let Ok(hwnd) = FindWindowW(None, w!("Battery Monitor")) {
                if !hwnd.0.is_null() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn desired_dashboard_height(&self) -> f32 {
        let content_h = self
            .measured_list_h
            .unwrap_or_else(|| self.snapshot.devices.len().max(1) as f32 * CARD_HEIGHT_EST);
        (DASHBOARD_CHROME_H + content_h + 6.0).clamp(DASHBOARD_MIN_H, DASHBOARD_MAX_H)
    }

    fn position_dashboard(&mut self, ctx: &egui::Context) {
        let w = DASHBOARD_WIDTH;
        let h = self.desired_dashboard_height();
        self.last_applied_dash_h = h;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));

        if let Some(work) = get_work_area() {
            let ppp = ctx.pixels_per_point().max(1.0);
            let x = (work.right as f32) / ppp - w - 14.0;
            let y = (work.bottom as f32) / ppp - h - 14.0;
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(
                x.max((work.left as f32) / ppp + 8.0),
                y.max((work.top as f32) / ppp + 8.0),
            )));
        }
    }

    fn position_context_menu(&self, ctx: &egui::Context) {
        let w = MENU_WIDTH;
        let h = MENU_HEIGHT;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));

        let ppp = ctx.pixels_per_point().max(1.0);
        let work = get_work_area();
        let cursor = get_cursor_pos();

        let (mut x, mut y) = if let Some((cx, cy)) = cursor {
            ((cx as f32) / ppp - w * 0.65, (cy as f32) / ppp - h - 10.0)
        } else if let Some(wr) = work {
            ((wr.right as f32) / ppp - w - 14.0, (wr.bottom as f32) / ppp - h - 14.0)
        } else {
            (100.0, 100.0)
        };

        if let Some(wr) = work {
            let min_x = (wr.left as f32) / ppp + 8.0;
            let max_x = (wr.right as f32) / ppp - w - 8.0;
            let min_y = (wr.top as f32) / ppp + 8.0;
            let max_y = (wr.bottom as f32) / ppp - h - 8.0;
            x = x.clamp(min_x, max_x.max(min_x));
            y = y.clamp(min_y, max_y.max(min_y));
        }

        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y)));
    }

    fn trigger_refresh(&mut self) {
        self.refreshing = true;
        let _ = self.monitor.cmd_tx.send(MonitorCommand::RefreshNow);
    }

    fn set_primary(&mut self, device_id: String) {
        self.config.primary_device_id = Some(device_id);
        let _ = self.config.save();
        self.sync_tray_icon();
    }

    fn set_autostart(&mut self, enabled: bool) {
        match config::set_autostart(enabled) {
            Ok(()) => {
                self.autostart_enabled = enabled;
                self.last_error_banner = None;
            }
            Err(err) => {
                self.last_error_banner = Some(format!("Auto-start gagal: {err}"));
            }
        }
    }

    fn set_notifications(&mut self, enabled: bool) {
        self.config.notifications_enabled = enabled;
        let _ = self.config.save();
    }

    fn quit_app(&mut self, ctx: &egui::Context) {
        self.should_quit = true;
        let _ = self.monitor.cmd_tx.send(MonitorCommand::Stop);
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn sync_tray_icon(&mut self) {
        let primary = self
            .snapshot
            .pick_primary(self.config.primary_device_id.as_deref());

        let tray_key = match primary {
            Some(d) => format!(
                "{}|{}|{}|{}",
                d.tray_badge_text(),
                d.charging.is_charging_or_wired(),
                d.is_low(self.config.low_threshold),
                d.bar_fraction()
                    .map(|f| (f * 100.0).round() as u32)
                    .unwrap_or(999)
            ),
            None => "none".to_string(),
        };

        if tray_key != self.last_tray_key {
            let icon = tray_icon_gen::render_tray_icon(primary, self.config.low_threshold);
            let _ = self.tray.set_icon(Some(icon));
            self.last_tray_key = tray_key;
        }
    }

    fn render_hover_tip(&self, ui: &mut egui::Ui) {
        let panel_frame = egui::Frame::NONE
            .fill(Color32::TRANSPARENT)
            .inner_margin(egui::Margin::symmetric(12, 10));

        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Battery Monitor")
                        .font(theme::font_semibold(10.5))
                        .color(theme::TEXT_CAPTION),
                );
                ui.add_space(6.0);

                if self.snapshot.devices.is_empty() {
                    ui.label(
                        RichText::new("Tidak ada perangkat terhubung")
                            .font(theme::font_regular(11.5))
                            .color(theme::TEXT_MUTED),
                    );
                    return;
                }

                for (idx, dev) in self.snapshot.devices.iter().enumerate() {
                    let is_charging = dev.charging == ChargingState::ChargingOrWired;
                    let value_color = if is_charging {
                        ACCENT_CYAN
                    } else if let Some(f) = dev.bar_fraction() {
                        theme::health_color(f)
                    } else {
                        theme::TEXT_MUTED
                    };
                    let val_text = match dev.battery {
                        BatteryReading::ExactPercent(p) => format!("{p}%"),
                        BatteryReading::CoarseXInput(l) => {
                            if is_charging {
                                "USB".to_string()
                            } else {
                                l.label().to_string()
                            }
                        }
                        BatteryReading::CoarseSwitchPro(l) => l.label().to_string(),
                        BatteryReading::Unknown { .. } => {
                            if is_charging {
                                "USB".to_string()
                            } else {
                                "--".to_string()
                            }
                        }
                    };

                    ui.horizontal(|ui| {
                        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        icons::draw_device_icon(ui.painter(), ic_r, dev.kind, ACCENT_CYAN);
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(&dev.name)
                                .font(theme::font_semibold(12.0))
                                .color(theme::TEXT_PRIMARY),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(val_text)
                                    .font(theme::font_bold(12.0))
                                    .color(value_color),
                            );
                            if is_charging {
                                let (lr, _) = ui.allocate_exact_size(Vec2::new(10.0, 12.0), Sense::hover());
                                icons::draw_lightning(ui.painter(), lr, ACCENT_CYAN);
                            }
                        });
                    });

                    if idx + 1 < self.snapshot.devices.len() {
                        ui.add_space(4.0);
                    }
                }
            });
    }

    fn render_dashboard(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let primary_id = self
            .snapshot
            .pick_primary(self.config.primary_device_id.as_deref())
            .map(|d| d.id.clone());

        let mut click_refresh = false;
        let mut click_close = false;
        let mut click_quit = false;
        let mut pick_primary: Option<String> = None;
        let mut toggle_autostart = false;
        let mut toggle_notify = false;

        let panel_frame = egui::Frame::NONE
            .fill(Color32::TRANSPARENT)
            .inner_margin(egui::Margin::same(16));

        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ui, |ui| {
                // Header
                ui.horizontal(|ui| {
                    // Glowing cyan-violet brand badge
                    let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    icons::paint_horizontal_gradient(
                        ui.painter(),
                        badge_rect,
                        8.0,
                        Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 46),
                        Color32::from_rgba_unmultiplied(ACCENT_VIOLET.r(), ACCENT_VIOLET.g(), ACCENT_VIOLET.b(), 54),
                    );
                    ui.painter().rect_stroke(
                        badge_rect,
                        CornerRadius::same(8),
                        Stroke::new(1.0, Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 90)),
                        egui::StrokeKind::Inside,
                    );
                    icons::draw_lightning(ui.painter(), badge_rect.shrink(7.0), ACCENT_CYAN);

                    ui.add_space(6.0);

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new("Battery Monitor")
                                .font(theme::font_semibold(15.5))
                                .color(theme::TEXT_PRIMARY),
                        );
                        let age_text = if self.refreshing && self.snapshot.devices.is_empty() {
                            "Memindai perangkat...".to_string()
                        } else {
                            let secs = self.snapshot.updated_at.elapsed().as_secs();
                            if secs < 3 {
                                "Diperbarui baru saja".to_string()
                            } else if secs < 60 {
                                format!("Diperbarui {secs} detik lalu")
                            } else {
                                format!("Diperbarui {} menit lalu", secs / 60)
                            }
                        };
                        ui.label(
                            RichText::new(age_text)
                                .font(theme::font_regular(11.0))
                                .color(theme::TEXT_MUTED),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if draw_icon_button(ui, "close_btn", 26.0, "Sembunyikan (Esc)", |p, r, c| {
                            icons::draw_close(p, r.center(), 4.5, c);
                        }) {
                            click_close = true;
                        }
                        ui.add_space(4.0);
                        let ref_color = if self.refreshing { ACCENT_CYAN } else { theme::TEXT_SECONDARY };
                        if draw_icon_button_colored(
                            ui,
                            "refresh_btn",
                            26.0,
                            "Refresh sekarang",
                            ref_color,
                            |p, r, c| {
                                icons::draw_refresh(p, r.center(), 5.5, c);
                            },
                        ) {
                            click_refresh = true;
                        }
                    });
                });

                if let Some(err) = self
                    .last_error_banner
                    .as_deref()
                    .or(self.snapshot.last_error.as_deref())
                {
                    ui.add_space(8.0);
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(244, 63, 94, 32))
                        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(244, 63, 94, 80)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(err)
                                    .font(theme::font_regular(11.0))
                                    .color(Color32::from_rgb(253, 164, 175)),
                            );
                        });
                }

                ui.add_space(12.0);
                paint_divider(ui);
                ui.add_space(12.0);

                // Device cards list
                let list_max_h = (DASHBOARD_MAX_H - DASHBOARD_CHROME_H).max(120.0);
                let scroll_out = ScrollArea::vertical()
                    .max_height(list_max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if self.snapshot.devices.is_empty() {
                            egui::Frame::NONE
                                .fill(theme::BG_CARD)
                                .stroke(Stroke::new(1.0, theme::BORDER_GLASS))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(18))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.vertical_centered(|ui| {
                                        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                                        icons::draw_bluetooth(ui.painter(), ic_r, ACCENT_VIOLET_SOFT);
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new("Belum ada perangkat terhubung")
                                                .font(theme::font_semibold(13.0))
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                        ui.add_space(3.0);
                                        ui.label(
                                            RichText::new("Sambungkan keyboard, gamepad, atau Bluetooth lalu klik refresh.")
                                                .font(theme::font_regular(11.5))
                                                .color(theme::TEXT_MUTED),
                                        );
                                    });
                                });
                        } else {
                            let len = self.snapshot.devices.len();
                            for (idx, dev) in self.snapshot.devices.iter().enumerate() {
                                let is_primary = primary_id.as_deref() == Some(dev.id.as_str());
                                if draw_device_card(ui, dev, is_primary, self.config.low_threshold) {
                                    pick_primary = Some(dev.id.clone());
                                }
                                if idx + 1 < len {
                                    ui.add_space(10.0);
                                }
                            }
                        }
                    });
                let measured = scroll_out.content_size.y;
                if measured > 10.0 {
                    let prev = self.measured_list_h.unwrap_or(0.0);
                    if (measured - prev).abs() > 2.0 {
                        self.measured_list_h = Some(measured);
                        if self.mode == PopupMode::Dashboard {
                            let target_h = self.desired_dashboard_height();
                            if (target_h - self.last_applied_dash_h).abs() > 2.0 {
                                self.position_dashboard(ctx);
                            }
                        }
                    }
                }

                ui.add_space(4.0);
                paint_divider(ui);
                ui.add_space(10.0);

                // Spacious Footer
                ui.horizontal(|ui| {
                    if draw_glass_toggle_chip(ui, "Auto-start", self.autostart_enabled) {
                        toggle_autostart = true;
                    }
                    ui.add_space(6.0);
                    if draw_glass_toggle_chip(
                        ui,
                        &format!("Notif <{}%", self.config.low_threshold),
                        self.config.notifications_enabled,
                    ) {
                        toggle_notify = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let resp = ui.add(
                            egui::Button::new(
                                RichText::new("Keluar")
                                    .font(theme::font_semibold(11.5))
                                    .color(Color32::from_rgb(251, 113, 133)),
                            )
                            .frame(false),
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            click_quit = true;
                        }
                    });
                });
            });

        if click_refresh {
            self.trigger_refresh();
        }
        if let Some(id) = pick_primary {
            self.set_primary(id);
        }
        if toggle_autostart {
            self.set_autostart(!self.autostart_enabled);
        }
        if toggle_notify {
            self.set_notifications(!self.config.notifications_enabled);
        }
        if click_close {
            self.hide(ctx);
        }
        if click_quit {
            self.quit_app(ctx);
        }
    }

    fn render_context_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut act_open = false;
        let mut act_refresh = false;
        let mut act_autostart = false;
        let mut act_notify = false;
        let mut act_quit = false;

        let panel_frame = egui::Frame::NONE
            .fill(Color32::TRANSPARENT)
            .inner_margin(egui::Margin::same(8));

        egui::CentralPanel::default()
            .frame(panel_frame)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;

                if draw_menu_row(ui, "Buka Dashboard", MenuIcon::Window, None, false) {
                    act_open = true;
                }
                if draw_menu_row(ui, "Refresh Sekarang", MenuIcon::Refresh, None, false) {
                    act_refresh = true;
                }

                ui.add_space(3.0);
                paint_divider(ui);
                ui.add_space(3.0);

                if draw_menu_row(
                    ui,
                    "Auto-start Windows",
                    MenuIcon::Power,
                    Some(self.autostart_enabled),
                    false,
                ) {
                    act_autostart = true;
                }
                if draw_menu_row(
                    ui,
                    &format!("Notifikasi < {}%", self.config.low_threshold),
                    MenuIcon::Bell,
                    Some(self.config.notifications_enabled),
                    false,
                ) {
                    act_notify = true;
                }

                ui.add_space(3.0);
                paint_divider(ui);
                ui.add_space(3.0);

                if draw_menu_row(ui, "Keluar", MenuIcon::Exit, None, true) {
                    act_quit = true;
                }
            });

        if act_open {
            self.show_mode(ctx, PopupMode::Dashboard);
        } else if act_refresh {
            self.trigger_refresh();
            self.hide(ctx);
        } else if act_autostart {
            self.set_autostart(!self.autostart_enabled);
            self.hide(ctx);
        } else if act_notify {
            self.set_notifications(!self.config.notifications_enabled);
            self.hide(ctx);
        } else if act_quit {
            self.quit_app(ctx);
        }
    }
}

impl eframe::App for BatteryApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe 0.38 unconditionally calls window.set_visible(true) after frame 1
        // in epi_integration::post_rendering; hide cleanly right after frame 1.
        if !self.did_initial_hide {
            self.did_initial_hide = true;
            if self.mode == PopupMode::Hidden {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }

        self.process_events(ctx);

        if self.mode == PopupMode::Dashboard {
            ctx.request_repaint_after(Duration::from_secs(1));
        } else if self.mode == PopupMode::HoverTip || self.hover_entered_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(90));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [
            theme::BG_BASE.r() as f32 / 255.0,
            theme::BG_BASE.g() as f32 / 255.0,
            theme::BG_BASE.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if matches!(self.mode, PopupMode::Dashboard | PopupMode::ContextMenu) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.hide(&ctx);
            } else {
                let focused = ctx.input(|i| i.focused);
                if focused {
                    self.saw_focus = true;
                } else if self.saw_focus && self.last_show.elapsed() > Duration::from_millis(220) {
                    self.hide(&ctx);
                }
            }
        }

        // Paint layered dark glass ambient backdrop behind everything.
        let full_rect = ui.max_rect();
        icons::paint_glass_backdrop(ui.painter(), full_rect);

        match self.mode {
            PopupMode::ContextMenu => self.render_context_menu(ui, &ctx),
            PopupMode::HoverTip => self.render_hover_tip(ui),
            PopupMode::Dashboard | PopupMode::Hidden => self.render_dashboard(ui, &ctx),
        }
    }
}

fn draw_device_card(
    ui: &mut egui::Ui,
    dev: &DeviceStatus,
    is_primary: bool,
    low_threshold: u8,
) -> bool {
    let is_charging = dev.charging == ChargingState::ChargingOrWired;
    let is_low = dev.is_low(low_threshold);
    let accent = if is_charging {
        ACCENT_CYAN
    } else if let Some(frac) = dev.bar_fraction() {
        theme::health_color(frac)
    } else {
        theme::BATT_UNKNOWN
    };

    let border_color = if is_primary {
        Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 95)
    } else if is_low {
        Color32::from_rgba_unmultiplied(244, 63, 94, 85)
    } else {
        theme::BORDER_GLASS
    };

    let mut clicked_pin = false;

    let card = egui::Frame::NONE
        .fill(if is_primary {
            theme::BG_CARD_PRIMARY
        } else {
            theme::BG_CARD
        })
        .stroke(Stroke::new(1.0, border_color))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(14, 12));

    let inner = card.show(ui, |ui| {
        ui.set_width(ui.available_width());

        ui.horizontal(|ui| {
            // Left: Cyan line icon directly next to device name + connection & charging pills
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    icons::draw_device_icon(ui.painter(), ic_rect, dev.kind, ACCENT_CYAN);
                    ui.label(
                        RichText::new(&dev.name)
                            .font(theme::font_semibold(14.0))
                            .color(theme::TEXT_PRIMARY),
                    );
                    let (star_rect, star_resp) =
                        ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                    let star_color = if is_primary {
                        ACCENT_CYAN
                    } else if star_resp.hovered() {
                        ACCENT_VIOLET_SOFT
                    } else {
                        theme::TEXT_CAPTION
                    };
                    icons::draw_star(ui.painter(), star_rect.center(), 6.0, star_color, is_primary);
                    if star_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if star_resp
                        .on_hover_text(if is_primary {
                            "Perangkat utama (tampil di ikon tray)"
                        } else {
                            "Jadikan perangkat utama di ikon tray"
                        })
                        .clicked()
                    {
                        clicked_pin = true;
                    }
                });

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    draw_pill(ui, dev.connection.badge(), theme::TEXT_SECONDARY, theme::BG_PILL, false);
                    if is_charging {
                        draw_pill(
                            ui,
                            "Charging",
                            ACCENT_CYAN,
                            Color32::from_rgba_unmultiplied(34, 211, 238, 28),
                            true,
                        );
                    } else if is_low {
                        draw_pill(
                            ui,
                            "Lemah",
                            Color32::from_rgb(251, 113, 133),
                            Color32::from_rgba_unmultiplied(244, 63, 94, 34),
                            false,
                        );
                    }
                });
            });

            // Right: Large battery percentage / status
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(68.0);
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        let (big, small) = match dev.battery {
                            BatteryReading::ExactPercent(pct) => (format!("{pct}%"), None),
                            BatteryReading::CoarseXInput(level) => {
                                if is_charging {
                                    ("USB".to_string(), Some("Terhubung"))
                                } else {
                                    (level.label().to_string(), Some(match level {
                                        crate::model::XInputLevel::Empty => "~5% · XInput",
                                        crate::model::XInputLevel::Low => "~20% · XInput",
                                        crate::model::XInputLevel::Medium => "~55% · XInput",
                                        crate::model::XInputLevel::Full => "~95% · XInput",
                                    }))
                                }
                            }
                            BatteryReading::CoarseSwitchPro(level) => {
                                (level.label().to_string(), Some(match level {
                                    crate::model::SwitchProLevel::Empty => "~5% · Switch Pro",
                                    crate::model::SwitchProLevel::Critical => "~15% · Switch Pro",
                                    crate::model::SwitchProLevel::Low => "~30% · Switch Pro",
                                    crate::model::SwitchProLevel::Medium => "~60% · Switch Pro",
                                    crate::model::SwitchProLevel::Full => "~95% · Switch Pro",
                                }))
                            }
                            BatteryReading::Unknown { last_known_percent } => {
                                if is_charging {
                                    ("USB".to_string(), last_known_percent.map(|_| "Kabel"))
                                } else {
                                    ("--".to_string(), Some("N/A"))
                                }
                            }
                        };
                        ui.label(
                            RichText::new(big)
                                .font(theme::font_bold(22.0))
                                .color(if is_charging { ACCENT_CYAN } else { accent }),
                        );
                        if let Some(sub) = small {
                            ui.label(
                                RichText::new(sub)
                                    .font(theme::font_regular(10.0))
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    });
                });
            });
        });

        ui.add_space(10.0);

        // Smooth gradient battery bar (9px tall)
        let (bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 9.0), Sense::hover());
        icons::paint_battery_bar(ui.painter(), bar_rect, dev.bar_fraction(), is_charging);

        if let Some(sub) = dev.subtitle.as_deref() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(sub)
                    .font(theme::font_regular(10.5))
                    .color(theme::TEXT_CAPTION),
            );
        }
    });

    // Subtle top specular hairline on glass card
    let card_rect = inner.response.rect;
    ui.painter().line_segment(
        [
            Pos2::new(card_rect.left() + 12.0, card_rect.top() + 0.8),
            Pos2::new(card_rect.right() - 12.0, card_rect.top() + 0.8),
        ],
        Stroke::new(0.8, theme::BORDER_HIGHLIGHT),
    );

    clicked_pin
}

fn draw_pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32, with_lightning: bool) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(
            0.75,
            Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 55),
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                if with_lightning {
                    let (lr, _) = ui.allocate_exact_size(Vec2::new(9.0, 11.0), Sense::hover());
                    icons::draw_lightning(ui.painter(), lr, fg);
                }
                ui.label(
                    RichText::new(text)
                        .font(theme::font_semibold(10.0))
                        .color(fg),
                );
            });
        });
}

fn draw_icon_button(
    ui: &mut egui::Ui,
    _id: &str,
    size: f32,
    hover_text: &str,
    draw_fn: impl FnOnce(&egui::Painter, Rect, Color32),
) -> bool {
    draw_icon_button_colored(ui, _id, size, hover_text, theme::TEXT_MUTED, draw_fn)
}

fn draw_icon_button_colored(
    ui: &mut egui::Ui,
    _id: &str,
    size: f32,
    hover_text: &str,
    base_color: Color32,
    draw_fn: impl FnOnce(&egui::Painter, Rect, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        icons::paint_horizontal_gradient(
            ui.painter(),
            rect,
            7.0,
            Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 38),
            Color32::from_rgba_unmultiplied(ACCENT_VIOLET.r(), ACCENT_VIOLET.g(), ACCENT_VIOLET.b(), 44),
        );
    } else {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), Color32::from_rgba_unmultiplied(30, 41, 59, 130));
    }
    let fg = if resp.hovered() {
        theme::TEXT_PRIMARY
    } else {
        base_color
    };
    draw_fn(ui.painter(), rect, fg);
    resp.on_hover_text(hover_text).clicked()
}

fn draw_glass_toggle_chip(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), theme::font_semibold(11.0), theme::TEXT_PRIMARY);
    let w = galley.size().x + 28.0;
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());

    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    if active {
        icons::paint_horizontal_gradient(
            ui.painter(),
            rect,
            7.0,
            Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 42),
            Color32::from_rgba_unmultiplied(ACCENT_VIOLET.r(), ACCENT_VIOLET.g(), ACCENT_VIOLET.b(), 46),
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 95),
            ),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(30, 41, 59, if resp.hovered() { 180 } else { 120 }),
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(1.0, theme::BORDER_GLASS),
            egui::StrokeKind::Inside,
        );
    }

    let dot_center = Pos2::new(rect.left() + 10.0, rect.center().y);
    ui.painter().circle_filled(
        dot_center,
        3.2,
        if active { ACCENT_CYAN } else { theme::TEXT_CAPTION },
    );

    let text_color = if active {
        theme::TEXT_PRIMARY
    } else {
        theme::TEXT_MUTED
    };
    ui.painter().text(
        Pos2::new(rect.left() + 18.5, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        theme::font_semibold(11.0),
        text_color,
    );

    resp.clicked()
}

fn draw_menu_row(
    ui: &mut egui::Ui,
    label: &str,
    icon: MenuIcon,
    checked: Option<bool>,
    danger: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let hovered = resp.hovered();

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if danger {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(244, 63, 94, 48),
            );
        } else {
            icons::paint_horizontal_gradient(
                ui.painter(),
                rect,
                8.0,
                Color32::from_rgba_unmultiplied(ACCENT_CYAN.r(), ACCENT_CYAN.g(), ACCENT_CYAN.b(), 54),
                Color32::from_rgba_unmultiplied(ACCENT_VIOLET.r(), ACCENT_VIOLET.g(), ACCENT_VIOLET.b(), 62),
            );
        }
    }

    let icon_color = if danger {
        Color32::from_rgb(251, 113, 133)
    } else if hovered {
        ACCENT_CYAN
    } else {
        ACCENT_VIOLET_SOFT
    };
    let text_color = if danger {
        Color32::from_rgb(253, 164, 175)
    } else {
        theme::TEXT_PRIMARY
    };

    let icon_rect = Rect::from_center_size(Pos2::new(rect.left() + 17.0, rect.center().y), Vec2::splat(15.0));
    match icon {
        MenuIcon::Window => icons::draw_window_icon(ui.painter(), icon_rect, icon_color),
        MenuIcon::Refresh => icons::draw_refresh(ui.painter(), icon_rect.center(), 5.5, icon_color),
        MenuIcon::Power => icons::draw_power_icon(ui.painter(), icon_rect, icon_color),
        MenuIcon::Bell => icons::draw_bell_icon(ui.painter(), icon_rect, icon_color),
        MenuIcon::Exit => icons::draw_exit_icon(ui.painter(), icon_rect, icon_color),
    }

    ui.painter().text(
        Pos2::new(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        theme::font_semibold(12.5),
        text_color,
    );

    if let Some(is_on) = checked {
        if is_on {
            icons::draw_check_icon(
                ui.painter(),
                Pos2::new(rect.right() - 16.0, rect.center().y),
                ACCENT_CYAN,
            );
        }
    }

    resp.clicked()
}

fn paint_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, theme::BORDER_DIVIDER);
}

fn get_work_area() -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    Some(rect)
}

fn get_cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt).ok()? };
    Some((pt.x, pt.y))
}
