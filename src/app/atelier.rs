//! Atelier dashboard — the editorial reading of the machine.
//!
//! The shell already prints the page name («Обзор») and its subtitle, so this
//! view opens straight onto a telemetry dateline. Composition, top to bottom:
//!
//! 1. a slim dateline (live telemetry · process count),
//! 2. the health broadsheet: score dial, per-factor breakdown, system identity,
//! 3. the instrument strip: CPU / RAM / disk with live sparklines,
//! 4. two panels: current load (top processes) and the quick actions.
//!
//! Every metric and every action of the legacy dashboard is preserved: CPU and
//! memory history, disk pressure, the weighted health score and its tips, RAM
//! boost, and the shortcuts to Cleanup / Files / Startup / Processes.

use super::{t, truncate, Page, TuneForgeApp};
use crate::icons::{self, Icon};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Frame, Layout, Margin, Rect, Response, RichText,
    Rounding, Sense, Shape, Stroke, Ui, Vec2,
};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ── editorial palette ──────────────────────────────────────────────────────
// Graphite paper, ivory ink, champagne rules, jade for "healthy".
const GRAPHITE: Color32 = Color32::from_rgb(0x12, 0x12, 0x10);
const GRAPHITE_DEEP: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0B);
const IVORY: Color32 = Color32::from_rgb(0xF4, 0xEF, 0xE2);
const IVORY_DIM: Color32 = Color32::from_rgb(0xBD, 0xB6, 0xA6);
const IVORY_FAINT: Color32 = Color32::from_rgb(0x85, 0x7F, 0x70);
const CHAMPAGNE: Color32 = Color32::from_rgb(0xD4, 0xB9, 0x86);
const CHAMPAGNE_DIM: Color32 = Color32::from_rgb(0x9E, 0x86, 0x58);
const JADE: Color32 = Color32::from_rgb(0x7F, 0xAD, 0x93);
const RUST: Color32 = Color32::from_rgb(0xC0, 0x6A, 0x50);

const RULE_ALPHA: u8 = 15;

fn hairline() -> Color32 {
    Color32::from_rgba_unmultiplied(0xF4, 0xEF, 0xE2, RULE_ALPHA)
}

fn veil(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(0xF4, 0xEF, 0xE2, alpha)
}

fn panel() -> Frame {
    Frame::none()
        .fill(GRAPHITE)
        .stroke(Stroke::new(1.0_f32, hairline()))
        .rounding(Rounding::same(3.0))
        .inner_margin(Margin::symmetric(22.0, 16.0))
}

// ── data gathered once per frame ───────────────────────────────────────────

pub(super) struct Proc {
    pub(super) name: String,
    pub(super) cpu: f32,
    pub(super) mem: u64,
}

pub(super) struct Vitals {
    pub(super) cpu: f32,
    pub(super) mem: f32,
    pub(super) disk: f32,
    pub(super) cpu_hist: Vec<f32>,
    pub(super) mem_hist: Vec<f32>,
    pub(super) disk_hist: Vec<f32>,
    pub(super) mem_used: u64,
    pub(super) mem_total: u64,
    pub(super) disk_free: u64,
    pub(super) disk_total: u64,
    pub(super) junk: u64,
    pub(super) startup_n: usize,
    pub(super) process_count: usize,
    pub(super) os: String,
    pub(super) cpu_brand: String,
    pub(super) procs: Vec<Proc>,
    pub(super) boosting: bool,
}

impl Vitals {
    pub(super) fn gather(app: &TuneForgeApp) -> Self {
        let disk = app.monitor.disk_pct();
        Self {
            cpu: app.monitor.cpu,
            mem: app.monitor.mem_pct(),
            disk,
            cpu_hist: app.monitor.cpu_hist.iter().copied().collect(),
            mem_hist: app.monitor.mem_hist.iter().copied().collect(),
            disk_hist: disk_history(disk),
            mem_used: app.monitor.mem_used,
            mem_total: app.monitor.mem_total,
            disk_free: app.monitor.disk_free,
            disk_total: app.monitor.disk_total,
            junk: app.clean.results.values().map(|r| r.bytes).sum(),
            startup_n: app.startup.entries.as_ref().map(|v| v.len()).unwrap_or(0),
            process_count: app.monitor.process_count,
            os: app.monitor.os_name(),
            cpu_brand: app.monitor.cpu_brand(),
            procs: app
                .monitor
                .top_processes()
                .iter()
                .take(3)
                .map(|p| Proc {
                    name: p.name.clone(),
                    cpu: p.cpu,
                    mem: p.mem,
                })
                .collect(),
            boosting: app.ram_rx.is_some(),
        }
    }

