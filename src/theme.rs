//! Visual identity: palettes, typography, shared widgets (rings, sparklines, nav).
use crate::icons::{self, Icon};
use egui::{
    pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    Response, Rounding, Sense, Shadow, Shape, Stroke, Ui, Vec2,
};

// ---- Classic (v0.9 original) palette -------------------------------------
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

// ---- Atelier palette: graphite ink, brushed champagne, ivory, jade -------
const AT_BG: Color32 = Color32::from_rgb(0x15, 0x16, 0x1B);
const AT_SIDEBAR: Color32 = Color32::from_rgb(0x0F, 0x10, 0x14);
const AT_CARD: Color32 = Color32::from_rgb(0x1C, 0x1E, 0x24);
const AT_CARD_HI: Color32 = Color32::from_rgb(0x26, 0x29, 0x32);
const AT_SUNKEN: Color32 = Color32::from_rgb(0x11, 0x12, 0x16);
const AT_STROKE: Color32 = Color32::from_rgb(0x2C, 0x2F, 0x38);
const AT_STROKE_HI: Color32 = Color32::from_rgb(0x47, 0x4C, 0x58);
const AT_TEXT: Color32 = Color32::from_rgb(0xF4, 0xEF, 0xE2);
const AT_MUTED: Color32 = Color32::from_rgb(0xAD, 0xA9, 0x9D);
const AT_FAINT: Color32 = Color32::from_rgb(0x76, 0x73, 0x6B);
const AT_ACCENT: Color32 = Color32::from_rgb(0xD4, 0xB9, 0x86);
const AT_ACCENT2: Color32 = Color32::from_rgb(0xE8, 0xD6, 0xAC);
const AT_ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x16, 0x13, 0x0E, 26);
const AT_ON_ACCENT: Color32 = Color32::from_rgb(0x19, 0x15, 0x10);
const AT_JADE: Color32 = Color32::from_rgb(0x58, 0xB8, 0x96);
const AT_AMBER: Color32 = Color32::from_rgb(0xD8, 0xA6, 0x57);
const AT_ROSE: Color32 = Color32::from_rgb(0xD9, 0x70, 0x70);
const AT_INFO: Color32 = Color32::from_rgb(0x86, 0xA8, 0xC6);

// ---- Alloy: cool paper, deep teal, pressed-steel blue --------------------
// Faithful to assets/themes/TuneForge-Alloy.svg: a light instrument board,
// #edf3f4 paper, #f7fafb rails, white cards and one deep-teal signal colour.
const AL_BG: Color32 = Color32::from_rgb(0xED, 0xF3, 0xF4);
const AL_SIDEBAR: Color32 = Color32::from_rgb(0xF7, 0xFA, 0xFB);
const AL_CARD: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
// Exact SVG control fill (inner buttons on white cards) and alert-panel tint.
const AL_CARD_HI: Color32 = Color32::from_rgb(0xED, 0xF3, 0xF4);
const AL_SUNKEN: Color32 = Color32::from_rgb(0xE0, 0xEF, 0xEC);
const AL_STROKE: Color32 = Color32::from_rgb(0xD9, 0xE6, 0xE7);
const AL_STROKE_HI: Color32 = Color32::from_rgb(0xC0, 0xDF, 0xD7);
const AL_TEXT: Color32 = Color32::from_rgb(0x15, 0x28, 0x2B);
const AL_MUTED: Color32 = Color32::from_rgb(0x49, 0x65, 0x6C);
const AL_FAINT: Color32 = Color32::from_rgb(0x6E, 0x85, 0x8B);
const AL_ACCENT: Color32 = Color32::from_rgb(0x12, 0x67, 0x5E);
const AL_ACCENT2: Color32 = Color32::from_rgb(0x58, 0x6C, 0x9B);
const AL_ACCENT_SOFT: Color32 = Color32::from_rgb(0xD9, 0xEE, 0xEA);
const AL_ON_ACCENT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const AL_RUST: Color32 = Color32::from_rgb(0xA3, 0x42, 0x20);

// ---- Pulse: midnight telemetry, cyan trace, violet disk ------------------
// Faithful to assets/themes/TuneForge-Pulse.svg: #0c111a ground, #101827
// rails, #111c2b cards, #253952 rules, cyan #6ce0fa signal, #ffad86 load.
const PL_BG: Color32 = Color32::from_rgb(0x0C, 0x11, 0x1A);
const PL_SIDEBAR: Color32 = Color32::from_rgb(0x10, 0x18, 0x27);
const PL_CARD: Color32 = Color32::from_rgb(0x11, 0x1C, 0x2B);
const PL_CARD_HI: Color32 = Color32::from_rgb(0x17, 0x35, 0x4A);
const PL_SUNKEN: Color32 = Color32::from_rgb(0x0B, 0x19, 0x27);
const PL_STROKE: Color32 = Color32::from_rgb(0x25, 0x39, 0x52);
const PL_STROKE_HI: Color32 = Color32::from_rgb(0x3A, 0x58, 0x78);
const PL_TEXT: Color32 = Color32::from_rgb(0xE8, 0xF2, 0xFF);
const PL_MUTED: Color32 = Color32::from_rgb(0xA0, 0xB1, 0xC8);
const PL_FAINT: Color32 = Color32::from_rgb(0x71, 0x86, 0xA0);
const PL_ACCENT: Color32 = Color32::from_rgb(0x6C, 0xE0, 0xFA);
const PL_ACCENT2: Color32 = Color32::from_rgb(0xB5, 0xAB, 0xF9);
const PL_ACCENT_SOFT: Color32 = Color32::from_rgb(0x17, 0x35, 0x4A);
const PL_ON_ACCENT: Color32 = Color32::from_rgb(0x0B, 0x19, 0x27);
const PL_LOAD: Color32 = Color32::from_rgb(0xFF, 0xAD, 0x86);
const PL_JADE: Color32 = Color32::from_rgb(0x7D, 0xE3, 0xC0);

