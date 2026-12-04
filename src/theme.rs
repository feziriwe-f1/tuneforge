//! Visual identity: palette, fonts, custom widgets (rings, sparklines, nav).
use egui::{
    Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Response,
    Rounding, Sense, Shape, Stroke, Ui, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(0x0A, 0x0D, 0x13);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x11, 0x18);
pub const CARD: Color32 = Color32::from_rgb(0x13, 0x18, 0x22);
pub const CARD_HI: Color32 = Color32::from_rgb(0x18, 0x1F, 0x2B);
pub const STROKE: Color32 = Color32::from_rgb(0x22, 0x2A, 0x38);
pub const STROKE_HI: Color32 = Color32::from_rgb(0x36, 0x41, 0x55);
pub const TEXT: Color32 = Color32::from_rgb(0xE9, 0xED, 0xF4);
pub const MUTED: Color32 = Color32::from_rgb(0x8A, 0x93, 0xA6);
pub const FAINT: Color32 = Color32::from_rgb(0x5A, 0x64, 0x78);
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x3D);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x22, 0x12, 0x08, 34);
pub const BLUE: Color32 = Color32::from_rgb(0x4D, 0xA3, 0xFF);
pub const GREEN: Color32 = Color32::from_rgb(0x3D, 0xD6, 0x8C);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x5D, 0x5D);
pub const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xC4, 0x4D);

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".to_owned(), FontData::from_owned(bytes).into());
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoe".to_owned());
        }
        if let Ok(bold) = std::fs::read("C:/Windows/Fonts/segoeuib.ttf") {
            fonts
                .font_data
                .insert("segoe-bold".to_owned(), FontData::from_owned(bold).into());
            fonts.families.insert(
                FontFamily::Name("bold".into()),
                vec!["segoe-bold".to_owned(), "segoe".to_owned()],
            );
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(0x09, 0x0C, 0x11);
    v.faint_bg_color = Color32::from_rgb(0x15, 0x1A, 0x24);
    v.window_stroke = Stroke::new(1.0_f32, STROKE);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = BLUE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    v.widgets.hovered.bg_fill = CARD_HI;
    v.widgets.hovered.weak_bg_fill = CARD_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, STROKE_HI);
    v.widgets.active.bg_fill = CARD_HI;
    v.widgets.active.weak_bg_fill = CARD_HI;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, STROKE_HI);
    v.widgets.inactive.rounding = Rounding::same(10.0);
    v.widgets.hovered.rounding = Rounding::same(10.0);
    v.widgets.active.rounding = Rounding::same(10.0);
    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(10.0, 9.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    ctx.set_style(style);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn card() -> Frame {
    Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, STROKE))
        .rounding(Rounding::same(16.0))
        .inner_margin(Margin::symmetric(18.0, 16.0))
}

#[allow(dead_code)]
pub fn card_hi() -> Frame {
    Frame::none()
        .fill(CARD_HI)
        .stroke(Stroke::new(1.0_f32, STROKE_HI))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::symmetric(16.0, 14.0))
}

/// Section title + muted subtitle.
pub fn heading(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(egui::RichText::new(title).font(bold(17.0)).color(TEXT));
    if !subtitle.is_empty() {
        ui.label(egui::RichText::new(subtitle).size(12.5).color(MUTED));
    }
}

pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::proportional(11.0),
        color.gamma_multiply(1.0),
    );
    let size = galley.size() + Vec2::new(14.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(8.0), color.gamma_multiply(0.13));
    ui.painter().rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0_f32, color.gamma_multiply(0.35)),
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// Accent primary button.
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(13.5)
            .color(Color32::from_rgb(0x14, 0x0C, 0x05)),
    )
    .fill(ACCENT)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(10.0))
    .min_size(Vec2::new(0.0, 36.0));
    ui.add(btn)
}

pub fn ghost_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(egui::RichText::new(label).size(13.0).color(TEXT))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, STROKE_HI))
        .rounding(Rounding::same(10.0))
        .min_size(Vec2::new(0.0, 34.0));
    ui.add(btn)
}

