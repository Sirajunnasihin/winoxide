//! Tema dan widget kecil bergaya macOS (terang + gelap, mengikuti tema sistem).

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Layout, Margin, PointerButton, Rect, Response, RichText, Sense, Shadow, Stroke, TextStyle,
    Theme, Ui, ViewportCommand,
};
use std::sync::Arc;

pub const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);
pub const DANGER: Color32 = Color32::from_rgb(255, 69, 58);
pub const GREEN: Color32 = Color32::from_rgb(48, 209, 88);
pub const ORANGE: Color32 = Color32::from_rgb(255, 159, 10);

pub fn is_dark(ui: &Ui) -> bool {
    ui.visuals().dark_mode
}

pub fn content_bg(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(28, 28, 30) } else { Color32::from_rgb(246, 246, 248) }
}

pub fn sidebar_bg(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(38, 38, 41) } else { Color32::from_rgb(232, 232, 237) }
}

fn card_bg(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(44, 44, 46) } else { Color32::WHITE }
}

fn hairline(dark: bool) -> Color32 {
    if dark { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(22) }
}

fn secondary(dark: bool) -> Color32 {
    if dark { Color32::from_gray(152) } else { Color32::from_gray(110) }
}

/// Pasang font dan gaya untuk kedua tema. Panggil sekali saat start.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert("segoeui".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
            f.insert(0, "segoeui".into());
        }
    }
    ctx.set_fonts(fonts);
    for (theme, dark) in [(Theme::Light, false), (Theme::Dark, true)] {
        ctx.set_style_of(theme, style(dark));
    }
}

fn style(dark: bool) -> egui::Style {
    let mut s = egui::Style::default();
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let line = hairline(dark);
    let r = CornerRadius::same(7);

    v.panel_fill = content_bg(dark);
    v.window_fill = card_bg(dark);
    v.extreme_bg_color = if dark { Color32::from_rgb(30, 30, 32) } else { Color32::WHITE };
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0_f32, line);
    v.window_shadow = Shadow { offset: [0, 10], blur: 40, spread: 0, color: Color32::from_black_alpha(80) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(60) };
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;

    let btn = if dark { Color32::from_rgb(72, 72, 76) } else { Color32::WHITE };
    let btn_hover = if dark { Color32::from_rgb(84, 84, 88) } else { Color32::from_rgb(244, 244, 246) };
    let btn_stroke = Stroke::new(1.0_f32, if dark { Color32::from_white_alpha(18) } else { Color32::from_black_alpha(34) });

    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.inactive.weak_bg_fill = btn;
    v.widgets.inactive.bg_fill = btn;
    v.widgets.inactive.bg_stroke = btn_stroke;
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.weak_bg_fill = btn_hover;
    v.widgets.hovered.bg_fill = btn_hover;
    v.widgets.hovered.bg_stroke = btn_stroke;
    v.widgets.hovered.corner_radius = r;
    v.widgets.active.weak_bg_fill = if dark { Color32::from_rgb(98, 98, 102) } else { Color32::from_gray(228) };
    v.widgets.active.bg_fill = v.widgets.active.weak_bg_fill;
    v.widgets.active.bg_stroke = btn_stroke;
    v.widgets.active.corner_radius = r;
    v.widgets.open.corner_radius = r;
    s.visuals = v;

    s.spacing.item_spacing = vec2(8.0, 7.0);
    s.spacing.button_padding = vec2(14.0, 5.0);
    s.spacing.interact_size.y = 26.0;
    s.spacing.scroll = egui::style::ScrollStyle::floating();
    s.spacing.slider_width = 150.0;

    s.text_styles = [
        (TextStyle::Heading, FontId::proportional(27.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();
    s
}

// ---------- tata letak ----------

pub fn page_title(ui: &mut Ui, title: &str, subtitle: &str) {
    let dark = is_dark(ui);
    ui.add_space(26.0);
    ui.label(RichText::new(title).heading().strong());
    ui.label(RichText::new(subtitle).color(secondary(dark)));
    ui.add_space(16.0);
}

pub fn section_title(ui: &mut Ui, text: &str) {
    let dark = is_dark(ui);
    ui.add_space(4.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.5).strong().color(secondary(dark)));
    ui.add_space(2.0);
}

pub fn hint(ui: &mut Ui, text: impl Into<String>) {
    let dark = is_dark(ui);
    ui.label(RichText::new(text.into()).size(12.5).color(secondary(dark)));
}

/// Kartu putih membulat penuh lebar, seperti grup di Pengaturan macOS.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let dark = is_dark(ui);
    let w = ui.available_width();
    let out = Frame::new()
        .fill(card_bg(dark))
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0_f32, hairline(dark)))
        .inner_margin(Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(w - 34.0);
            add(ui)
        });
    ui.add_space(14.0);
    out.inner
}