// ---- Ember: charcoal hearth, peach signal, sage for healthy --------------
// Faithful to assets/themes/TuneForge-Ember.svg: #1b1818 ground, #211d1d
// rails, #2b2422 cards, #4e3f3a rules, peach #ffba94 signal, #99cdb6 calm.
const EM_BG: Color32 = Color32::from_rgb(0x1B, 0x18, 0x18);
const EM_SIDEBAR: Color32 = Color32::from_rgb(0x21, 0x1D, 0x1D);
const EM_CARD: Color32 = Color32::from_rgb(0x2B, 0x24, 0x22);
const EM_CARD_HI: Color32 = Color32::from_rgb(0x49, 0x34, 0x2C);
// The SVG's attention panel: #342822 fill inside the #674637 rule.
const EM_SUNKEN: Color32 = Color32::from_rgb(0x34, 0x28, 0x22);
const EM_STROKE: Color32 = Color32::from_rgb(0x4E, 0x3F, 0x3A);
const EM_STROKE_HI: Color32 = Color32::from_rgb(0x67, 0x46, 0x37);
const EM_TEXT: Color32 = Color32::from_rgb(0xFF, 0xF2, 0xE9);
const EM_MUTED: Color32 = Color32::from_rgb(0xD3, 0xBD, 0xB2);
const EM_FAINT: Color32 = Color32::from_rgb(0xA5, 0x90, 0x8A);
const EM_ACCENT: Color32 = Color32::from_rgb(0xFF, 0xBA, 0x94);
const EM_ACCENT2: Color32 = Color32::from_rgb(0x99, 0xCD, 0xB6);
const EM_ACCENT_SOFT: Color32 = Color32::from_rgb(0x49, 0x34, 0x2C);
const EM_ON_ACCENT: Color32 = Color32::from_rgb(0x29, 0x19, 0x13);
const EM_SAGE: Color32 = Color32::from_rgb(0x99, 0xCD, 0xB6);
const EM_FLAME: Color32 = Color32::from_rgb(0xFF, 0xB3, 0x8D);
const EM_RUST: Color32 = Color32::from_rgb(0xC0, 0x6A, 0x50);

/// Complete palette for one visual design. One exhaustive match yields every
/// colour the widgets need, so adding a design can never silently fall back to
/// another theme's fill.
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub topbar: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub sunken: Color32,
    pub stroke: Color32,
    pub stroke_hi: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub info: Color32,
    pub radius: f32,
}

const CLASSIC_PAL: Palette = Palette {
    bg: BG,
    sidebar: SIDEBAR,
    topbar: SIDEBAR,
    card: CARD,
    card_hi: CARD_HI,
    sunken: CARD,
    stroke: STROKE,
    stroke_hi: STROKE_HI,
    text: TEXT,
    muted: MUTED,
    faint: FAINT,
    accent: ACCENT,
    accent2: BLUE,
    accent_soft: ACCENT_SOFT,
    on_accent: ON_ACCENT,
    success: GREEN,
    warning: YELLOW,
    danger: RED,
    info: BLUE,
    radius: 16.0,
};

const AURORA_PAL: Palette = Palette {
    bg: Color32::from_rgb(0x06, 0x08, 0x12),
    sidebar: Color32::from_rgb(0x0A, 0x0D, 0x1A),
    topbar: Color32::from_rgb(0x0A, 0x0D, 0x1A),
    card: Color32::from_rgb(0x0F, 0x14, 0x24),
    card_hi: Color32::from_rgb(0x15, 0x1C, 0x30),
    sunken: Color32::from_rgb(0x0B, 0x10, 0x1E),
    stroke: Color32::from_rgb(0x20, 0x28, 0x40),
    stroke_hi: Color32::from_rgb(0x33, 0x3F, 0x60),
    text: TEXT,
    muted: MUTED,
    faint: FAINT,
    accent: Color32::from_rgb(0x8B, 0x5C, 0xF6),
    accent2: Color32::from_rgb(0x22, 0xD3, 0xEE),
    accent_soft: Color32::from_rgba_premultiplied(0x1E, 0x14, 0x3A, 40),
    on_accent: Color32::from_rgb(0x0B, 0x07, 0x18),
    success: GREEN,
    warning: YELLOW,
    danger: RED,
    info: BLUE,
    radius: 18.0,
};

const ATELIER_PAL: Palette = Palette {
    bg: AT_BG,
    sidebar: AT_SIDEBAR,
    topbar: AT_SIDEBAR,
    card: AT_CARD,
    card_hi: AT_CARD_HI,
    sunken: AT_SUNKEN,
    stroke: AT_STROKE,
    stroke_hi: AT_STROKE_HI,
    text: AT_TEXT,
    muted: AT_MUTED,
    faint: AT_FAINT,
    accent: AT_ACCENT,
    accent2: AT_ACCENT2,
    accent_soft: AT_ACCENT_SOFT,
    on_accent: AT_ON_ACCENT,
    success: AT_JADE,
    warning: AT_AMBER,
    danger: AT_ROSE,
    info: AT_INFO,
    radius: 12.0,
};

const ALLOY_PAL: Palette = Palette {
    bg: AL_BG,
    sidebar: AL_SIDEBAR,
    topbar: AL_SIDEBAR,
    card: AL_CARD,
    card_hi: AL_CARD_HI,
    sunken: AL_SUNKEN,
    stroke: AL_STROKE,
    stroke_hi: AL_STROKE_HI,
    text: AL_TEXT,
    muted: AL_MUTED,
    faint: AL_FAINT,
    accent: AL_ACCENT,
    accent2: AL_ACCENT2,
    accent_soft: AL_ACCENT_SOFT,
    on_accent: AL_ON_ACCENT,
    success: AL_ACCENT,
    warning: AL_RUST,
    danger: AL_RUST,
    info: AL_ACCENT2,
    radius: 14.0,
};

const PULSE_PAL: Palette = Palette {
    bg: PL_BG,
    sidebar: PL_SIDEBAR,
    topbar: PL_SIDEBAR,
    card: PL_CARD,
    card_hi: PL_CARD_HI,
    sunken: PL_SUNKEN,
    stroke: PL_STROKE,
    stroke_hi: PL_STROKE_HI,
    text: PL_TEXT,
    muted: PL_MUTED,
    faint: PL_FAINT,
    accent: PL_ACCENT,
    accent2: PL_ACCENT2,
    accent_soft: PL_ACCENT_SOFT,
    on_accent: PL_ON_ACCENT,
    success: PL_JADE,
    warning: PL_LOAD,
    danger: PL_LOAD,
    info: PL_ACCENT2,
    radius: 13.0,
};