    pub(super) fn health_input(&self) -> HealthInput {
        HealthInput {
            disk: self.disk,
            disk_free: self.disk_free,
            mem: self.mem,
            mem_used: self.mem_used,
            mem_total: self.mem_total,
            junk: self.junk,
            startup_n: self.startup_n,
        }
    }
}

// Disk is sampled rather than left empty: the monitor keeps CPU and memory
// history only, so the strip grows its own slow-moving series.
struct DiskTrend {
    points: VecDeque<f32>,
    last: Option<Instant>,
}

static DISK_TREND: Mutex<DiskTrend> = Mutex::new(DiskTrend {
    points: VecDeque::new(),
    last: None,
});

fn disk_history(pct: f32) -> Vec<f32> {
    let mut trend = match DISK_TREND.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if trend.points.is_empty() {
        for _ in 0..24 {
            trend.points.push_back(pct);
        }
    }
    let due = trend
        .last
        .map_or(true, |at| at.elapsed() >= Duration::from_secs(2));
    if due {
        trend.points.push_back(pct);
        while trend.points.len() > 40 {
            trend.points.pop_front();
        }
        trend.last = Some(Instant::now());
    }
    trend.points.iter().copied().collect()
}

// ── scoring ────────────────────────────────────────────────────────────────

pub(super) struct HealthInput {
    pub(super) disk: f32,
    pub(super) disk_free: u64,
    pub(super) mem: f32,
    pub(super) mem_used: u64,
    pub(super) mem_total: u64,
    pub(super) junk: u64,
    pub(super) startup_n: usize,
}

pub(super) struct Factor {
    pub(super) icon: Icon,
    pub(super) label: &'static str,
    pub(super) detail: String,
    /// Points removed from 100. Zero means the factor is healthy.
    pub(super) penalty: i32,
    pub(super) page: Option<Page>,
}

pub(super) struct Health {
    pub(super) score: i32,
    pub(super) rating: &'static str,
    pub(super) tint: Color32,
    pub(super) factors: Vec<Factor>,
}

pub(super) fn health_report(input: &HealthInput) -> Health {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut score = 100i32;
    let mut factors = Vec::with_capacity(4);

    let disk_penalty = if input.disk > 85.0 {
        20
    } else if input.disk > 70.0 {
        8
    } else {
        0
    };
    score -= disk_penalty;
    factors.push(Factor {
        icon: Icon::Disk,
        label: "Диск C:",
        detail: format!(
            "{:.0}% занято · {} свободно",
            input.disk,
            t::fmt_bytes(input.disk_free)
        ),
        penalty: disk_penalty,
        page: Some(Page::Disk),
    });

    let mem_penalty = if input.mem > 85.0 {
        12
    } else if input.mem > 70.0 {
        4
    } else {
        0
    };
    score -= mem_penalty;
    factors.push(Factor {
        icon: Icon::Bolt,
        label: "Память",
        detail: format!(
            "{:.0}% · {} из {}",
            input.mem,
            t::fmt_bytes(input.mem_used),
            t::fmt_bytes(input.mem_total)
        ),
        penalty: mem_penalty,
        page: None,
    });

    let junk_penalty = if input.junk > 3 * GB {
        12
    } else if input.junk > 512 * 1024 * 1024 {
        4
    } else {
        0
    };
    score -= junk_penalty;
    factors.push(Factor {
        icon: Icon::Sparkles,
        label: "Мусор",
        detail: if input.junk == 0 {
            "Не найден".to_string()
        } else {
            format!("{} к очистке", t::fmt_bytes(input.junk))
        },
        penalty: junk_penalty,
        page: Some(Page::Cleanup),
    });

    let startup_penalty = if input.startup_n > 20 { 8 } else { 0 };
    score -= startup_penalty;
    factors.push(Factor {
        icon: Icon::Bolt,
        label: "Автозагрузка",
        detail: format!(
            "{} {}",
            input.startup_n,
            plural(input.startup_n, "программа", "программы", "программ")
        ),
        penalty: startup_penalty,
        page: Some(Page::Startup),
    });

    let score = score.clamp(35, 100);
    let (rating, tint) = if score >= 85 {
        ("Отлично", JADE)
    } else if score >= 65 {
        ("Хорошо", CHAMPAGNE)
    } else {
        ("Требует внимания", RUST)
    };
    Health {
        score,
        rating,
        tint,
        factors,
    }
}

