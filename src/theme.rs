//! Visual identity: palette, fonts, custom widgets (rings, sparklines, nav).
use crate::icons::{self, Icon};
use egui::{
    pos2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Response,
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
pub const PURPLE: Color32 = Color32::from_rgb(0xA7, 0x8B, 0xFA);
const ON_ACCENT: Color32 = Color32::from_rgb(0x18, 0x0E, 0x05);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Ghost,
    Link,
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Debug)]
pub enum ThemeId {
    Classic,
    Aurora,
}

impl Default for ThemeId {
    fn default() -> Self {
        ThemeId::Aurora
    }
}

static THEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

pub fn set_theme(id: ThemeId) {
    THEME.store(
        match id {
            ThemeId::Classic => 0,
            ThemeId::Aurora => 1,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn theme_id() -> ThemeId {
    match THEME.load(std::sync::atomic::Ordering::Relaxed) {
        0 => ThemeId::Classic,
        _ => ThemeId::Aurora,
    }
}

pub fn is_aurora() -> bool {
    theme_id() == ThemeId::Aurora
}

/// Runtime palette accessors: `Classic` keeps the original orange palette,
/// `Aurora` is the v0.8 design (deep navy + violet/cyan accents).
pub fn accent() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x8B, 0x5C, 0xF6)
    } else {
        ACCENT
    }
}

pub fn accent2() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x22, 0xD3, 0xEE)
    } else {
        BLUE
    }
}

pub fn accent_soft() -> Color32 {
    if is_aurora() {
        Color32::from_rgba_premultiplied(0x1E, 0x14, 0x3A, 40)
    } else {
        ACCENT_SOFT
    }
}

pub fn on_accent() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x0B, 0x07, 0x18)
    } else {
        ON_ACCENT
    }
}

pub fn bg() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x06, 0x08, 0x12)
    } else {
        BG
    }
}

pub fn sidebar() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x0A, 0x0D, 0x1A)
    } else {
        SIDEBAR
    }
}

pub fn card_fill() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x0F, 0x14, 0x24)
    } else {
        CARD
    }
}

pub fn card_fill_hi() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x15, 0x1C, 0x30)
    } else {
        CARD_HI
    }
}

pub fn stroke() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x20, 0x28, 0x40)
    } else {
        STROKE
    }
}

pub fn stroke_hi() -> Color32 {
    if is_aurora() {
        Color32::from_rgb(0x33, 0x3F, 0x60)
    } else {
        STROKE_HI
    }
}

pub fn radius() -> f32 {
    if is_aurora() {
        18.0
    } else {
        16.0
    }
}

/// Aurora-only background gradient, painted behind the content.
pub fn paint_background(ui: &Ui) {
    if !is_aurora() {
        return;
    }
    let rect = ui.max_rect();
    let mut mesh = egui::Mesh::default();
    let top_left = Color32::from_rgb(0x0B, 0x0A, 0x1B);
    let top_right = Color32::from_rgb(0x1C, 0x12, 0x38);
    mesh.colored_vertex(rect.left_top(), top_left);
    mesh.colored_vertex(rect.right_top(), top_right);
    mesh.colored_vertex(rect.right_bottom(), bg());
    mesh.colored_vertex(rect.left_bottom(), bg());
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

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

    apply_style(ctx);
}

/// Rebuild egui visuals from the active palette (also used on theme switch).
pub fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let mut v = egui::Visuals::dark();
    v.panel_fill = bg();
    v.window_fill = card_fill();
    v.extreme_bg_color = Color32::from_rgb(0x07, 0x09, 0x12);
    v.faint_bg_color = Color32::from_rgb(0x11, 0x16, 0x26);
    v.window_stroke = Stroke::new(1.0_f32, stroke());
    v.selection.bg_fill = accent_soft();
    v.selection.stroke = Stroke::new(1.0_f32, accent());
    v.hyperlink_color = accent2();
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.bg_fill = card_fill();
    v.widgets.inactive.weak_bg_fill = card_fill();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, stroke());
    v.widgets.hovered.bg_fill = card_fill_hi();
    v.widgets.hovered.weak_bg_fill = card_fill_hi();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, stroke_hi());
    v.widgets.active.bg_fill = card_fill_hi();
    v.widgets.active.weak_bg_fill = card_fill_hi();
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, stroke_hi());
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
        .fill(card_fill())
        .stroke(Stroke::new(1.0_f32, stroke()))
        .rounding(Rounding::same(radius()))
        .inner_margin(Margin::symmetric(18.0, 14.0))
}