const EMBER_PAL: Palette = Palette {
    bg: EM_BG,
    sidebar: EM_SIDEBAR,
    topbar: EM_SIDEBAR,
    card: EM_CARD,
    card_hi: EM_CARD_HI,
    sunken: EM_SUNKEN,
    stroke: EM_STROKE,
    stroke_hi: EM_STROKE_HI,
    text: EM_TEXT,
    muted: EM_MUTED,
    faint: EM_FAINT,
    accent: EM_ACCENT,
    accent2: EM_ACCENT2,
    accent_soft: EM_ACCENT_SOFT,
    on_accent: EM_ON_ACCENT,
    success: EM_SAGE,
    warning: EM_FLAME,
    danger: EM_RUST,
    info: EM_SAGE,
    radius: 13.0,
};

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
    Atelier,
    Alloy,
    Pulse,
    Ember,
}

impl Default for ThemeId {
    fn default() -> Self {
        ThemeId::Alloy
    }
}

// 0 = Classic, 1 = Aurora, 2 = Atelier, 3 = Alloy, 4 = Pulse, 5 = Ember.
// Alloy is the 1.0 startup design; the other designs remain opt-in.
static THEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(3);

pub fn set_theme(id: ThemeId) {
    THEME.store(
        match id {
            ThemeId::Classic => 0,
            ThemeId::Aurora => 1,
            ThemeId::Atelier => 2,
            ThemeId::Alloy => 3,
            ThemeId::Pulse => 4,
            ThemeId::Ember => 5,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn theme_id() -> ThemeId {
    match THEME.load(std::sync::atomic::Ordering::Relaxed) {
        0 => ThemeId::Classic,
        1 => ThemeId::Aurora,
        2 => ThemeId::Atelier,
        3 => ThemeId::Alloy,
        4 => ThemeId::Pulse,
        5 => ThemeId::Ember,
        _ => ThemeId::Atelier,
    }
}

pub fn is_aurora() -> bool {
    theme_id() == ThemeId::Aurora
}

pub fn is_atelier() -> bool {
    theme_id() == ThemeId::Atelier
}

pub fn is_alloy() -> bool {
    theme_id() == ThemeId::Alloy
}

pub fn is_pulse() -> bool {
    theme_id() == ThemeId::Pulse
}

pub fn is_ember() -> bool {
    theme_id() == ThemeId::Ember
}

/// The three SVG-authored designs that use the native shell and their own
/// full dashboard renderers.
pub fn is_svg_design() -> bool {
    matches!(theme_id(), ThemeId::Alloy | ThemeId::Pulse | ThemeId::Ember)
}

/// Backwards-compatible alias for [`is_svg_design`]; prefer the explicit name
/// in new UI code.
pub fn is_design() -> bool {
    is_svg_design()
}

pub fn palette_of(id: ThemeId) -> &'static Palette {
    match id {
        ThemeId::Classic => &CLASSIC_PAL,
        ThemeId::Aurora => &AURORA_PAL,
        ThemeId::Atelier => &ATELIER_PAL,
        ThemeId::Alloy => &ALLOY_PAL,
        ThemeId::Pulse => &PULSE_PAL,
        ThemeId::Ember => &EMBER_PAL,
    }
}

pub fn palette() -> &'static Palette {
    palette_of(theme_id())
}

/// Shell name printed under the wordmark, matching each SVG.
pub fn design_name() -> &'static str {
    match theme_id() {
        ThemeId::Classic => "CLASSIC",
        ThemeId::Aurora => "AURORA",
        ThemeId::Atelier => "ATELIER",
        ThemeId::Alloy => "ALLOY",
        ThemeId::Pulse => "PULSE",
        ThemeId::Ember => "EMBER",
    }
}

/// Hero title for the dashboard; the three SVG designs name their overview
/// screen themselves instead of reusing the nav label.
pub fn dashboard_title() -> Option<&'static str> {
    match theme_id() {
        ThemeId::Alloy => Some("Что происходит с ПК"),
        ThemeId::Pulse => Some("Мониторинг"),
        ThemeId::Ember => Some("Порядок в системе"),
        _ => None,
    }
}

pub fn dashboard_subtitle() -> Option<&'static str> {
    match theme_id() {
        ThemeId::Alloy => Some("Состояние системы и действие, с которого стоит начать."),
        ThemeId::Pulse => Some("Загрузка ресурсов и вклад процессов в реальном времени."),
        ThemeId::Ember => Some("Сначала проверь, что именно изменится. Потом применяй."),
        _ => None,
    }
}

/// Human name for notifications and the settings cards.
pub fn display_name(id: ThemeId) -> &'static str {
    match id {
        ThemeId::Classic => "Классика",
        ThemeId::Aurora => "Aurora",
        ThemeId::Atelier => "Atelier",
        ThemeId::Alloy => "Alloy",
        ThemeId::Pulse => "Pulse",
        ThemeId::Ember => "Ember",
    }
}

/// Runtime palette accessors. `Classic` keeps the original orange palette,
/// `Aurora` is the v0.8 deep-navy design, `Atelier` is the graphite/champagne
/// instrument theme, and Alloy/Pulse/Ember are the three SVG-authored designs.
/// Every accessor is stable for the legacy themes.
pub fn accent() -> Color32 {
    palette().accent
}

pub fn accent2() -> Color32 {
    palette().accent2
}

pub fn accent_soft() -> Color32 {
    palette().accent_soft
}

pub fn on_accent() -> Color32 {
    palette().on_accent
}

pub fn bg() -> Color32 {
    palette().bg
}

pub fn sidebar() -> Color32 {
    palette().sidebar
}

#[allow(dead_code)]
pub fn topbar() -> Color32 {
    palette().topbar
}

pub fn card_fill() -> Color32 {
    surface()
}

pub fn card_fill_hi() -> Color32 {
    surface_hi()
}

/// Surface helpers for UI code: the raised card, its hover/selected state, and
/// the sunken well used for inputs and instrument readouts.
pub fn surface() -> Color32 {
    palette().card
}

pub fn surface_hi() -> Color32 {
    palette().card_hi
}

pub fn surface_sunken() -> Color32 {
    palette().sunken
}

pub fn sunken() -> Color32 {
    surface_sunken()
}

pub fn stroke() -> Color32 {
    palette().stroke
}

pub fn stroke_hi() -> Color32 {
    palette().stroke_hi
}

pub fn radius() -> f32 {
    palette().radius
}

/// Primary body colour. Legacy themes keep the exact `TEXT` constant;
/// Atelier uses warm ivory and Alloy uses deep ink for contrast.
pub fn text() -> Color32 {
    palette().text
}

pub fn muted() -> Color32 {
    palette().muted
}

pub fn faint() -> Color32 {
    palette().faint
}