pub(super) fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let tail = n % 100;
    if (11..=14).contains(&tail) {
        many
    } else {
        match n % 10 {
            1 => one,
            2..=4 => few,
            _ => many,
        }
    }
}

// ── small painted widgets ──────────────────────────────────────────────────

pub(super) fn load_tint(v: f32) -> Color32 {
    if v < 50.0 {
        JADE
    } else if v < 80.0 {
        CHAMPAGNE
    } else {
        RUST
    }
}

pub(super) fn penalty_tint(penalty: i32) -> Color32 {
    if penalty >= 12 {
        RUST
    } else if penalty > 0 {
        CHAMPAGNE
    } else {
        JADE
    }
}

fn small_caps(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(
        RichText::new(text)
            .size(9.5)
            .extra_letter_spacing(1.4)
            .color(color),
    );
}

fn tracked(
    ui: &Ui,
    text: &str,
    size: f32,
    tracking: f32,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(size),
            color,
            extra_letter_spacing: tracking,
            ..Default::default()
        },
    );
    ui.fonts(|fonts| fonts.layout_job(job))
}

fn section_head(ui: &mut Ui, title: &str, note: &str, right: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        Rect::from_min_size(pos2(rect.left(), rect.center().y), vec2(14.0, 1.0)),
        Rounding::ZERO,
        CHAMPAGNE,
    );
    let title_g = tracked(ui, title, 9.5, 1.4, IVORY);
    p.galley(
        pos2(rect.left() + 20.0, rect.center().y - title_g.size().y / 2.0),
        title_g.clone(),
        IVORY,
    );
    if !note.is_empty() {
        let note_g = tracked(ui, note, 10.5, 0.0, IVORY_FAINT);
        let note_x = rect.left() + 20.0 + title_g.size().x + 10.0;
        if note_x + note_g.size().x < rect.right() - 110.0 {
            p.galley(
                pos2(note_x, rect.center().y - note_g.size().y / 2.0),
                note_g,
                IVORY_FAINT,
            );
        }
    }
    if !right.is_empty() {
        let right_g = tracked(ui, right, 9.5, 1.2, IVORY_FAINT);
        p.galley(
            pos2(
                rect.right() - right_g.size().x,
                rect.center().y - right_g.size().y / 2.0,
            ),
            right_g,
            IVORY_FAINT,
        );
    }
}

fn dial(ui: &mut Ui, diameter: f32, score: i32, tint: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    let p = ui.painter();
    let center = rect.center();
    let radius = diameter / 2.0 - 9.0;

    p.circle_stroke(center, radius, Stroke::new(4.0_f32, hairline()));

    let frac = (score as f32 / 100.0).clamp(0.0, 1.0);
    if frac > 0.001 {
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = frac * std::f32::consts::TAU;
        let steps = 84;
        let pts: Vec<egui::Pos2> = (0..=steps)
            .map(|i| {
                let a = start + sweep * (i as f32 / steps as f32);
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        p.add(Shape::line(
            pts.clone(),
            Stroke::new(9.0_f32, tint.gamma_multiply(0.14)),
        ));
        p.add(Shape::line(pts, Stroke::new(4.0_f32, tint)));
    }

    // Cardinal ticks, kept faint so the number stays the loudest thing.
    for i in 0..4 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::FRAC_PI_2;
        let dir = vec2(a.cos(), a.sin());
        p.line_segment(
            [
                center + dir * (radius + 7.0),
                center + dir * (radius + 11.0),
            ],
            Stroke::new(1.0_f32, veil(45)),
        );
    }

    let number = score.to_string();
    let galley = p.layout_no_wrap(number, t::bold(52.0), IVORY);
    p.galley(center - galley.size() / 2.0 - vec2(0.0, 7.0), galley, IVORY);
    p.text(
        center + vec2(0.0, 27.0),
        Align2::CENTER_CENTER,
        "ИЗ 100",
        FontId::proportional(8.5),
        IVORY_FAINT,
    );
}

fn spark(p: &egui::Painter, rect: Rect, data: &[f32], tint: Color32) {
    p.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0_f32, hairline()),
    );
    // Quarter rules give the trace a measured, instrument-like ground.
    for i in 1..4 {
        let x = rect.left() + rect.width() * i as f32 / 4.0;
        p.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0_f32, veil(6)),
        );
    }
    if data.len() < 2 {
        return;
    }
    let n = data.len();
    let points: Vec<egui::Pos2> = data
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + rect.width() * (i as f32 / (n - 1) as f32);
            let y = rect.bottom() - rect.height() * (v.clamp(0.0, 100.0) / 100.0);
            pos2(x, y)
        })
        .collect();
    let mut area = points.clone();
    area.push(rect.right_bottom());
    area.push(rect.left_bottom());
    p.add(Shape::convex_polygon(
        area,
        tint.gamma_multiply(0.09),
        Stroke::NONE,
    ));
    p.add(Shape::line(points.clone(), Stroke::new(1.4_f32, tint)));
    if let Some(&last) = points.last() {
        p.circle_filled(last, 2.0, tint);
        p.circle_stroke(last, 3.4, Stroke::new(1.0_f32, tint.gamma_multiply(0.35)));
    }
}