pub fn divider(ui: &mut Ui) {
    let dark = is_dark(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, hairline(dark));
}

// ---------- widget ----------

/// Saklar ala macOS/iOS. Cek `.changed()` pada hasilnya.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let dark = is_dark(ui);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let off = if dark { Color32::from_gray(78) } else { Color32::from_gray(208) };
    let bg = off.lerp_to_gamma(ACCENT, t);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), bg);
    let cx = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    p.circle_filled(pos2(cx, rect.center().y + 1.0), 9.0, Color32::from_black_alpha(35));
    p.circle_filled(pos2(cx, rect.center().y), 9.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn filled_button(ui: &mut Ui, text: &str, fill: Color32, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(fill)
            .stroke(Stroke::NONE)
            .min_size(vec2(0.0, 28.0)),
    )
    .clicked()
}

pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    filled_button(ui, text, ACCENT, enabled)
}

pub fn danger(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    filled_button(ui, text, DANGER, enabled)
}

pub fn secondary_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, Button::new(text).min_size(vec2(0.0, 28.0))).clicked()
}

/// Lencana kecil membulat.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.5), color);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), color.gamma_multiply(0.16));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// Bar pemakaian tipis dengan label kiri dan kanan.
pub fn meter(ui: &mut Ui, label: &str, frac: f32, detail: &str) {
    let dark = is_dark(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(detail).color(secondary(dark)));
        });
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let track = if dark { Color32::from_gray(66) } else { Color32::from_gray(228) };
    ui.painter().rect_filled(rect, CornerRadius::same(4), track);
    let frac = frac.clamp(0.0, 1.0);
    let color = if frac > 0.88 { DANGER } else if frac > 0.72 { ORANGE } else { ACCENT };
    let mut fill = rect;
    fill.set_width((rect.width() * frac).max(8.0));
    ui.painter().rect_filled(fill, CornerRadius::same(4), color);
}

/// Butir navigasi sidebar dengan ubin berwarna.
pub fn nav_item(ui: &mut Ui, selected: bool, tile: Color32, glyph: &str, label: &str) -> Response {
    let dark = is_dark(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(8), ACCENT);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), if dark { Color32::from_white_alpha(12) } else { Color32::from_black_alpha(12) });
    }
    let t = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 10.0), vec2(20.0, 20.0));
    p.rect_filled(t, CornerRadius::same(6), tile);
    p.text(t.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(12.5), Color32::WHITE);
    let col = if selected { Color32::WHITE } else { ui.visuals().text_color() };
    ui.painter().text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Area seret jendela (karena judul jendela bawaan dimatikan).
pub fn drag_region(ui: &mut Ui, rect: Rect) {
    let r = ui.interact(rect, ui.id().with("drag_region"), Sense::click_and_drag());
    if r.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if r.double_clicked() {
        let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!max));
    }
}

/// Tombol merah / kuning / hijau di kiri atas.
pub fn traffic_lights(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let area = Rect::from_min_size(ui.cursor().min, vec2(60.0, 14.0));
    let hover = ui.rect_contains_pointer(area);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let defs = [
            Color32::from_rgb(255, 95, 87),
            Color32::from_rgb(254, 188, 46),
            Color32::from_rgb(40, 200, 64),
        ];
        for (i, col) in defs.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::click());
            let c = rect.center();
            let p = ui.painter();
            p.circle_filled(c, 6.0, *col);
            p.circle_stroke(c, 6.0, Stroke::new(0.5_f32, Color32::from_black_alpha(45)));
            if hover {
                let g = Stroke::new(1.2_f32, Color32::from_black_alpha(150));
                match i {
                    0 => {
                        p.line_segment([c + vec2(-2.2, -2.2), c + vec2(2.2, 2.2)], g);
                        p.line_segment([c + vec2(-2.2, 2.2), c + vec2(2.2, -2.2)], g);
                    }
                    1 => {
                        p.line_segment([c + vec2(-2.8, 0.0), c + vec2(2.8, 0.0)], g);
                    }
                    _ => {
                        p.line_segment([c + vec2(-2.8, 0.0), c + vec2(2.8, 0.0)], g);
                        p.line_segment([c + vec2(0.0, -2.8), c + vec2(0.0, 2.8)], g);
                    }
                }
            }
            if resp.clicked() {
                match i {
                    0 => ctx.send_viewport_cmd(ViewportCommand::Close),
                    1 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    _ => {
                        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
                    }
                }
            }
        }
    });
}