/// Status colours follow each design's signal hues.
pub fn success() -> Color32 {
    palette().success
}

pub fn warning() -> Color32 {
    palette().warning
}

pub fn danger() -> Color32 {
    palette().danger
}

pub fn info() -> Color32 {
    palette().info
}

/// True when the palette is light (currently Alloy). Widgets use this for
/// hover washes and shadow strength rather than hard-coding a theme name.
pub fn is_light() -> bool {
    is_alloy()
}

/// Shared per-test lock for the process-global active theme. Every module that
/// sets or renders against `THEME` must hold this guard, otherwise parallel
/// integration tests race on the atomic and observe another test's palette.
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Soft radial gradient painted as a smooth triangle fan (no banding, no
/// stripes) — used for the Atelier instrument glow.
fn radial_glow(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    let steps = 64u32;
    for i in 0..steps {
        let a = i as f32 / steps as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            center + Vec2::new(a.cos(), a.sin()) * radius,
            Color32::TRANSPARENT,
        );
    }
    for i in 0..steps {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % steps);
    }
    painter.add(mesh);
}

/// Background painted behind the content area. Alloy/Pulse/Ember keep the
/// flat paper of their SVG; Atelier keeps its instrument bloom and Aurora its
/// navy gradient.
pub fn paint_background(ui: &Ui) {
    if is_atelier() {
        let rect = ui.max_rect();
        let mut mesh = egui::Mesh::default();
        let top_left = Color32::from_rgb(0x18, 0x19, 0x1F);
        let top_right = Color32::from_rgb(0x1B, 0x1C, 0x23);
        mesh.colored_vertex(rect.left_top(), top_left);
        mesh.colored_vertex(rect.right_top(), top_right);
        mesh.colored_vertex(rect.right_bottom(), Color32::from_rgb(0x10, 0x11, 0x15));
        mesh.colored_vertex(rect.left_bottom(), Color32::from_rgb(0x11, 0x12, 0x16));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);

        // Warm champagne bloom, high and to the right, like a lamp on a
        // brushed metal instrument panel.
        let center = pos2(
            rect.left() + rect.width() * 0.80,
            rect.top() + rect.height() * 0.04,
        );
        let glow = Color32::from_rgba_unmultiplied(0xD4, 0xB9, 0x86, 16);
        radial_glow(
            ui.painter(),
            center,
            rect.width().max(rect.height()) * 0.62,
            glow,
        );
        return;
    }
    if is_design() {
        // SVG designs are flat boards: #edf3f4 / #0c111a / #1b1818 exactly,
        // with no invented gradient behind the cards.
        ui.painter().rect_filled(ui.max_rect(), 0.0, bg());
        return;
    }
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
    let modern = is_atelier() || is_design();
    let mut v = if is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = bg();
    v.window_fill = card_fill();
    v.extreme_bg_color = sunken();
    v.faint_bg_color = card_fill_hi();
    v.window_stroke = Stroke::new(1.0_f32, stroke());
    v.selection.bg_fill = accent_soft();
    v.selection.stroke = Stroke::new(1.0_f32, accent());
    v.hyperlink_color = accent2();
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.inactive.bg_fill = card_fill();
    v.widgets.inactive.weak_bg_fill = card_fill();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, stroke());
    v.widgets.hovered.bg_fill = card_fill_hi();
    v.widgets.hovered.weak_bg_fill = card_fill_hi();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, stroke_hi());
    v.widgets.active.bg_fill = card_fill_hi();
    v.widgets.active.weak_bg_fill = card_fill_hi();
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, stroke_hi());
    let widget_radius = if modern { 8.0 } else { 10.0 };
    v.widgets.inactive.rounding = Rounding::same(widget_radius);
    v.widgets.hovered.rounding = Rounding::same(widget_radius);
    v.widgets.active.rounding = Rounding::same(widget_radius);
    if modern {
        v.window_rounding = Rounding::same(12.0);
        v.menu_rounding = Rounding::same(8.0);
    }
    style.visuals = v;
    if is_design() {
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
    } else if modern {
        style.spacing.item_spacing = Vec2::new(9.0, 8.0);
        style.spacing.button_padding = Vec2::new(16.0, 9.0);
    } else {
        style.spacing.item_spacing = Vec2::new(10.0, 9.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
    }
    ctx.set_style(style);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Raised panel. Atelier/Pulse/Ember add a soft shadow and a tighter radius
/// for layered card depth; Alloy and the legacy themes stay flat.
pub fn card() -> Frame {
    let frame = Frame::none()
        .fill(card_fill())
        .stroke(Stroke::new(1.0_f32, stroke()))
        .rounding(Rounding::same(radius()))
        .inner_margin(Margin::symmetric(18.0, 14.0));
    if is_atelier() || is_pulse() || is_ember() {
        frame.shadow(Shadow {
            offset: vec2(0.0, 4.0),
            blur: 18.0,
            spread: 0.0,
            color: Color32::from_black_alpha(96),
        })
    } else {
        frame
    }
}

#[allow(dead_code)]
pub fn card_hi() -> Frame {
    let modern = is_atelier() || is_design();
    let frame = Frame::none()
        .fill(card_fill_hi())
        .stroke(Stroke::new(1.0_f32, stroke_hi()))
        .rounding(Rounding::same(if modern { 10.0 } else { 14.0 }))
        .inner_margin(Margin::symmetric(16.0, 14.0));
    if is_atelier() || is_pulse() || is_ember() {
        frame.shadow(Shadow {
            offset: vec2(0.0, 2.0),
            blur: 12.0,
            spread: 0.0,
            color: Color32::from_black_alpha(72),
        })
    } else {
        frame
    }
}

/// Inset "instrument well": a recessed surface for live readouts and tables.
/// Falls back to a raised card on the legacy themes.
#[allow(dead_code)]
pub fn well() -> Frame {
    if !is_atelier() && !is_design() {
        return card_hi();
    }
    Frame::none()
        .fill(sunken())
        .stroke(Stroke::new(1.0_f32, stroke()))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(14.0, 10.0))
}

/// Section title + muted subtitle.
pub fn heading(ui: &mut Ui, title: &str, subtitle: &str) {
    let title_size = if is_atelier() { 18.0 } else { 17.0 };
    ui.label(
        egui::RichText::new(title)
            .font(bold(title_size))
            .color(text()),
    );
    if !subtitle.is_empty() {
        ui.label(egui::RichText::new(subtitle).size(12.5).color(muted()));
    }
}