// ── interaction plumbing ───────────────────────────────────────────────────

#[derive(Default)]
pub(super) struct Actions {
    pub(super) boost: bool,
    pub(super) goto: Option<Page>,
}

// ── sections ───────────────────────────────────────────────────────────────

fn dateline(ui: &mut Ui, v: &Vitals) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let p = ui.painter();
    let caption = tracked(ui, "ТЕЛЕМЕТРИЯ · РЕАЛЬНОЕ ВРЕМЯ", 9.5, 1.6, IVORY_FAINT);
    p.galley(
        pos2(rect.left(), rect.center().y - caption.size().y / 2.0),
        caption.clone(),
        IVORY_FAINT,
    );
    let rule_x = rect.left() + caption.size().x + 12.0;
    p.line_segment(
        [
            pos2(rule_x, rect.center().y),
            pos2(rule_x + 26.0, rect.center().y),
        ],
        Stroke::new(1.0_f32, CHAMPAGNE_DIM),
    );
    let count = tracked(
        ui,
        &format!("{} ПРОЦЕССОВ", v.process_count),
        9.5,
        1.3,
        IVORY_FAINT,
    );
    p.galley(
        pos2(
            rect.right() - count.size().x,
            rect.center().y - count.size().y / 2.0,
        ),
        count,
        IVORY_FAINT,
    );
}

fn hero(ui: &mut Ui, v: &Vitals, act: &mut Actions) {
    let health = health_report(&v.health_input());
    let all_clear = health.factors.iter().all(|f| f.penalty == 0);
    let mut goto = None;

    let start_left = ui.cursor().left();

    Frame::none()
        .fill(GRAPHITE)
        .stroke(Stroke::new(1.0_f32, hairline()))
        .rounding(Rounding::same(3.0))
        .inner_margin(Margin::symmetric(28.0, 14.0))
        .show(ui, |ui| {
            let content_top = ui.cursor().top();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(174.0, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    small_caps(ui, "ИНДЕКС ЗДОРОВЬЯ", IVORY_FAINT);
                    ui.add_space(8.0);
                    dial(ui, 118.0, health.score, health.tint);
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(health.rating)
                            .font(t::bold(15.0))
                            .color(IVORY),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("взвешенная оценка")
                            .size(10.0)
                            .color(IVORY_FAINT),
                    );
                });
                ui.add_space(22.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        small_caps(ui, "РАЗБОР ПО КРИТЕРИЯМ", IVORY_FAINT);
                        ui.add_space(4.0);
                        for (i, factor) in health.factors.iter().enumerate() {
                            let last = i + 1 == health.factors.len();
                            let row = factor_row(ui, factor, last);
                            if row.clicked() {
                                if let Some(page) = factor.page {
                                    goto = Some(page);
                                }
                            }
                        }
                        ui.add_space(8.0);
                        if all_clear {
                            ui.label(
                                RichText::new("Проблем не найдено — система в хорошей форме.")
                                    .size(11.0)
                                    .color(JADE),
                            );
                            ui.add_space(3.0);
                        }
                        ui.label(
                            RichText::new(identity_line(v))
                                .size(10.0)
                                .color(IVORY_FAINT),
                        );
                    },
                );
            });

            let rule_x = start_left + 28.0 + 174.0 + 11.0;
            let bottom = ui.min_rect().bottom();
            ui.painter().line_segment(
                [pos2(rule_x, content_top + 2.0), pos2(rule_x, bottom - 2.0)],
                Stroke::new(1.0_f32, hairline()),
            );
        });

    if let Some(page) = goto {
        act.goto = Some(page);
    }
}