#[allow(dead_code)]
pub fn card_hi() -> Frame {
    Frame::none()
        .fill(card_fill_hi())
        .stroke(Stroke::new(1.0_f32, stroke_hi()))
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

/// Section title with a vector icon + muted subtitle.
pub fn heading_icon(ui: &mut Ui, icon: Icon, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        icons::paint(ui.painter(), rect, icon, accent());
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(title).font(bold(17.0)).color(TEXT));
            if !subtitle.is_empty() {
                ui.label(egui::RichText::new(subtitle).size(12.5).color(MUTED));
            }
        });
    });
}

/// Friendly placeholder for empty lists.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, hint: &str) {
    ui.add_space(24.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 44.0), Sense::hover());
    icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(34.0)),
        icon,
        FAINT,
    );
    ui.add_space(4.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(title).font(bold(14.5)).color(TEXT));
        ui.label(egui::RichText::new(hint).size(11.5).color(MUTED));
    });
    ui.add_space(24.0);
}

/// Card frame that highlights its border when `selected`.
pub fn card_selectable(selected: bool) -> Frame {
    let stroke = if selected {
        Stroke::new(1.0_f32, accent().gamma_multiply(0.55))
    } else {
        Stroke::new(1.0_f32, stroke())
    };
    Frame::none()
        .fill(card_fill())
        .stroke(stroke)
        .rounding(Rounding::same(radius()))
        .inner_margin(Margin::symmetric(18.0, 16.0))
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

/// Custom button with a vector icon. Auto width, or full width when `wide`.
pub fn button(ui: &mut Ui, icon: Icon, label: &str, kind: BtnKind) -> Response {
    button_impl(ui, icon, label, kind, false, None, None)
}

pub fn button_colored(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    kind: BtnKind,
    color: Color32,
) -> Response {
    button_impl(ui, icon, label, kind, false, Some(color), None)
}

pub fn button_wide(ui: &mut Ui, icon: Icon, label: &str, kind: BtnKind) -> Response {
    button_impl(ui, icon, label, kind, true, None, None)
}

/// Button with a fixed width (for table-like layouts).
pub fn button_sized(ui: &mut Ui, icon: Icon, label: &str, kind: BtnKind, width: f32) -> Response {
    button_impl(ui, icon, label, kind, false, None, Some(width))
}

fn button_impl(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    kind: BtnKind,
    wide: bool,
    tint: Option<Color32>,
    fixed_width: Option<f32>,
) -> Response {
    let enabled = ui.is_enabled();
    let link = kind == BtnKind::Link;
    let font_size = if link { 11.8 } else { 13.0 };
    let text_color = match kind {
        BtnKind::Primary => {
            if enabled {
                on_accent()
            } else {
                FAINT
            }
        }
        BtnKind::Ghost => {
            if enabled {
                TEXT
            } else {
                FAINT
            }
        }
        BtnKind::Link => tint.unwrap_or(BLUE),
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(font_size),
        text_color,
    );

    let icon_size = if link { 14.0 } else { 16.0 };
    let gap = 8.0;
    let pad_x = if link { 6.0 } else { 18.0 };
    let content = icon_size + gap + galley.size().x;
    let height = if link { 24.0 } else { 34.0 };
    let width = if let Some(w) = fixed_width {
        w.min(ui.available_width())
    } else if wide {
        ui.available_width()
    } else {
        (content + pad_x * 2.0).min(ui.available_width())
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();

    match kind {
        BtnKind::Primary => {
            let fill = if enabled {
                lerp(accent(), Color32::WHITE, 0.10 * hover)
            } else {
                stroke()
            };
            p.rect_filled(rect, Rounding::same(10.0), fill);
        }
        BtnKind::Ghost => {
            if hover > 0.0 && enabled {
                p.rect_filled(
                    rect,
                    Rounding::same(10.0),
                    lerp(card_fill(), card_fill_hi(), hover),
                );
            }
            p.rect_stroke(
                rect,
                Rounding::same(10.0),
                Stroke::new(1.0_f32, lerp(stroke(), stroke_hi(), hover)),
            );
        }
        BtnKind::Link => {
            if hover > 0.0 && enabled {
                p.rect_filled(
                    rect,
                    Rounding::same(7.0),
                    Color32::from_white_alpha((16.0 * hover) as u8),
                );
            }
        }
    }

    let fg = if !enabled {
        FAINT
    } else if let Some(c) = tint {
        c
    } else if link {
        BLUE
    } else {
        MUTED
    };
    let start_x = if wide {
        rect.center().x - content / 2.0
    } else {
        rect.left() + pad_x
    };
    let icon_center = pos2(start_x + icon_size / 2.0, rect.center().y);
    icons::paint(
        p,
        egui::Rect::from_center_size(icon_center, Vec2::splat(icon_size)),
        icon,
        fg,
    );
    p.galley(
        pos2(
            start_x + icon_size + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(diameter, diameter), Sense::hover());
    let p = ui.painter();
    let center = rect.center();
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

    // Value, centered by its actual galley box (digits have no descenders,
    // so Align2::CENTER_CENTER would sit slightly low).
    let font = bold((diameter * 0.24).clamp(15.0, 24.0));
    let galley = p.layout_no_wrap(value.to_owned(), font, TEXT);
    // Slight optical lift: digits have no descenders, so the ink box sits
    // a little below the layout box centre.
    let lift = (diameter * 0.02).min(2.5);
    p.galley(
        center - galley.size() / 2.0 - Vec2::new(0.0, lift),
        galley,
        TEXT,
    );

    if !label.is_empty() {
        p.text(
            center + Vec2::new(0.0, diameter * 0.22),
            Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(11.5),
            MUTED,
        );
    }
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

/// Square check mark used by selectable lists in confirmation dialogs.
pub fn check(ui: &mut Ui, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let p = ui.painter();
    let accent = accent();
    let border = if on { accent } else { FAINT };
    p.rect_filled(
        rect,
        Rounding::same(4.0),
        if on {
            accent.gamma_multiply(0.22)
        } else {
            Color32::TRANSPARENT
        },
    );
    p.rect_stroke(rect, Rounding::same(4.0), Stroke::new(1.2_f32, border));
    if on {
        p.line_segment(
            [
                rect.left_top() + Vec2::new(3.6, 8.2),
                rect.left_top() + Vec2::new(6.6, 11.4),
            ],
            Stroke::new(1.8_f32, accent),
        );
        p.line_segment(
            [
                rect.left_top() + Vec2::new(6.6, 11.4),
                rect.left_top() + Vec2::new(12.4, 4.8),
            ],
            Stroke::new(1.8_f32, accent),
        );
    }
    resp
}

/// Sidebar item: vector icon + label, pill background when selected / hovered.
pub fn nav_item(ui: &mut Ui, icon: Icon, label: &str, selected: bool) -> Response {
    let height = 32.0;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    let bg = if selected {
        accent_soft()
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
            accent(),
        );
    }
    let fg = if selected {
        accent()
    } else if resp.hovered() {
        TEXT
    } else {
        MUTED
    };
    let icon_center = rect.left_center() + Vec2::new(20.0, 0.0);
    icons::paint(
        p,
        egui::Rect::from_center_size(icon_center, Vec2::splat(15.0)),
        icon,
        fg,
    );
    p.text(
        rect.left_center() + Vec2::new(38.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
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