/// Section title with a vector icon + muted subtitle.
pub fn heading_icon(ui: &mut Ui, icon: Icon, title: &str, subtitle: &str) {
    let title_size = if is_atelier() { 18.0 } else { 17.0 };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        icons::paint(ui.painter(), rect, icon, accent());
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(bold(title_size))
                    .color(text()),
            );
            if !subtitle.is_empty() {
                ui.label(egui::RichText::new(subtitle).size(12.5).color(muted()));
            }
        });
    });
}

/// Small tracked label above a title — the Atelier "engraved plate" line.
#[allow(dead_code)]
pub fn eyebrow(ui: &mut Ui, label: &str) {
    let (size, spacing, color) = if is_atelier() {
        (10.0, 1.1, accent())
    } else {
        (9.5, 1.2, faint())
    };
    ui.label(
        egui::RichText::new(label)
            .size(size)
            .extra_letter_spacing(spacing)
            .color(color),
    );
}

/// Large display title for the top of an Atelier page.
#[allow(dead_code)]
pub fn display(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).font(bold(30.0)).color(text()));
}

/// Big readout + tracked caption, for instrument dashboards.
#[allow(dead_code)]
pub fn metric(ui: &mut Ui, value: &str, label: &str) {
    ui.label(egui::RichText::new(value).font(bold(30.0)).color(text()));
    ui.label(
        egui::RichText::new(label)
            .size(10.5)
            .extra_letter_spacing(0.9)
            .color(muted()),
    );
}

/// Muted, tracked section label for grouped navigation/table headers.
#[allow(dead_code)]
pub fn section_label(ui: &mut Ui, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .size(10.0)
            .extra_letter_spacing(1.1)
            .color(faint()),
    );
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
        faint(),
    );
    ui.add_space(4.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(title).font(bold(14.5)).color(text()));
        ui.label(egui::RichText::new(hint).size(11.5).color(muted()));
    });
    ui.add_space(24.0);
}

/// Card frame that highlights its border when `selected`.
pub fn card_selectable(selected: bool) -> Frame {
    let modern = is_atelier() || is_design();
    let stroke = if selected {
        Stroke::new(1.0_f32, accent().gamma_multiply(0.55))
    } else {
        Stroke::new(1.0_f32, stroke())
    };
    let fill = if modern && selected {
        card_fill_hi()
    } else {
        card_fill()
    };
    let frame = Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(radius()))
        .inner_margin(Margin::symmetric(18.0, 16.0));
    if modern && selected && !is_light() {
        frame.shadow(Shadow {
            offset: vec2(0.0, 3.0),
            blur: 14.0,
            spread: 0.0,
            color: Color32::from_black_alpha(80),
        })
    } else {
        frame
    }
}

pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let modern = is_atelier() || is_design();
    let font = FontId::proportional(if modern { 10.5 } else { 11.0 });
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, color.gamma_multiply(1.0));
    let size = galley.size() + Vec2::new(if modern { 16.0 } else { 14.0 }, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let rounding = Rounding::same(if modern { 5.0 } else { 8.0 });
    let fill_alpha = if modern { 0.12 } else { 0.13 };
    ui.painter()
        .rect_filled(rect, rounding, color.gamma_multiply(fill_alpha));
    ui.painter().rect_stroke(
        rect,
        rounding,
        Stroke::new(
            1.0_f32,
            color.gamma_multiply(if modern { 0.4 } else { 0.35 }),
        ),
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
    let modern = is_atelier() || is_design();
    let link = kind == BtnKind::Link;
    let font_size = if link { 11.8 } else { 13.0 };
    let link_color = tint.unwrap_or_else(accent2);
    let text_color = match kind {
        BtnKind::Primary => {
            if enabled {
                on_accent()
            } else {
                faint()
            }
        }
        BtnKind::Ghost => {
            if enabled {
                text()
            } else {
                faint()
            }
        }
        BtnKind::Link => link_color,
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
    let rounding = Rounding::same(if modern { 8.0 } else { 10.0 });

    match kind {
        BtnKind::Primary => {
            let fill = if enabled {
                lerp(accent(), Color32::WHITE, 0.12 * hover)
            } else {
                stroke()
            };
            p.rect_filled(rect, rounding, fill);
            if enabled {
                p.rect_stroke(
                    rect,
                    rounding,
                    Stroke::new(1.0_f32, accent().gamma_multiply(0.7)),
                );
                if !is_light() {
                    // Brushed-metal top highlight on dark instrument panels.
                    p.line_segment(
                        [
                            rect.left_top() + Vec2::new(6.0, 1.0),
                            rect.right_top() + Vec2::new(-6.0, 1.0),
                        ],
                        Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
                    );
                }
            }
        }
        BtnKind::Ghost => {
            if modern {
                p.rect_filled(
                    rect,
                    rounding,
                    lerp(card_fill(), card_fill_hi(), hover).gamma_multiply(hover),
                );
            } else if hover > 0.0 && enabled {
                p.rect_filled(rect, rounding, lerp(card_fill(), card_fill_hi(), hover));
            }
            p.rect_stroke(
                rect,
                rounding,
                Stroke::new(1.0_f32, lerp(stroke(), stroke_hi(), hover)),
            );
        }
        BtnKind::Link => {
            if hover > 0.0 && enabled {
                p.rect_filled(rect, Rounding::same(6.0), accent_soft());
            }
        }
    }

    let fg = if !enabled {
        faint()
    } else {
        match kind {
            BtnKind::Link => link_color,
            BtnKind::Ghost if !modern => tint.unwrap_or_else(muted),
            _ => text_color,
        }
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
    let modern = is_atelier() || is_design();
    let track = stroke();

    p.circle_stroke(center, r, Stroke::new(9.0_f32, track));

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
            Stroke::new(
                13.0_f32,
                color.gamma_multiply(if modern { 0.12 } else { 0.16 }),
            ),
        ));
        p.add(Shape::line(pts, Stroke::new(9.0_f32, color)));
    }

    // Value, centered by its actual galley box (digits have no descenders,
    // so Align2::CENTER_CENTER would sit slightly low).
    let font = bold((diameter * 0.24).clamp(15.0, 24.0));
    let value_color = text();
    let galley = p.layout_no_wrap(value.to_owned(), font, value_color);
    // Slight optical lift: digits have no descenders, so the ink box sits
    // a little below the layout box centre.
    let lift = (diameter * 0.02).min(2.5);
    p.galley(
        center - galley.size() / 2.0 - Vec2::new(0.0, lift),
        galley,
        value_color,
    );

    if !label.is_empty() {
        p.text(
            center + Vec2::new(0.0, diameter * 0.22),
            Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(11.5),
            muted(),
        );
    }
    resp
}