fn identity_line(v: &Vitals) -> String {
    let used = v.disk_total.saturating_sub(v.disk_free);
    format!(
        "{} · {} · диск {} из {}",
        v.os,
        truncate(&v.cpu_brand, 34),
        t::fmt_bytes(used),
        t::fmt_bytes(v.disk_total)
    )
}

fn factor_row(ui: &mut Ui, factor: &Factor, last: bool) -> Response {
    let height = 38.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let tint = penalty_tint(factor.penalty);
    let p = ui.painter();

    if factor.page.is_some() && hover > 0.0 {
        p.rect_filled(rect, Rounding::same(2.0), veil((7.0 * hover) as u8));
    }
    icons::paint(
        p,
        Rect::from_center_size(
            pos2(rect.left() + 8.0, rect.center().y - 6.0),
            Vec2::splat(13.0),
        ),
        factor.icon,
        tint,
    );
    p.text(
        pos2(rect.left() + 24.0, rect.top() + 6.0),
        Align2::LEFT_TOP,
        factor.label,
        FontId::proportional(12.5),
        IVORY,
    );
    p.text(
        pos2(rect.left() + 24.0, rect.top() + 22.0),
        Align2::LEFT_TOP,
        &factor.detail,
        FontId::proportional(10.5),
        IVORY_DIM,
    );
    let status = if factor.penalty > 0 {
        format!("−{}", factor.penalty)
    } else {
        "норма".to_string()
    };
    p.text(
        pos2(rect.right() - 2.0, rect.center().y),
        Align2::RIGHT_CENTER,
        status,
        FontId::proportional(11.0),
        tint,
    );
    if !last {
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, hairline()),
        );
    }
    if factor.page.is_some() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn instruments(ui: &mut Ui, v: &Vitals) {
    let height = 132.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(3.0), GRAPHITE_DEEP);
    p.rect_stroke(rect, Rounding::same(3.0), Stroke::new(1.0_f32, hairline()));

    let avg_cpu = if v.cpu_hist.is_empty() {
        v.cpu
    } else {
        v.cpu_hist.iter().sum::<f32>() / v.cpu_hist.len() as f32
    };

    let columns: [(&str, String, String, &[f32], Color32); 3] = [
        (
            "ПРОЦЕССОР",
            format!("{:.0}%", v.cpu),
            format!("ср. {avg_cpu:.0}%"),
            &v.cpu_hist,
            load_tint(v.cpu),
        ),
        (
            "ПАМЯТЬ",
            format!("{:.0}%", v.mem),
            format!(
                "{} из {}",
                t::fmt_bytes(v.mem_used),
                t::fmt_bytes(v.mem_total)
            ),
            &v.mem_hist,
            JADE,
        ),
        (
            "ДИСК C:",
            format!("{:.0}%", v.disk),
            format!("{} свободно", t::fmt_bytes(v.disk_free)),
            &v.disk_hist,
            if v.disk > 90.0 {
                RUST
            } else if v.disk > 75.0 {
                CHAMPAGNE
            } else {
                JADE
            },
        ),
    ];

    let pad_x = 24.0;
    let pad_y = 16.0;
    let col_w = (rect.width() - pad_x * 2.0) / 3.0;
    for (i, (label, value, note, history, tint)) in columns.iter().enumerate() {
        let x = rect.left() + pad_x + col_w * i as f32;
        if i > 0 {
            let split = x - 17.0;
            p.line_segment(
                [
                    pos2(split, rect.top() + pad_y),
                    pos2(split, rect.bottom() - pad_y),
                ],
                Stroke::new(1.0_f32, hairline()),
            );
        }
        let label_g = tracked(ui, label, 9.5, 1.4, IVORY_FAINT);
        p.galley(pos2(x, rect.top() + pad_y), label_g, IVORY_FAINT);
        p.text(
            pos2(x, rect.top() + pad_y + 14.0),
            Align2::LEFT_TOP,
            value,
            t::bold(29.0),
            IVORY,
        );
        p.text(
            pos2(x, rect.top() + pad_y + 52.0),
            Align2::LEFT_TOP,
            note,
            FontId::proportional(10.5),
            IVORY_DIM,
        );
        let spark_rect = Rect::from_min_max(
            pos2(x, rect.bottom() - pad_y - 30.0),
            pos2(x + col_w - 42.0, rect.bottom() - pad_y),
        );
        spark(p, spark_rect, history, *tint);
    }
}