/// Circular gauge. Returns the response of the allocated area.
pub fn ring(
    ui: &mut Ui,
    diameter: f32,
    frac: f32,
    color: Color32,
    label: &str,
    value: &str,
) -> Response {
    let frac = frac.clamp(0.0, 1.0);
    let size = Vec2::new(diameter, diameter + 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let center = rect.center_top() + Vec2::new(diameter / 2.0, diameter / 2.0);
    let r = diameter / 2.0 - 6.0;

    p.circle_stroke(center, r, Stroke::new(9.0_f32, STROKE));

    if frac > 0.001 {
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = frac * std::f32::consts::TAU;
        let steps = 72;
        let pts: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let a = start + sweep * (i as f32 / steps as f32);
                center + Vec2::new(a.cos(), a.sin()) * r
            })
            .collect();
        // soft glow
        p.add(Shape::line(
            pts.clone(),
            Stroke::new(13.0_f32, color.gamma_multiply(0.16)),
        ));
        p.add(Shape::line(pts, Stroke::new(9.0_f32, color)));
    }

    p.text(center, Align2::CENTER_CENTER, value, bold(21.0), TEXT);
    p.text(
        center + Vec2::new(0.0, 17.0),
        Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.5),
        MUTED,
    );
    // top label under the ring
    p.text(
        rect.center_bottom() - Vec2::new(0.0, 6.0),
        Align2::CENTER_BOTTOM,
        "",
        egui::FontId::proportional(10.0),
        FAINT,
    );
    resp
}

/// Small sparkline, expects values in 0..=100.
pub fn sparkline(ui: &mut Ui, size: Vec2, data: &[f32], color: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        Rounding::same(8.0),
        Color32::from_rgba_unmultiplied(0, 0, 0, 60),
        Stroke::NONE,
    );
    if data.len() < 2 {
        return;
    }
    let n = data.len();
    let pts: Vec<egui::Pos2> = data
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + rect.width() * (i as f32 / (n - 1) as f32);
            let y = rect.bottom() - rect.height() * (v.clamp(0.0, 100.0) / 100.0) * 0.9 - 2.0;
            egui::pos2(x, y)
        })
        .collect();

    // filled area
    let mut area = pts.clone();
    area.push(egui::pos2(rect.right(), rect.bottom()));
    area.push(egui::pos2(rect.left(), rect.bottom()));
    p.add(Shape::convex_polygon(
        area,
        color.gamma_multiply(0.10),
        Stroke::NONE,
    ));
    p.add(Shape::line(pts, Stroke::new(1.6_f32, color)));
}

/// Sidebar item: icon + label, pill background when selected / hovered.
pub fn nav_item(ui: &mut Ui, icon: &str, label: &str, selected: bool) -> Response {
    let height = 40.0;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    let bg = if selected {
        ACCENT_SOFT
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, (10.0 * hover) as u8)
    };
    p.rect_filled(rect, Rounding::same(10.0), bg);
    if selected {
        p.rect_filled(
            egui::Rect::from_min_size(
                rect.left_center() - Vec2::new(0.0, 10.0),
                Vec2::new(3.0, 20.0),
            ),
            Rounding::same(2.0),
            ACCENT,
        );
    }
    let fg = if selected {
        ACCENT
    } else if resp.hovered() {
        TEXT
    } else {
        MUTED
    };
    p.text(
        rect.left_center() + Vec2::new(15.0, 0.0),
        Align2::LEFT_CENTER,
        icon,
        FontId::proportional(15.0),
        fg,
    );
    p.text(
        rect.left_center() + Vec2::new(41.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        fg,
    );
    resp
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, STROKE),
    );
}

pub fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    let b = b as f64;
    if b < KB {
        format!("{b:.0} Б")
    } else if b < KB * KB {
        format!("{:.1} КБ", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} МБ", b / KB / KB)
    } else {
        format!("{:.2} ГБ", b / KB / KB / KB)
    }
}