/// Small sparkline, expects values in 0..=100.
pub fn sparkline(ui: &mut Ui, size: Vec2, data: &[f32], color: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    if is_atelier() || is_design() {
        p.rect(
            rect,
            Rounding::same(6.0),
            sunken(),
            Stroke::new(1.0_f32, stroke()),
        );
    } else {
        p.rect(
            rect,
            Rounding::same(8.0),
            Color32::from_rgba_unmultiplied(0, 0, 0, 60),
            Stroke::NONE,
        );
    }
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
        color.gamma_multiply(if is_atelier() { 0.14 } else { 0.10 }),
        Stroke::NONE,
    ));
    p.add(Shape::line(pts, Stroke::new(1.6_f32, color)));
}

/// Square check mark used by selectable lists in confirmation dialogs.
pub fn check(ui: &mut Ui, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let p = ui.painter();
    let accent = accent();
    let border = if on { accent } else { faint() };
    let rounding = Rounding::same(if is_atelier() { 3.0 } else { 4.0 });
    p.rect_filled(
        rect,
        rounding,
        if on {
            accent.gamma_multiply(0.22)
        } else {
            Color32::TRANSPARENT
        },
    );
    p.rect_stroke(rect, rounding, Stroke::new(1.2_f32, border));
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
    let modern = is_atelier() || is_design();
    let height = if modern { 34.0 } else { 32.0 };
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    let rounding = Rounding::same(if modern { 8.0 } else { 10.0 });
    let bg = if selected {
        accent_soft()
    } else if modern {
        if is_light() {
            Color32::from_black_alpha((8.0 * hover) as u8)
        } else {
            Color32::from_white_alpha((8.0 * hover) as u8)
        }
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, (10.0 * hover) as u8)
    };
    p.rect_filled(rect, rounding, bg);
    if selected {
        let bar = if modern {
            egui::Rect::from_min_size(
                pos2(rect.left() + 3.0, rect.center().y - 8.0),
                Vec2::new(2.5, 16.0),
            )
        } else {
            egui::Rect::from_min_size(
                rect.left_center() - Vec2::new(0.0, 10.0),
                Vec2::new(3.0, 20.0),
            )
        };
        p.rect_filled(bar, Rounding::same(2.0), accent());
    }
    let fg = if selected {
        accent()
    } else if resp.hovered() {
        text()
    } else {
        muted()
    };
    let icon_x = if modern { 21.0 } else { 20.0 };
    let icon_center = rect.left_center() + Vec2::new(icon_x, 0.0);
    icons::paint(
        p,
        egui::Rect::from_center_size(icon_center, Vec2::splat(15.0)),
        icon,
        fg,
    );
    let text_x = if modern { 40.0 } else { 38.0 };
    let label_size = if modern { 12.8 } else { 12.5 };
    p.text(
        rect.left_center() + Vec2::new(text_x, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(label_size),
        fg,
    );
    resp
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, stroke()),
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

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ThemeId; 6] = [
        ThemeId::Classic,
        ThemeId::Aurora,
        ThemeId::Atelier,
        ThemeId::Alloy,
        ThemeId::Pulse,
        ThemeId::Ember,
    ];

    // The active theme is process-global; all test modules that set or render
    // against it share one lock so parallel cargo tests cannot race.
    fn guard() -> std::sync::MutexGuard<'static, ()> {
        crate::theme::test_lock()
    }

    fn srgb_channel(v: u8) -> f64 {
        let s = v as f64 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Color32) -> f64 {
        0.2126 * srgb_channel(c.r()) + 0.7152 * srgb_channel(c.g()) + 0.0722 * srgb_channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        let (hi, lo) = if x > y { (x, y) } else { (y, x) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn channel_distance(a: Color32, b: Color32) -> u32 {
        (a.r() as i32 - b.r() as i32).unsigned_abs()
            + (a.g() as i32 - b.g() as i32).unsigned_abs()
            + (a.b() as i32 - b.b() as i32).unsigned_abs()
    }

    #[test]
    fn alloy_is_the_default_and_serde_stays_backwards_compatible() {
        assert_eq!(ThemeId::default(), ThemeId::Alloy);
        assert_eq!(serde_json::to_string(&ThemeId::Alloy).unwrap(), "\"Alloy\"");
        // Existing settings.json files must keep loading verbatim.
        assert_eq!(
            serde_json::from_str::<ThemeId>("\"Classic\"").unwrap(),
            ThemeId::Classic
        );
        assert_eq!(
            serde_json::from_str::<ThemeId>("\"Aurora\"").unwrap(),
            ThemeId::Aurora
        );
        assert_eq!(
            serde_json::from_str::<ThemeId>("\"Atelier\"").unwrap(),
            ThemeId::Atelier
        );
        // Round-trip every variant.
        for id in ALL {
            let text = serde_json::to_string(&id).unwrap();
            assert_eq!(serde_json::from_str::<ThemeId>(&text).unwrap(), id);
        }
        // A legacy JSON document without a theme field falls back to Alloy.
        #[derive(serde::Deserialize)]
        struct Legacy {
            #[serde(default)]
            #[allow(dead_code)]
            theme: ThemeId,
        }
        assert_eq!(
            serde_json::from_str::<Legacy>("{}").unwrap().theme,
            ThemeId::Alloy
        );
        assert_eq!(
            serde_json::from_str::<Legacy>("{\"theme\":\"Aurora\"}")
                .unwrap()
                .theme,
            ThemeId::Aurora
        );
    }

    #[test]
    fn theme_switch_round_trips_all_variants() {
        let _g = guard();
        for id in ALL {
            set_theme(id);
            assert_eq!(theme_id(), id);
            assert_eq!(is_atelier(), id == ThemeId::Atelier);
            assert_eq!(is_aurora(), id == ThemeId::Aurora);
            assert_eq!(is_alloy(), id == ThemeId::Alloy);
            assert_eq!(is_pulse(), id == ThemeId::Pulse);
            assert_eq!(is_ember(), id == ThemeId::Ember);
            assert_eq!(
                is_svg_design(),
                matches!(id, ThemeId::Alloy | ThemeId::Pulse | ThemeId::Ember)
            );
            // The legacy alias must keep agreeing with the public name.
            assert_eq!(is_design(), is_svg_design());
        }
    }

    #[test]
    fn svg_design_flag_marks_only_the_new_shells() {
        let _g = guard();
        for id in ALL {
            set_theme(id);
            assert_eq!(
                is_svg_design(),
                matches!(id, ThemeId::Alloy | ThemeId::Pulse | ThemeId::Ember),
                "wrong svg-design flag for {id:?}"
            );
            let p = palette_of(id);
            // The flag's promise: each new shell owns a full, distinct palette.
            assert_ne!(p.bg, p.card, "{id:?} has no layered surfaces");
            assert_ne!(p.accent, p.bg, "{id:?} has no accent");
        }
        set_theme(ThemeId::default());
    }

    #[test]
    fn surface_and_accent_helpers_track_the_active_palette() {
        let _g = guard();
        for id in ALL {
            set_theme(id);
            let p = palette_of(id);
            assert_eq!(accent(), p.accent, "{id:?}");
            assert_eq!(accent2(), p.accent2, "{id:?}");
            assert_eq!(accent_soft(), p.accent_soft, "{id:?}");
            assert_eq!(on_accent(), p.on_accent, "{id:?}");
            assert_eq!(surface(), p.card, "{id:?}");
            assert_eq!(surface_hi(), p.card_hi, "{id:?}");
            assert_eq!(surface_sunken(), p.sunken, "{id:?}");
            assert_eq!(bg(), p.bg, "{id:?}");
            assert_eq!(sidebar(), p.sidebar, "{id:?}");
            assert_eq!(stroke(), p.stroke, "{id:?}");
            assert_eq!(text(), p.text, "{id:?}");
            assert_eq!(radius(), p.radius, "{id:?}");
        }
        set_theme(ThemeId::default());
    }

    #[test]
    fn classic_palette_is_preserved() {
        let _g = guard();
        set_theme(ThemeId::Classic);
        assert_eq!(accent(), ACCENT);
        assert_eq!(accent2(), BLUE);
        assert_eq!(accent_soft(), ACCENT_SOFT);
        assert_eq!(on_accent(), ON_ACCENT);
        assert_eq!(bg(), BG);
        assert_eq!(sidebar(), SIDEBAR);
        assert_eq!(card_fill(), CARD);
        assert_eq!(card_fill_hi(), CARD_HI);
        assert_eq!(stroke(), STROKE);
        assert_eq!(stroke_hi(), STROKE_HI);
        assert_eq!(radius(), 16.0);
        assert_eq!(text(), TEXT);
        assert_eq!(muted(), MUTED);
        assert_eq!(faint(), FAINT);
        assert_eq!(success(), GREEN);
        assert_eq!(danger(), RED);
    }

    #[test]
    fn aurora_palette_is_preserved() {
        let _g = guard();
        set_theme(ThemeId::Aurora);
        assert_eq!(accent(), Color32::from_rgb(0x8B, 0x5C, 0xF6));
        assert_eq!(accent2(), Color32::from_rgb(0x22, 0xD3, 0xEE));
        assert_eq!(
            accent_soft(),
            Color32::from_rgba_premultiplied(0x1E, 0x14, 0x3A, 40)
        );
        assert_eq!(on_accent(), Color32::from_rgb(0x0B, 0x07, 0x18));
        assert_eq!(bg(), Color32::from_rgb(0x06, 0x08, 0x12));
        assert_eq!(sidebar(), Color32::from_rgb(0x0A, 0x0D, 0x1A));
        assert_eq!(card_fill(), Color32::from_rgb(0x0F, 0x14, 0x24));
        assert_eq!(card_fill_hi(), Color32::from_rgb(0x15, 0x1C, 0x30));
        assert_eq!(stroke(), Color32::from_rgb(0x20, 0x28, 0x40));
        assert_eq!(stroke_hi(), Color32::from_rgb(0x33, 0x3F, 0x60));
        assert_eq!(radius(), 18.0);
        // Legacy type/status accessors keep the shared constants.
        assert_eq!(text(), TEXT);
        assert_eq!(muted(), MUTED);
        assert_eq!(success(), GREEN);
    }

    #[test]
    fn atelier_has_ivory_type_with_high_contrast() {
        let _g = guard();
        set_theme(ThemeId::Atelier);
        assert_eq!(text(), AT_TEXT);
        assert_eq!(muted(), AT_MUTED);
        // Ivory on graphite exceeds WCAG AAA for normal text.
        assert!(
            contrast(text(), bg()) >= 7.0,
            "text/bg contrast = {:.2}",
            contrast(text(), bg())
        );
        assert!(
            contrast(text(), card_fill()) >= 7.0,
            "text/card contrast = {:.2}",
            contrast(text(), card_fill())
        );
        assert!(
            contrast(muted(), bg()) >= 4.5,
            "muted/bg contrast = {:.2}",
            contrast(muted(), bg())
        );
        // Champagne accent and dark ink label on it must stay readable.
        assert!(
            contrast(accent(), bg()) >= 4.5,
            "accent/bg contrast = {:.2}",
            contrast(accent(), bg())
        );
        assert!(
            contrast(on_accent(), accent()) >= 4.5,
            "on-accent/accent contrast = {:.2}",
            contrast(on_accent(), accent())
        );
    }

    #[test]
    fn atelier_palette_is_distinct_from_legacy_themes() {
        let _g = guard();

        set_theme(ThemeId::Classic);
        let classic = (accent(), bg(), card_fill());
        set_theme(ThemeId::Aurora);
        let aurora = (accent(), bg(), card_fill());
        set_theme(ThemeId::Atelier);
        let atelier = (accent(), bg(), card_fill());

        // Atelier is graphite + champagne, not orange or violet.
        assert!(channel_distance(atelier.0, classic.0) > 100);
        assert!(channel_distance(atelier.0, aurora.0) > 100);
        // Graphite base is neutral (no blue cast), unlike both navy themes.
        let spread = |c: Color32| {
            let (lo, hi) = (
                c.r().min(c.g()).min(c.b()) as i32,
                c.r().max(c.g()).max(c.b()) as i32,
            );
            hi - lo
        };
        assert!(spread(atelier.1) <= 12, "graphite base must stay neutral");
        assert!(aurora.1.b() as i32 - aurora.1.r() as i32 >= 12);
        assert!(channel_distance(atelier.1, aurora.1) > 25);
        assert!(channel_distance(atelier.1, classic.1) > 25);

        // Distinct, layered card depth: base < card < raised card.
        assert!(channel_distance(card_fill(), bg()) >= 15);
        assert!(channel_distance(card_fill_hi(), card_fill()) >= 15);
        assert!(channel_distance(stroke(), card_fill()) >= 6);
        // The sunken instrument well sits below the card.
        assert!(channel_distance(AT_SUNKEN, card_fill()) >= 15);
    }

    #[test]
    fn atelier_status_uses_jade() {
        let _g = guard();
        set_theme(ThemeId::Atelier);
        assert_eq!(success(), AT_JADE);
        assert_eq!(warning(), AT_AMBER);
        assert_eq!(danger(), AT_ROSE);
        assert_eq!(info(), AT_INFO);
        assert!(channel_distance(success(), danger()) > 150);
        assert!(
            contrast(success(), bg()) >= 4.5,
            "jade/bg contrast = {:.2}",
            contrast(success(), bg())
        );
    }

    #[test]
    fn radius_tracks_theme_shape() {
        let _g = guard();
        set_theme(ThemeId::Classic);
        assert_eq!(radius(), 16.0);
        set_theme(ThemeId::Aurora);
        assert_eq!(radius(), 18.0);
        set_theme(ThemeId::Atelier);
        assert_eq!(radius(), 12.0);
        set_theme(ThemeId::Alloy);
        assert_eq!(radius(), 14.0);
        set_theme(ThemeId::Pulse);
        assert_eq!(radius(), 13.0);
        set_theme(ThemeId::Ember);
        assert_eq!(radius(), 13.0);
    }

    #[test]
    fn svg_design_palettes_match_their_artwork() {
        let _g = guard();

        set_theme(ThemeId::Alloy);
        assert_eq!(bg(), Color32::from_rgb(0xED, 0xF3, 0xF4));
        assert_eq!(sidebar(), Color32::from_rgb(0xF7, 0xFA, 0xFB));
        assert_eq!(card_fill(), Color32::from_rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(text(), Color32::from_rgb(0x15, 0x28, 0x2B));
        assert_eq!(accent(), Color32::from_rgb(0x12, 0x67, 0x5E));
        assert!(is_light());
        assert!(contrast(text(), bg()) >= 7.0);
        assert!(contrast(accent(), bg()) >= 4.5);
        assert!(contrast(on_accent(), accent()) >= 4.5);

        set_theme(ThemeId::Pulse);
        assert_eq!(bg(), Color32::from_rgb(0x0C, 0x11, 0x1A));
        assert_eq!(card_fill(), Color32::from_rgb(0x11, 0x1C, 0x2B));
        assert_eq!(accent(), Color32::from_rgb(0x6C, 0xE0, 0xFA));
        assert_eq!(accent2(), Color32::from_rgb(0xB5, 0xAB, 0xF9));
        assert!(!is_light());
        assert!(contrast(text(), bg()) >= 7.0);
        assert!(contrast(muted(), bg()) >= 4.5);
        assert!(contrast(on_accent(), accent()) >= 4.5);

        set_theme(ThemeId::Ember);
        assert_eq!(bg(), Color32::from_rgb(0x1B, 0x18, 0x18));
        assert_eq!(card_fill(), Color32::from_rgb(0x2B, 0x24, 0x22));
        assert_eq!(accent(), Color32::from_rgb(0xFF, 0xBA, 0x94));
        assert_eq!(accent2(), Color32::from_rgb(0x99, 0xCD, 0xB6));
        assert!(contrast(text(), bg()) >= 7.0);
        assert!(contrast(accent(), bg()) >= 4.5);
        assert!(contrast(on_accent(), accent()) >= 4.5);

        // Every design remains visually distinct at the accent + ground level.
        let mut seen = Vec::new();
        for id in ALL {
            let p = palette_of(id);
            seen.push((p.accent, p.bg));
        }
        for i in 0..seen.len() {
            for j in i + 1..seen.len() {
                assert!(
                    channel_distance(seen[i].0, seen[j].0) > 40
                        || channel_distance(seen[i].1, seen[j].1) > 40,
                    "themes {i} and {j} are indistinguishable"
                );
            }
        }
    }

    #[test]
    fn the_named_svg_sources_ship_with_the_app() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/themes");
        for (name, signal) in [
            ("TuneForge-Alloy.svg", "#12675e"),
            ("TuneForge-Pulse.svg", "#6ce0fa"),
            ("TuneForge-Ember.svg", "#ffba94"),
        ] {
            let svg = std::fs::read_to_string(root.join(name)).unwrap();
            assert!(svg.contains("viewBox=\"0 0 1320 840\""), "{name}");
            assert!(svg.contains(signal), "{name} lost its signal colour");
        }
    }

    #[test]
    fn shared_components_render_in_every_theme() {
        let _g = guard();
        for id in ALL {
            set_theme(id);
            let ctx = egui::Context::default();
            install(&ctx);
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(900.0, 700.0),
            ));
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    paint_background(ui);
                    eyebrow(ui, "ATELIER / DASHBOARD");
                    display(ui, "Панель");
                    heading(ui, "Заголовок", "Подзаголовок");
                    heading_icon(ui, Icon::Gear, "Настройки", "Описание");
                    well().show(ui, |ui| {
                        metric(ui, "42 %", "НАГРУЗКА");
                        ring(ui, 88.0, 0.62, accent(), "CPU", "62%");
                        sparkline(ui, vec2(160.0, 44.0), &[10.0, 40.0, 30.0, 80.0], accent());
                    });
                    card().show(ui, |ui| {
                        section_label(ui, "ГРУППА");
                        ui.horizontal(|ui| {
                            pill(ui, "активна", success());
                            check(ui, true);
                        });
                        button(ui, Icon::Bolt, "Primary", BtnKind::Primary);
                        button(ui, Icon::Gear, "Ghost", BtnKind::Ghost);
                        button(ui, Icon::Info, "Link", BtnKind::Link);
                        button_wide(ui, Icon::Bolt, "Wide", BtnKind::Ghost);
                    });
                    nav_item(ui, Icon::Gear, "Настройки", true);
                    divider(ui);
                    empty_state(ui, Icon::Info, "Пусто", "Нет данных");
                });
            });
            assert!(!output.shapes.is_empty(), "theme {id:?} produced no shapes");
        }
        set_theme(ThemeId::Alloy);
    }
}