fn panels(ui: &mut Ui, v: &Vitals, act: &mut Actions) -> Rect {
    let width = ui.available_width();
    let gap = 18.0;
    let left_w = ((width - gap) * 0.58).round();
    let right_w = width - gap - left_w;
    let inner_h = 208.0;

    let row =
        ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::left_to_right(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                panel().show(ui, |ui| {
                    ui.set_min_size(vec2(left_w - 44.0, inner_h));
                    load_panel(ui, v, act);
                });
            });
            ui.add_space(gap);
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                panel().show(ui, |ui| {
                    ui.set_min_size(vec2(right_w - 44.0, inner_h));
                    actions_panel(ui, v, act);
                });
            });
        });
    row.response.rect
}

fn load_panel(ui: &mut Ui, v: &Vitals, act: &mut Actions) {
    ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
    section_head(
        ui,
        "НАГРУЗКА СЕЙЧАС",
        "топ процессов по CPU",
        &format!("{} процессов", v.process_count),
    );
    ui.add_space(10.0);
    if v.procs.is_empty() {
        ui.label(
            RichText::new("Собираю данные о процессах…")
                .size(11.5)
                .color(IVORY_DIM),
        );
    }
    for (i, proc) in v.procs.iter().enumerate() {
        process_row(ui, i, proc);
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        if link_row(ui, "Все процессы", "полный список").clicked() {
            act.goto = Some(Page::Processes);
        }
    });
}

fn process_row(ui: &mut Ui, index: usize, proc: &Proc) {
    let height = 42.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let tint = load_tint(proc.cpu);

    p.text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{:02}", index + 1),
        FontId::proportional(10.0),
        IVORY_FAINT,
    );
    p.text(
        pos2(rect.left() + 28.0, rect.top() + 5.0),
        Align2::LEFT_TOP,
        truncate(&proc.name, 26),
        FontId::proportional(12.5),
        IVORY,
    );
    p.text(
        pos2(rect.left() + 28.0, rect.top() + 21.0),
        Align2::LEFT_TOP,
        t::fmt_bytes(proc.mem),
        FontId::proportional(10.5),
        IVORY_DIM,
    );
    p.text(
        pos2(rect.right() - 2.0, rect.top() + 7.0),
        Align2::RIGHT_TOP,
        format!("{:.1}%", proc.cpu),
        FontId::proportional(12.0),
        tint,
    );

    let bar = Rect::from_min_max(
        pos2(rect.left() + 28.0, rect.bottom() - 6.0),
        pos2(rect.right() - 52.0, rect.bottom() - 4.0),
    );
    p.rect_filled(bar, Rounding::same(1.0), hairline());
    let mut filled = bar;
    filled.set_width(bar.width() * (proc.cpu / 100.0).clamp(0.02, 1.0));
    p.rect_filled(filled, Rounding::same(1.0), tint.gamma_multiply(0.85));
}

fn actions_panel(ui: &mut Ui, v: &Vitals, act: &mut Actions) {
    ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
    section_head(ui, "БЫСТРЫЕ ДЕЙСТВИЯ", "", "");
    ui.label(
        RichText::new("Один клик — и система дышит свободнее")
            .size(10.0)
            .color(IVORY_FAINT),
    );
    ui.add_space(6.0);
    let label = if v.boosting {
        "Оптимизирую память…"
    } else {
        "Оптимизировать память"
    };
    if primary_button(ui, label, !v.boosting) {
        act.boost = true;
    }
    ui.add_space(6.0);
    let tools = [
        (
            "Очистить диск от мусора",
            "Временные файлы, кэши, установщики",
            Icon::Sparkles,
            Page::Cleanup,
        ),
        (
            "Найти крупные файлы",
            "Крупные файлы и дубликаты",
            Icon::Folder,
            Page::Files,
        ),
        (
            "Проверить автозагрузку",
            "Программы, стартующие с Windows",
            Icon::Bolt,
            Page::Startup,
        ),
    ];
    for (i, (title, hint, icon, page)) in tools.iter().enumerate() {
        if action_row(ui, i + 1, *icon, title, hint, i + 1 == tools.len()).clicked() {
            act.goto = Some(*page);
        }
    }
}

fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    let fill = if !enabled {
        veil(18)
    } else if hover > 0.0 {
        CHAMPAGNE.gamma_multiply(1.0 - 0.08 * (1.0 - hover))
    } else {
        CHAMPAGNE
    };
    p.rect_filled(rect, Rounding::same(2.0), fill);
    let ink = if enabled { GRAPHITE_DEEP } else { IVORY_FAINT };
    let galley = p.layout_no_wrap(label.to_owned(), t::bold(12.0), ink);
    p.galley(rect.center() - galley.size() / 2.0, galley, ink);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}

fn action_row(
    ui: &mut Ui,
    index: usize,
    icon: Icon,
    title: &str,
    hint: &str,
    last: bool,
) -> Response {
    let height = 42.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, Rounding::same(2.0), veil((6.0 * hover) as u8));
    }
    p.rect_filled(
        Rect::from_min_size(pos2(rect.left(), rect.top()), vec2(rect.width(), 1.0)),
        Rounding::ZERO,
        if index == 1 {
            Color32::TRANSPARENT
        } else {
            hairline()
        },
    );
    p.text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{:02}", index),
        FontId::proportional(9.5),
        CHAMPAGNE_DIM,
    );
    icons::paint(
        p,
        Rect::from_center_size(pos2(rect.left() + 40.0, rect.center().y), Vec2::splat(14.0)),
        icon,
        IVORY_DIM,
    );
    p.text(
        pos2(rect.left() + 58.0, rect.top() + 10.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(12.5),
        IVORY,
    );
    p.text(
        pos2(rect.left() + 58.0, rect.top() + 28.0),
        Align2::LEFT_TOP,
        truncate(hint, 38),
        FontId::proportional(10.0),
        IVORY_FAINT,
    );
    p.text(
        pos2(rect.right() - 2.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "→",
        FontId::proportional(13.0),
        t::accent(),
    );
    if !last {
        p.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, hairline()),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn link_row(ui: &mut Ui, label: &str, hint: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    p.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, hairline()),
    );
    let ink = if hover > 0.0 { IVORY } else { t::accent() };
    p.text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        ink,
    );
    p.text(
        pos2(rect.right() - 2.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{hint} →"),
        FontId::proportional(10.0),
        IVORY_FAINT,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ── composition ────────────────────────────────────────────────────────────

fn compose(ui: &mut Ui, v: &Vitals, act: &mut Actions) -> f32 {
    ui.spacing_mut().item_spacing.y = 0.0;
    let top = ui.cursor().top();
    dateline(ui, v);
    ui.add_space(8.0);
    hero(ui, v, act);
    ui.add_space(11.0);
    instruments(ui, v);
    ui.add_space(11.0);
    let bottom = panels(ui, v, act).bottom();
    bottom - top
}

impl TuneForgeApp {
    pub(super) fn atelier_dashboard(&mut self, ui: &mut egui::Ui) {
        let vitals = Vitals::gather(self);
        let mut actions = Actions::default();
        compose(ui, &vitals, &mut actions);

        if actions.boost {
            self.boost_ram();
        }
        if let Some(page) = actions.goto {
            self.page = page;
        }
    }
}

// ── tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vitals {
        let hist: Vec<f32> = (0..30)
            .map(|i| 20.0 + (i as f32 * 0.7).sin() * 8.0)
            .collect();
        Vitals {
            cpu: 27.0,
            mem: 54.0,
            disk: 72.0,
            cpu_hist: hist.clone(),
            mem_hist: hist,
            disk_hist: vec![71.0; 24],
            mem_used: 8 * 1024 * 1024 * 1024,
            mem_total: 16 * 1024 * 1024 * 1024,
            disk_free: 128 * 1024 * 1024 * 1024,
            disk_total: 512 * 1024 * 1024 * 1024,
            junk: 900 * 1024 * 1024,
            startup_n: 12,
            process_count: 142,
            os: "Windows 11 Pro".into(),
            cpu_brand: "12th Gen Intel Core i7".into(),
            procs: vec![
                Proc {
                    name: "chrome.exe".into(),
                    cpu: 12.4,
                    mem: 700 * 1024 * 1024,
                },
                Proc {
                    name: "explorer.exe".into(),
                    cpu: 3.1,
                    mem: 120 * 1024 * 1024,
                },
                Proc {
                    name: "code.exe".into(),
                    cpu: 1.8,
                    mem: 480 * 1024 * 1024,
                },
            ],
            boosting: false,
        }
    }

    #[test]
    fn health_report_keeps_legacy_weights() {
        let healthy = health_report(&HealthInput {
            disk: 40.0,
            disk_free: 300 << 30,
            mem: 30.0,
            mem_used: 5 << 30,
            mem_total: 16 << 30,
            junk: 0,
            startup_n: 5,
        });
        assert_eq!(healthy.score, 100);
        assert_eq!(healthy.rating, "Отлично");
        assert_eq!(healthy.factors.len(), 4);

        let busy = health_report(&HealthInput {
            disk: 90.0,
            disk_free: 20 << 30,
            mem: 90.0,
            mem_used: 14 << 30,
            mem_total: 16 << 30,
            junk: 4 << 30,
            startup_n: 28,
        });
        assert_eq!(busy.score, 100 - 20 - 12 - 12 - 8);
        assert_eq!(busy.rating, "Требует внимания");
        assert_eq!(busy.tint, RUST);
        assert!(busy.factors.iter().all(|f| f.penalty > 0));

        let floor = health_report(&HealthInput {
            disk: 99.0,
            disk_free: 1,
            mem: 99.0,
            mem_used: 15 << 30,
            mem_total: 16 << 30,
            junk: 40 << 30,
            startup_n: 80,
        });
        assert_eq!(floor.score, 48);
        assert!((35..=100).contains(&floor.score));
    }

    #[test]
    fn dashboard_renders_at_supported_widths() {
        let _g = crate::theme::test_lock();
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let proportional = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(egui::FontFamily::Name("bold".into()), proportional);
        ctx.set_fonts(fonts);

        for width in [760.0_f32, 880.0, 1080.0] {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(width + 16.0, 1600.0),
            ));
            let mut measured = Rect::NOTHING;
            let mut stacked = 0.0;
            let vitals = sample();
            let mut actions = Actions::default();
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    stacked = compose(ui, &vitals, &mut actions);
                    measured = ui.min_rect();
                });
            });
            assert!(
                measured.width() <= width + 0.5,
                "dashboard overflowed {width}: {measured:?}"
            );
            let clipped: Vec<String> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text)
                        if !clipped
                            .clip_rect
                            .expand(1.0)
                            .contains_rect(Rect::from_min_size(text.pos, text.galley.size())) =>
                    {
                        Some(text.galley.job.text.clone())
                    }
                    _ => None,
                })
                .collect();
            assert!(
                clipped.is_empty(),
                "text falls outside the canvas at {width}: {clipped:?}"
            );
            assert!(
                stacked > 600.0,
                "editorial bands should stack past the fold at {width}: {stacked}"
            );
            let texts: Vec<&str> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            for expected in [
                "ИНДЕКС ЗДОРОВЬЯ",
                "РАЗБОР ПО КРИТЕРИЯМ",
                "Диск C:",
                "Память",
                "Мусор",
                "Автозагрузка",
                "ПРОЦЕССОР",
                "ПАМЯТЬ",
                "ДИСК C:",
                "НАГРУЗКА СЕЙЧАС",
                "БЫСТРЫЕ ДЕЙСТВИЯ",
                "Оптимизировать память",
                "Очистить диск от мусора",
                "Найти крупные файлы",
                "Проверить автозагрузку",
                "Все процессы",
            ] {
                assert!(
                    texts.iter().any(|text| *text == expected),
                    "{width}: missing {expected:?}"
                );
            }
            assert!(actions.goto.is_none(), "no interaction was simulated");
        }
    }
}
