//! Alloy / Pulse / Ember dashboards — the three SVG-authored boards, rebuilt
//! as real egui geometry over live telemetry.
//!
//! One entry point, [`TuneForgeApp::svg_dashboard`], dispatches by palette.
//! Every number comes from `Monitor`/`CleanState`/`StartupState`; every control
//! is a real hit target that calls the same methods as the legacy dashboard
//! (RAM trim and page switches). Nothing is a screenshot.
//!
//! - Alloy: light instrument board — status banner, three white gauges,
//!   process ledger, maintenance column.
//! - Pulse: midnight telemetry — compact load cards, a live CPU trace with
//!   60 s / 5 min / 15 min windows, and a process table with CPU bars.
//! - Ember: warm hearth — "check before changing" banner, three service
//!   cards, resource meters and a confirmation checklist.
//!
//! All three keep the same action set: RAM trim, Cleanup, Files, Startup,
//! Processes (plus Disk / metric shortcuts where the artwork offers them).

use super::*;
use crate::icons::{self, Icon};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Painter, Rect, Response, Rounding, Sense, Shape, Stroke,
    Ui, Vec2,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ── SVG constants ──────────────────────────────────────────────────────────

/// Alloy's pale mint banner (#e0efec / #c0dfd7 in the artwork).
const ALLOY_BANNER: Color32 = Color32::from_rgb(0xE0, 0xEF, 0xEC);
const ALLOY_BANNER_EDGE: Color32 = Color32::from_rgb(0xC0, 0xDF, 0xD7);
/// Ember's raised hearth panel (#342822 / #674637).
const EMBER_HEARTH: Color32 = Color32::from_rgb(0x34, 0x28, 0x22);
const EMBER_HEARTH_EDGE: Color32 = Color32::from_rgb(0x67, 0x46, 0x37);

const GAP: f32 = 14.0;

// ── data snapshot ──────────────────────────────────────────────────────────

struct ProcRow {
    name: String,
    cpu: f32,
    mem: u64,
}

struct Vitals {
    cpu: f32,
    mem: f32,
    disk: f32,
    mem_used: u64,
    mem_total: u64,
    disk_free: u64,
    disk_total: u64,
    cpu_hist: Vec<f32>,
    mem_hist: Vec<f32>,
    procs: Vec<ProcRow>,
    process_count: usize,
    junk: u64,
    startup_n: Option<usize>,
    boosting: bool,
}

impl Vitals {
    fn gather(app: &TuneForgeApp) -> Self {
        Self {
            cpu: app.monitor.cpu,
            mem: app.monitor.mem_pct(),
            disk: app.monitor.disk_pct(),
            mem_used: app.monitor.mem_used,
            mem_total: app.monitor.mem_total,
            disk_free: app.monitor.disk_free,
            disk_total: app.monitor.disk_total,
            cpu_hist: app.monitor.cpu_hist.iter().copied().collect(),
            mem_hist: app.monitor.mem_hist.iter().copied().collect(),
            procs: app
                .monitor
                .top_processes()
                .iter()
                .take(4)
                .map(|p| ProcRow {
                    name: p.name.clone(),
                    cpu: p.cpu,
                    mem: p.mem,
                })
                .collect(),
            process_count: app.monitor.process_count,
            junk: app.clean.results.values().map(|r| r.bytes).sum(),
            startup_n: app.startup.entries.as_ref().map(Vec::len),
            boosting: app.ram_rx.is_some(),
        }
    }

    fn health(&self) -> Health {
        let mut score = 100i32;
        score -= if self.disk > 85.0 {
            20
        } else if self.disk > 70.0 {
            8
        } else {
            0
        };
        score -= if self.mem > 85.0 {
            12
        } else if self.mem > 70.0 {
            4
        } else {
            0
        };
        score -= if self.junk > 3 * 1024 * 1024 * 1024 {
            12
        } else if self.junk > 512 * 1024 * 1024 {
            4
        } else {
            0
        };
        score -= match self.startup_n {
            Some(n) if n > 20 => 8,
            _ => 0,
        };
        let score = score.clamp(35, 100);
        let (rating, tint) = if score >= 85 {
            ("Отлично", t::success())
        } else if score >= 65 {
            ("Хорошо", t::warning())
        } else {
            ("Требует внимания", t::danger())
        };
        Health {
            score,
            rating,
            tint,
        }
    }
}

struct Health {
    score: i32,
    rating: &'static str,
    tint: Color32,
}

#[derive(Default)]
struct Act {
    boost: bool,
    goto: Option<Page>,
}

// ── painting kit ───────────────────────────────────────────────────────────

fn card(p: &Painter, rect: Rect, fill: Color32, edge: Color32, radius: f32) {
    p.rect_filled(rect, Rounding::same(radius), fill);
    p.rect_stroke(rect, Rounding::same(radius), Stroke::new(1.0_f32, edge));
}

fn text(p: &Painter, pos: egui::Pos2, value: impl ToString, size: f32, bold: bool, color: Color32) {
    let font = if bold {
        t::bold(size)
    } else {
        FontId::proportional(size)
    };
    p.text(pos, Align2::LEFT_TOP, value.to_string(), font, color);
}

fn text_right(
    p: &Painter,
    pos: egui::Pos2,
    value: impl ToString,
    size: f32,
    bold: bool,
    color: Color32,
) {
    let font = if bold {
        t::bold(size)
    } else {
        FontId::proportional(size)
    };
    p.text(pos, Align2::RIGHT_TOP, value.to_string(), font, color);
}

fn text_center(
    p: &Painter,
    pos: egui::Pos2,
    value: impl ToString,
    size: f32,
    bold: bool,
    color: Color32,
) {
    let font = if bold {
        t::bold(size)
    } else {
        FontId::proportional(size)
    };
    p.text(pos, Align2::CENTER_CENTER, value.to_string(), font, color);
}

/// Ellipsis-trim a single line to the real measured width.
fn fit(p: &Painter, value: &str, size: f32, bold: bool, max_w: f32) -> String {
    if max_w <= 6.0 {
        return String::new();
    }
    let font = if bold {
        t::bold(size)
    } else {
        FontId::proportional(size)
    };
    let full = p.layout_no_wrap(value.to_owned(), font.clone(), Color32::WHITE);
    if full.size().x <= max_w {
        return value.to_owned();
    }
    let chars: Vec<char> = value.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        if p.layout_no_wrap(cand, font.clone(), Color32::WHITE)
            .size()
            .x
            <= max_w
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

fn text_fit(
    p: &Painter,
    pos: egui::Pos2,
    value: &str,
    size: f32,
    bold: bool,
    color: Color32,
    max_w: f32,
) {
    let s = fit(p, value, size, bold, max_w);
    text(p, pos, s, size, bold, color);
}

/// Thin 6 px instrument meter (the SVG's rounded track + solid fill).
fn meter(p: &Painter, rect: Rect, frac: f32, fill: Color32) {
    p.rect_filled(rect, Rounding::same(3.0), t::stroke());
    let mut filled = rect;
    filled.set_width(rect.width() * frac.clamp(0.0, 1.0));
    if filled.width() > 0.5 {
        p.rect_filled(filled, Rounding::same(3.0), fill);
    }
}

fn hit(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash) -> Response {
    ui.interact(rect, ui.id().with(salt), Sense::click())
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Primary,
    Ghost,
    Link,
}

/// FLAT action control. Returns its response so callers can route the click.
fn button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    kind: Btn,
    icon: Option<Icon>,
    salt: impl std::hash::Hash,
) -> Response {
    let resp = hit(ui, rect, salt);
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter_at(rect.expand(1.0));
    match kind {
        Btn::Primary => {
            let fill = t::accent().gamma_multiply(1.0 - 0.08 * (1.0 - hover));
            card(&p, rect, fill, fill, rect.height() * 0.22);
            let ink = t::on_accent();
            let caption = fit(
                &p,
                label,
                12.5,
                true,
                rect.width() - 12.0 - if icon.is_some() { 25.0 } else { 0.0 },
            );
            let g = p.layout_no_wrap(caption, t::bold(12.5), ink);
            let content =
                icon.map_or(0.0, |_| 18.0) + if icon.is_some() { 7.0 } else { 0.0 } + g.size().x;
            let start = rect.center().x - content / 2.0;
            if let Some(ic) = icon {
                icons::paint(
                    &p,
                    Rect::from_center_size(pos2(start + 8.0, rect.center().y), Vec2::splat(14.0)),
                    ic,
                    ink,
                );
                p.galley(
                    pos2(start + 23.0, rect.center().y - g.size().y / 2.0),
                    g,
                    ink,
                );
            } else {
                p.galley(rect.center() - g.size() / 2.0, g, ink);
            }
        }
        Btn::Ghost => {
            let fill = if hover > 0.0 {
                t::card_fill_hi().gamma_multiply(hover)
            } else {
                Color32::TRANSPARENT
            };
            p.rect_filled(rect, Rounding::same(7.0), fill);
            p.rect_stroke(rect, Rounding::same(7.0), Stroke::new(1.0_f32, t::stroke()));
            let ink = t::text();
            let caption = fit(
                &p,
                label,
                12.0,
                false,
                rect.width() - 10.0 - if icon.is_some() { 22.0 } else { 0.0 },
            );
            let g = p.layout_no_wrap(caption, FontId::proportional(12.0), ink);
            let content =
                icon.map_or(0.0, |_| 16.0) + if icon.is_some() { 6.0 } else { 0.0 } + g.size().x;
            let start = rect.center().x - content / 2.0;
            if let Some(ic) = icon {
                icons::paint(
                    &p,
                    Rect::from_center_size(pos2(start + 8.0, rect.center().y), Vec2::splat(13.0)),
                    ic,
                    t::accent(),
                );
                p.galley(
                    pos2(start + 22.0, rect.center().y - g.size().y / 2.0),
                    g,
                    ink,
                );
            } else {
                p.galley(rect.center() - g.size() / 2.0, g, ink);
            }
        }
        Btn::Link => {
            let ink = if hover > 0.0 { t::text() } else { t::accent() };
            if hover > 0.0 {
                p.rect_filled(rect, Rounding::same(5.0), t::accent_soft());
            }
            let caption = fit(&p, label, 11.5, false, rect.width() - 6.0);
            let g = p.layout_no_wrap(caption, FontId::proportional(11.5), ink);
            p.galley(rect.center() - g.size() / 2.0, g, ink);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn load_tint(v: f32) -> Color32 {
    if v < 50.0 {
        t::success()
    } else if v < 80.0 {
        t::warning()
    } else {
        t::danger()
    }
}

fn disk_tint(v: f32) -> Color32 {
    if v > 90.0 {
        t::danger()
    } else if v > 75.0 {
        t::warning()
    } else {
        t::success()
    }
}

fn plural(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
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

// ── shared: live CPU trend for Pulse's 5 / 15-minute windows ───────────────

struct Trend {
    points: VecDeque<f32>,
    last: Option<Instant>,
}

static TREND: Mutex<Option<Trend>> = Mutex::new(None);
static RANGE: AtomicU8 = AtomicU8::new(0);

/// Monitor keeps 60 one-second samples. The telemetry board grows its own
/// longer ring so the 5- and 15-minute selections describe real data collected
/// during this run instead of repeating the one-minute buffer.
fn cpu_trend(seed: &[f32]) -> Vec<f32> {
    let mut guard = match TREND.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if guard.is_none() {
        *guard = Some(Trend {
            points: seed.iter().copied().collect(),
            last: Some(Instant::now()),
        });
    }
    let trend = guard.as_mut().unwrap();
    let due = trend
        .last
        .map_or(true, |at| at.elapsed() >= Duration::from_secs(1));
    if due {
        trend.points.push_back(seed.last().copied().unwrap_or(0.0));
        while trend.points.len() > 900 {
            trend.points.pop_front();
        }
        trend.last = Some(Instant::now());
    }
    trend.points.iter().copied().collect()
}

fn tail(data: &[f32], seconds: usize) -> &[f32] {
    if data.len() > seconds {
        &data[data.len() - seconds..]
    } else {
        data
    }
}

// ── ALLOY ──────────────────────────────────────────────────────────────────

fn alloy(ui: &mut Ui, v: &Vitals, act: &mut Act) {
    let w = ui.available_width().max(320.0);
    let narrow = w < 680.0;
    let hero_h = if narrow { 156.0 } else { 112.0 };
    let metrics_h = 150.0;
    let bottom_h = if narrow { 244.0 + GAP + 258.0 } else { 268.0 };
    let total = hero_h + GAP + metrics_h + GAP + bottom_h;
    let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
    let p = ui.painter_at(area);

    let mut y = area.top();
    alloy_hero(
        ui,
        &p,
        Rect::from_min_size(pos2(area.left(), y), vec2(w, hero_h)),
        v,
        act,
        narrow,
    );
    y += hero_h + GAP;

    let gap = 12.0;
    let cw = (w - gap * 2.0) / 3.0;
    let cards = [
        (
            "ПРОЦЕССОР",
            format!("{:.0}%", v.cpu),
            format!("ср. {:.0}%", avg(&v.cpu_hist, v.cpu)),
            v.cpu / 100.0,
            load_tint(v.cpu),
            if v.cpu >= 80.0 {
                "Высокая нагрузка"
            } else if v.cpu >= 50.0 {
                "Умеренная"
            } else {
                "В норме"
            },
            Page::Processes,
        ),
        (
            "ПАМЯТЬ",
            format!("{:.0}%", v.mem),
            format!(
                "{} из {}",
                t::fmt_bytes(v.mem_used),
                t::fmt_bytes(v.mem_total)
            ),
            v.mem / 100.0,
            t::accent(),
            if v.mem >= 80.0 {
                "Мало свободной"
            } else {
                "В норме"
            },
            Page::Processes,
        ),
        (
            "ДИСК C:",
            format!("{:.0}%", v.disk),
            format!("{} свободно", t::fmt_bytes(v.disk_free)),
            v.disk / 100.0,
            t::accent2(),
            if v.disk >= 85.0 {
                "Почти заполнен"
            } else {
                "Достаточно места"
            },
            Page::Disk,
        ),
    ];
    for (i, (label, value, note, frac, tint, status, page)) in cards.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(area.left() + (cw + gap) * i as f32, y),
            vec2(cw, metrics_h),
        );
        let resp = hit(ui, r, ("alloy-metric", i));
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        card(
            &p,
            r,
            t::card_fill(),
            if hover > 0.0 {
                t::stroke_hi()
            } else {
                t::stroke()
            },
            t::radius(),
        );
        let pad = 18.0;
        text(
            &p,
            pos2(r.left() + pad, r.top() + 16.0),
            *label,
            10.5,
            true,
            t::muted(),
        );
        text(
            &p,
            pos2(r.left() + pad, r.top() + 38.0),
            value,
            38.0,
            true,
            t::text(),
        );
        let bar = Rect::from_min_size(
            pos2(r.left() + pad, r.top() + 96.0),
            vec2((r.width() - pad * 2.0) * 0.46, 6.0),
        );
        meter(&p, bar, *frac, *tint);
        let inner_w = r.width() - pad * 2.0;
        text_fit(
            &p,
            pos2(r.left() + pad, r.top() + 114.0),
            note,
            11.5,
            false,
            t::muted(),
            inner_w,
        );
        text_fit(
            &p,
            pos2(r.left() + pad, r.top() + 131.0),
            status,
            11.0,
            false,
            if *frac >= 0.8 {
                t::danger()
            } else {
                t::muted()
            },
            inner_w,
        );
        if resp.clicked() {
            act.goto = Some(*page);
        }
    }
    y += metrics_h + GAP;

    if narrow {
        let left = Rect::from_min_size(pos2(area.left(), y), vec2(w, 244.0));
        alloy_processes(ui, &p, left, v, act);
        y += 244.0 + GAP;
        let right = Rect::from_min_size(pos2(area.left(), y), vec2(w, 258.0));
        alloy_service(ui, &p, right, v, act);
    } else {
        let left_w = ((w - GAP) * 0.64).round();
        let right_w = w - GAP - left_w;
        let left = Rect::from_min_size(pos2(area.left(), y), vec2(left_w, bottom_h));
        alloy_processes(ui, &p, left, v, act);
        let right =
            Rect::from_min_size(pos2(area.left() + left_w + GAP, y), vec2(right_w, bottom_h));
        alloy_service(ui, &p, right, v, act);
    }
}

fn alloy_hero(ui: &mut Ui, p: &Painter, r: Rect, v: &Vitals, act: &mut Act, narrow: bool) {
    card(p, r, ALLOY_BANNER, ALLOY_BANNER_EDGE, 14.0);
    let (headline, detail, tint) = if v.cpu >= 80.0 {
        (
            "Процессор загружен",
            format!(
                "{:.0}% сейчас. {}. Открой список процессов, не закрывая их.",
                v.cpu,
                if v.mem >= 80.0 {
                    "Память тоже под давлением"
                } else {
                    "Оперативная память в норме"
                }
            ),
            t::warning(),
        )
    } else if v.mem >= 85.0 {
        (
            "Память почти заполнена",
            format!(
                "{} из {} занято. Освободите память или закройте лишние процессы.",
                t::fmt_bytes(v.mem_used),
                t::fmt_bytes(v.mem_total)
            ),
            t::warning(),
        )
    } else if v.disk >= 85.0 {
        (
            "Диск почти заполнен",
            format!(
                "Занято {:.0}%, свободно {}. Проверьте крупные файлы.",
                v.disk,
                t::fmt_bytes(v.disk_free)
            ),
            t::warning(),
        )
    } else {
        (
            "Система в порядке",
            format!(
                "Процессор {:.0}%, память {:.0}%, диск {:.0}%. Можно перейти к обслуживанию.",
                v.cpu, v.mem, v.disk
            ),
            t::success(),
        )
    };

    icons::paint(
        p,
        Rect::from_center_size(pos2(r.left() + 31.0, r.top() + 30.0), Vec2::splat(18.0)),
        Icon::Gauge,
        t::accent(),
    );
    text(
        p,
        pos2(r.left() + 50.0, r.top() + 18.0),
        headline,
        21.0,
        true,
        t::text(),
    );

    let bw = if narrow { 200.0 } else { 238.0 };
    let press_w = 132.0;
    let by = if narrow {
        r.bottom() - 50.0
    } else {
        r.top() + 38.0
    };
    let boost_x = if narrow {
        r.left() + 20.0
    } else {
        r.right() - 20.0 - bw - 8.0 - press_w
    };
    let bw_rect = Rect::from_min_size(pos2(boost_x, by), vec2(press_w, 36.0));
    let boost_label = if v.boosting {
        "Оптимизирую…"
    } else {
        "Ускорить RAM"
    };
    let boost = button(
        ui,
        bw_rect,
        boost_label,
        Btn::Ghost,
        Some(Icon::Bolt),
        "alloy-boost",
    );
    let primary_x = if narrow {
        bw_rect.right() + 10.0
    } else {
        r.right() - 20.0 - bw
    };
    let primary = button(
        ui,
        Rect::from_min_size(
            pos2(primary_x, by),
            vec2(bw.min(r.right() - 20.0 - primary_x), 36.0),
        ),
        "Посмотреть процессы →",
        Btn::Primary,
        None,
        "alloy-processes",
    );
    if boost.clicked() && !v.boosting {
        act.boost = true;
    }
    if primary.clicked() {
        act.goto = Some(Page::Processes);
    }

    let detail_w = if narrow {
        r.width() - 44.0
    } else {
        bw_rect.left() - r.left() - 34.0
    };
    text_fit(
        p,
        pos2(
            r.left() + 22.0,
            if narrow {
                r.top() + 52.0
            } else {
                r.top() + 58.0
            },
        ),
        &detail,
        13.5,
        false,
        t::muted(),
        detail_w,
    );
    let _ = tint;
}

fn alloy_processes(ui: &mut Ui, p: &Painter, r: Rect, v: &Vitals, act: &mut Act) {
    card(p, r, t::card_fill(), t::stroke(), t::radius());
    text(
        p,
        pos2(r.left() + 20.0, r.top() + 14.0),
        "Что сейчас грузит ПК",
        18.0,
        true,
        t::text(),
    );
    text(
        p,
        pos2(r.left() + 20.0, r.top() + 40.0),
        format!("Топ процессов по CPU · {} всего", v.process_count),
        11.5,
        false,
        t::muted(),
    );
    let all = Rect::from_min_size(pos2(r.right() - 150.0, r.top() + 12.0), vec2(132.0, 24.0));
    if button(ui, all, "Все процессы →", Btn::Link, None, "alloy-all").clicked() {
        act.goto = Some(Page::Processes);
    }

    let row_h = 48.0;
    let mut ry = r.top() + 62.0;
    if v.procs.is_empty() {
        text(
            p,
            pos2(r.left() + 20.0, ry + 8.0),
            "Собираю данные о процессах…",
            12.0,
            false,
            t::muted(),
        );
        return;
    }
    for (i, proc) in v.procs.iter().take(3).enumerate() {
        let row = Rect::from_min_size(pos2(r.left(), ry), vec2(r.width(), row_h));
        let resp = hit(ui, row, ("alloy-proc", i));
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        if i > 0 {
            p.line_segment(
                [row.left_top(), row.right_top()],
                Stroke::new(1.0_f32, t::stroke()),
            );
        }
        if hover > 0.0 {
            p.rect_filled(
                row.shrink2(vec2(8.0, 2.0)),
                Rounding::same(6.0),
                t::card_fill_hi(),
            );
        }
        text_fit(
            p,
            pos2(row.left() + 20.0, row.top() + 8.0),
            &proc.name,
            13.5,
            false,
            t::text(),
            row.width() - 120.0,
        );
        text_right(
            p,
            pos2(row.right() - 20.0, row.top() + 7.0),
            format!("{:.0}%", proc.cpu),
            13.0,
            true,
            load_tint(proc.cpu),
        );
        text(
            p,
            pos2(row.left() + 20.0, row.top() + 27.0),
            t::fmt_bytes(proc.mem),
            10.5,
            false,
            t::muted(),
        );
        let bar = Rect::from_min_size(
            pos2(row.left() + 20.0, row.bottom() - 8.0),
            vec2(row.width() - 110.0, 3.0),
        );
        p.rect_filled(bar, Rounding::same(1.5), t::stroke());
        let mut fill = bar;
        fill.set_width(bar.width() * (proc.cpu / 100.0).clamp(0.01, 1.0));
        p.rect_filled(fill, Rounding::same(1.5), load_tint(proc.cpu));
        if resp.clicked() {
            act.goto = Some(Page::Processes);
        }
        ry += row_h;
    }
}

fn alloy_service(ui: &mut Ui, p: &Painter, r: Rect, v: &Vitals, act: &mut Act) {
    card(p, r, t::card_fill(), t::stroke(), t::radius());
    text(
        p,
        pos2(r.left() + 18.0, r.top() + 14.0),
        "Обслуживание",
        18.0,
        true,
        t::text(),
    );
    text(
        p,
        pos2(r.left() + 18.0, r.top() + 40.0),
        "Сначала предварительный просмотр.",
        11.0,
        false,
        t::muted(),
    );

    let rows: [(&str, Icon, Page, &str, bool); 4] = [
        (
            "Проверить временные файлы",
            Icon::Sparkles,
            Page::Cleanup,
            "alloy-clean",
            false,
        ),
        (
            "Найти крупные файлы",
            Icon::Folder,
            Page::Files,
            "alloy-files",
            false,
        ),
        (
            "Открыть автозагрузку",
            Icon::Bolt,
            Page::Startup,
            "alloy-startup",
            false,
        ),
        (
            "Ускорить RAM",
            Icon::Bolt,
            Page::Dashboard,
            "alloy-ram",
            true,
        ),
    ];
    let row_h = 40.0;
    let step = 48.0;
    let mut ry = r.top() + 62.0;
    for (label, icon, page, salt, is_boost) in rows {
        let row = Rect::from_min_size(pos2(r.left() + 14.0, ry), vec2(r.width() - 28.0, row_h));
        let resp = hit(ui, row, salt);
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        p.rect_filled(
            row,
            Rounding::same(7.0),
            if hover > 0.0 {
                t::card_fill_hi()
            } else {
                t::sunken()
            },
        );
        p.rect_stroke(row, Rounding::same(7.0), Stroke::new(1.0_f32, t::stroke()));
        icons::paint(
            p,
            Rect::from_center_size(pos2(row.left() + 18.0, row.center().y), Vec2::splat(14.0)),
            icon,
            t::accent(),
        );
        text_fit(
            p,
            pos2(row.left() + 34.0, row.center().y - 7.0),
            label,
            12.0,
            if is_boost { true } else { false },
            t::text(),
            row.width() - 62.0,
        );
        text_right(
            p,
            pos2(row.right() - 12.0, row.center().y - 7.0),
            "→",
            12.0,
            false,
            t::accent(),
        );
        if resp.clicked() {
            if is_boost {
                act.boost = true;
            } else {
                act.goto = Some(page);
            }
        }
        ry += step;
    }
    let _ = v;
}

// ── EMBER ──────────────────────────────────────────────────────────────────

fn ember(ui: &mut Ui, v: &Vitals, act: &mut Act) {
    let w = ui.available_width().max(320.0);
    let narrow = w < 680.0;
    let hero_h = if narrow { 156.0 } else { 112.0 };
    let section_h = 30.0;
    let cards_h = if narrow {
        3.0 * 92.0 + 2.0 * 10.0
    } else {
        196.0
    };
    let bottom_h = if narrow { 208.0 + GAP + 200.0 } else { 208.0 };
    let total = hero_h + GAP + section_h + cards_h + GAP + bottom_h;
    let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
    let p = ui.painter_at(area);
    let health = v.health();

    let mut y = area.top();
    ember_hero(
        ui,
        &p,
        Rect::from_min_size(pos2(area.left(), y), vec2(w, hero_h)),
        v,
        &health,
        act,
        narrow,
    );
    y += hero_h + GAP;

    let section = Rect::from_min_size(pos2(area.left(), y), vec2(w, section_h));
    text(
        &p,
        pos2(section.left() + 2.0, section.top() + 3.0),
        "Обслуживание",
        19.0,
        true,
        t::text(),
    );
    if w >= 640.0 {
        let note = fit(
            &p,
            "НИЧЕГО НЕ МЕНЯЕТСЯ БЕЗ ПОДТВЕРЖДЕНИЯ",
            9.0,
            true,
            w - 220.0,
        );
        text_right(
            &p,
            pos2(section.right(), section.top() + 8.0),
            note,
            9.0,
            true,
            t::muted(),
        );
    }
    y += section_h;

    if narrow {
        let mut cy = y;
        for i in 0..3 {
            let r = Rect::from_min_size(pos2(area.left(), cy), vec2(w, 92.0));
            ember_service_card(ui, &p, r, v, act, i, true);
            cy += 102.0;
        }
    } else {
        let gap = 12.0;
        let cw = (w - gap * 2.0) / 3.0;
        for i in 0..3 {
            let r = Rect::from_min_size(
                pos2(area.left() + (cw + gap) * i as f32, y),
                vec2(cw, cards_h),
            );
            ember_service_card(ui, &p, r, v, act, i, false);
        }
    }
    y += cards_h + GAP;

    if narrow {
        ember_resources(
            ui,
            &p,
            Rect::from_min_size(pos2(area.left(), y), vec2(w, 208.0)),
            v,
            act,
        );
        y += 208.0 + GAP;
        ember_steps(
            ui,
            &p,
            Rect::from_min_size(pos2(area.left(), y), vec2(w, 200.0)),
            &health,
        );
    } else {
        let left_w = ((w - GAP) * 0.65).round();
        let right_w = w - GAP - left_w;
        ember_resources(
            ui,
            &p,
            Rect::from_min_size(pos2(area.left(), y), vec2(left_w, bottom_h)),
            v,
            act,
        );
        ember_steps(
            ui,
            &p,
            Rect::from_min_size(pos2(area.left() + left_w + GAP, y), vec2(right_w, bottom_h)),
            &health,
        );
    }
}

fn ember_hero(
    ui: &mut Ui,
    p: &Painter,
    r: Rect,
    v: &Vitals,
    health: &Health,
    act: &mut Act,
    narrow: bool,
) {
    card(p, r, EMBER_HEARTH, EMBER_HEARTH_EDGE, 14.0);
    let (headline, detail) = if v.cpu >= 80.0 {
        (
            format!("Почему CPU загружен на {:.0}%?", v.cpu),
            if v.mem >= 80.0 {
                format!(
                    "Память занята на {:.0}%. Перейди к процессам, не закрывая их.",
                    v.mem
                )
            } else {
                "Память в норме. Перейди к списку процессов, не закрывая их.".to_string()
            },
        )
    } else if v.mem >= 85.0 {
        (
            "Память почти заполнена".to_string(),
            format!(
                "{} из {}. Стоит освободить память или закрыть лишнее.",
                t::fmt_bytes(v.mem_used),
                t::fmt_bytes(v.mem_total)
            ),
        )
    } else if v.disk >= 85.0 {
        (
            "Диск C: почти заполнен".to_string(),
            format!(
                "{} свободно. Отсортируй крупные файлы по размеру.",
                t::fmt_bytes(v.disk_free)
            ),
        )
    } else if v.junk > 512 * 1024 * 1024 {
        (
            "Нашёлся мусор к очистке".to_string(),
            format!(
                "{} временных файлов. Покажу категории до удаления.",
                t::fmt_bytes(v.junk)
            ),
        )
    } else {
        (
            "Порядок в системе".to_string(),
            format!(
                "Оценка здоровья {}/100 · {}. Проверь список и подтверди действие.",
                health.score, health.rating
            ),
        )
    };

    text(
        p,
        pos2(r.left() + 22.0, r.top() + 12.0),
        "СЕЙЧАС СТОИТ ПРОВЕРИТЬ",
        10.0,
        true,
        t::accent(),
    );
    let bw = if narrow { 200.0 } else { 214.0 };
    let press_w = 132.0;
    let by = if narrow {
        r.bottom() - 50.0
    } else {
        r.top() + 40.0
    };
    let detail_w = if narrow {
        r.width() - 44.0
    } else {
        r.right() - 20.0 - bw - 8.0 - press_w - (r.left() + 22.0) - 12.0
    };
    text_fit(
        p,
        pos2(r.left() + 22.0, r.top() + 31.0),
        &headline,
        20.0,
        true,
        t::text(),
        detail_w.max(180.0),
    );
    text_fit(
        p,
        pos2(
            r.left() + 22.0,
            if narrow {
                r.top() + 62.0
            } else {
                r.top() + 64.0
            },
        ),
        &detail,
        13.0,
        false,
        t::muted(),
        if narrow { r.width() - 44.0 } else { detail_w },
    );

    let boost_x = if narrow {
        r.left() + 20.0
    } else {
        r.right() - 20.0 - bw - 8.0 - press_w
    };
    let boost = button(
        ui,
        Rect::from_min_size(pos2(boost_x, by), vec2(press_w, 36.0)),
        if v.boosting {
            "Оптимизирую…"
        } else {
            "Ускорить RAM"
        },
        Btn::Ghost,
        Some(Icon::Bolt),
        "ember-boost",
    );
    let primary_x = if narrow {
        boost_x + press_w + 10.0
    } else {
        r.right() - 20.0 - bw
    };
    let primary = button(
        ui,
        Rect::from_min_size(
            pos2(primary_x, by),
            vec2((r.right() - 20.0 - primary_x).max(120.0), 36.0),
        ),
        "Показать процессы",
        Btn::Primary,
        None,
        "ember-processes",
    );
    if boost.clicked() && !v.boosting {
        act.boost = true;
    }
    if primary.clicked() {
        act.goto = Some(Page::Processes);
    }
}

fn ember_service_card(
    ui: &mut Ui,
    p: &Painter,
    r: Rect,
    v: &Vitals,
    act: &mut Act,
    which: usize,
    narrow: bool,
) {
    let resp = hit(ui, r, ("ember-card", which));
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    card(
        p,
        r,
        t::card_fill(),
        if hover > 0.0 {
            t::stroke_hi()
        } else {
            t::stroke()
        },
        t::radius(),
    );

    let (eyebrow, title, hint, action, icon, page, salt) = match which {
        0 => (
            "ОЧИСТКА",
            "Временные файлы".to_string(),
            if v.junk > 0 {
                format!(
                    "{} к очистке. Покажу категории до удаления.",
                    t::fmt_bytes(v.junk)
                )
            } else {
                "Покажи категории и размер перед удалением.".to_string()
            },
            "Проверить",
            Icon::Sparkles,
            Page::Cleanup,
            "ember-clean",
        ),
        1 => (
            "АВТОЗАГРУЗКА",
            "Запуск Windows".to_string(),
            match v.startup_n {
                Some(n) => format!(
                    "{} {} в автозагрузке. Посмотри список.",
                    n,
                    plural(n, "программа", "программы", "программ")
                ),
                None => "Посмотри, какие программы стартуют вместе с ПК.".to_string(),
            },
            "Посмотреть",
            Icon::Bolt,
            Page::Startup,
            "ember-startup",
        ),
        _ => (
            "ДИСК",
            format!("{} свободно", t::fmt_bytes(v.disk_free)),
            "Отсортируй крупные файлы по размеру.".to_string(),
            "Открыть",
            Icon::Disk,
            Page::Disk,
            "ember-disk",
        ),
    };

    let pad = 18.0;
    if narrow {
        text(
            p,
            pos2(r.left() + pad, r.top() + 12.0),
            eyebrow,
            9.5,
            true,
            t::muted(),
        );
        text_fit(
            p,
            pos2(r.left() + pad, r.top() + 29.0),
            &title,
            17.0,
            true,
            t::text(),
            r.width() - pad * 2.0,
        );
        text_fit(
            p,
            pos2(r.left() + pad, r.top() + 52.0),
            &hint,
            10.5,
            false,
            t::muted(),
            r.width() - pad * 2.0 - 170.0,
        );
        let a = Rect::from_min_size(
            pos2(r.right() - pad - 150.0, r.top() + 28.0),
            vec2(150.0, 34.0),
        );
        if button(ui, a, action, Btn::Ghost, None, salt).clicked() {
            act.goto = Some(page);
        }
        icons::paint(
            p,
            Rect::from_center_size(pos2(r.right() - 28.0, r.top() + 18.0), Vec2::splat(13.0)),
            icon,
            t::accent(),
        );
    } else {
        text(
            p,
            pos2(r.left() + pad, r.top() + 14.0),
            eyebrow,
            9.5,
            true,
            t::muted(),
        );
        let tile = Rect::from_min_size(
            pos2(r.right() - pad - 32.0, r.top() + 14.0),
            Vec2::splat(32.0),
        );
        p.rect_filled(tile, Rounding::same(8.0), t::accent_soft());
        icons::paint(p, tile.shrink(8.0), icon, t::accent());
        text_fit(
            p,
            pos2(r.left() + pad, r.top() + 38.0),
            &title,
            18.5,
            true,
            t::text(),
            r.width() - pad * 2.0 - 30.0,
        );
        text_fit(
            p,
            pos2(r.left() + pad, r.top() + 66.0),
            &hint,
            10.5,
            false,
            t::muted(),
            r.width() - pad * 2.0,
        );
        let a = Rect::from_min_size(
            pos2(r.left() + pad, r.bottom() - 16.0 - 34.0),
            vec2(142.0, 34.0),
        );
        if button(ui, a, action, Btn::Ghost, None, salt).clicked() {
            act.goto = Some(page);
        }
    }
    if resp.clicked() {
        act.goto = Some(page);
    }
}

fn ember_resources(ui: &mut Ui, p: &Painter, r: Rect, v: &Vitals, act: &mut Act) {
    card(p, r, t::card_fill(), t::stroke(), t::radius());
    text(
        p,
        pos2(r.left() + 18.0, r.top() + 13.0),
        "Ресурсы компьютера",
        18.0,
        true,
        t::text(),
    );
    let files = Rect::from_min_size(pos2(r.right() - 132.0, r.top() + 12.0), vec2(116.0, 24.0));
    if button(ui, files, "Крупные файлы →", Btn::Link, None, "ember-files").clicked()
    {
        act.goto = Some(Page::Files);
    }

    let rows = [
        (
            "Процессор",
            v.cpu,
            format!("{:.0}%", v.cpu),
            if v.cpu >= 80.0 {
                "Высокая нагрузка"
            } else {
                "В норме"
            },
            load_tint(v.cpu),
            Page::Processes,
        ),
        (
            "Память",
            v.mem,
            format!("{:.0}%", v.mem),
            if v.mem >= 80.0 {
                "Мало свободной"
            } else {
                "В норме"
            },
            t::accent2(),
            Page::Processes,
        ),
        (
            "Диск C:",
            v.disk,
            format!("{:.0}%", v.disk),
            if v.disk >= 85.0 {
                "Заполнен"
            } else {
                "Занято"
            },
            t::accent2(),
            Page::Disk,
        ),
    ];
    let mut ry = r.top() + 50.0;
    for (i, (label, frac, value, status, tint, page)) in rows.iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.left(), ry), vec2(r.width(), 46.0));
        let resp = hit(ui, row, ("ember-res", i));
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        if i > 0 {
            p.line_segment(
                [row.left_top(), row.right_top()],
                Stroke::new(1.0_f32, t::stroke()),
            );
        }
        if hover > 0.0 {
            p.rect_filled(
                row.shrink2(vec2(6.0, 1.0)),
                Rounding::same(5.0),
                t::card_fill_hi(),
            );
        }
        text(
            p,
            pos2(row.left() + 18.0, row.center().y - 8.0),
            *label,
            13.0,
            false,
            t::text(),
        );
        let track = Rect::from_min_size(
            pos2(row.left() + row.width() * 0.36, row.center().y - 3.0),
            vec2(row.width() * 0.22, 6.0),
        );
        meter(p, track, *frac / 100.0, *tint);
        text_right(
            p,
            pos2(row.left() + row.width() * 0.72, row.center().y - 9.0),
            value,
            13.0,
            true,
            t::text(),
        );
        text_fit(
            p,
            pos2(row.right() - 18.0, row.center().y - 7.0),
            status,
            10.5,
            false,
            t::muted(),
            row.width() * 0.26,
        );
        if resp.clicked() {
            act.goto = Some(*page);
        }
        ry += 46.0;
    }
}

fn ember_steps(ui: &mut Ui, p: &Painter, r: Rect, health: &Health) {
    card(p, r, t::card_fill(), t::stroke(), t::radius());
    text(
        p,
        pos2(r.left() + 18.0, r.top() + 13.0),
        "Перед изменениями",
        18.0,
        true,
        t::text(),
    );
    let steps = [
        "Посмотри список объектов.",
        "Сними галочки с ненужных файлов.",
        "Подтверди выбранное действие.",
    ];
    for (i, step) in steps.iter().enumerate() {
        text(
            p,
            pos2(r.left() + 18.0, r.top() + 46.0 + i as f32 * 28.0),
            format!("{}.", i + 1),
            12.5,
            true,
            t::accent(),
        );
        text_fit(
            p,
            pos2(r.left() + 36.0, r.top() + 46.0 + i as f32 * 28.0),
            step,
            12.0,
            false,
            t::muted(),
            r.width() - 58.0,
        );
    }
    let banner = Rect::from_min_size(
        pos2(r.left() + 18.0, r.bottom() - 16.0 - 28.0),
        vec2((r.width() - 36.0).min(190.0), 28.0),
    );
    p.rect_filled(banner, Rounding::same(14.0), t::accent_soft());
    let label = fit(
        p,
        &format!("ТЫ РЕШАЕШЬ, ЧТО МЕНЯТЬ · {}", health.score),
        9.5,
        true,
        banner.width() - 20.0,
    );
    text_center(p, banner.center(), label, 9.5, true, t::accent());
    let _ = ui;
}

// ── PULSE ──────────────────────────────────────────────────────────────────

fn pulse(ui: &mut Ui, v: &Vitals, act: &mut Act) {
    let w = ui.available_width().max(320.0);
    let narrow = w < 680.0;
    let metrics_h = 112.0;
    let chart_h = 244.0;
    let table_h = if narrow { 254.0 } else { 224.0 };
    let total = metrics_h + GAP + chart_h + GAP + table_h;
    let (area, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
    let p = ui.painter_at(area);
    let trend = cpu_trend(&v.cpu_hist);

    let mut y = area.top();
    let gap = 12.0;
    let cw = (w - gap * 2.0) / 3.0;
    let cards = [
        (
            "CPU",
            format!("{:.0}%", v.cpu),
            format!("Средняя за 60 с: {:.0}%", avg(&v.cpu_hist, v.cpu)),
            v.cpu / 100.0,
            if v.cpu >= 80.0 {
                t::warning()
            } else {
                t::accent()
            },
            Page::Processes,
        ),
        (
            "RAM",
            format!("{:.0}%", v.mem),
            format!(
                "{} из {}",
                t::fmt_bytes(v.mem_used),
                t::fmt_bytes(v.mem_total)
            ),
            v.mem / 100.0,
            t::accent(),
            Page::Processes,
        ),
        (
            "ДИСК C:",
            format!("{:.0}%", v.disk),
            format!("{} свободно", t::fmt_bytes(v.disk_free)),
            v.disk / 100.0,
            t::accent2(),
            Page::Disk,
        ),
    ];
    for (i, (label, value, note, frac, tint, page)) in cards.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(area.left() + (cw + gap) * i as f32, y),
            vec2(cw, metrics_h),
        );
        let resp = hit(ui, r, ("pulse-metric", i));
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        card(
            &p,
            r,
            t::card_fill(),
            if hover > 0.0 {
                t::stroke_hi()
            } else {
                t::stroke()
            },
            t::radius(),
        );
        text(
            &p,
            pos2(r.left() + 18.0, r.top() + 13.0),
            *label,
            10.5,
            true,
            t::muted(),
        );
        text(
            &p,
            pos2(r.left() + 18.0, r.top() + 30.0),
            value,
            34.0,
            true,
            *tint,
        );
        let bar = Rect::from_min_size(
            pos2(r.left() + r.width() * 0.46, r.top() + 57.0),
            vec2(r.width() * 0.46, 6.0),
        );
        meter(&p, bar, *frac, *tint);
        text_fit(
            &p,
            pos2(r.left() + 18.0, r.top() + 82.0),
            note,
            10.5,
            false,
            t::muted(),
            r.width() - 36.0,
        );
        if resp.clicked() {
            act.goto = Some(*page);
        }
    }
    y += metrics_h + GAP;

    pulse_chart(
        ui,
        &p,
        Rect::from_min_size(pos2(area.left(), y), vec2(w, chart_h)),
        v,
        &trend,
        narrow,
    );
    y += chart_h + GAP;
    pulse_table(
        ui,
        &p,
        Rect::from_min_size(pos2(area.left(), y), vec2(w, table_h)),
        v,
        act,
        narrow,
    );
}

fn pulse_chart(ui: &mut Ui, p: &Painter, r: Rect, v: &Vitals, trend: &[f32], narrow: bool) {
    card(p, r, t::card_fill(), t::stroke(), t::radius());
    text(
        p,
        pos2(r.left() + 20.0, r.top() + 11.0),
        "Процессор",
        18.0,
        true,
        t::text(),
    );
    text_fit(
        p,
        pos2(r.left() + 20.0, r.top() + 37.0),
        "Загрузка всего CPU · история этого запуска",
        11.0,
        false,
        t::muted(),
        r.width() - 320.0,
    );

    let ranges = [("60 с", 60usize), ("5 мин", 300), ("15 мин", 900)];
    let selected = RANGE.load(Ordering::Relaxed) as usize;
    let tab_w = if narrow { 54.0 } else { 64.0 };
    let tab_h = 26.0;
    let mut x = r.right() - 20.0 - (tab_w * 3.0 + 8.0);
    for (i, (label, _)) in ranges.iter().enumerate() {
        let tab = Rect::from_min_size(pos2(x, r.top() + 12.0), vec2(tab_w, tab_h));
        let resp = hit(ui, tab, ("pulse-range", i));
        let active = selected == i;
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        p.rect_filled(
            tab,
            Rounding::same(14.0),
            if active {
                t::accent_soft()
            } else if hover > 0.0 {
                t::card_fill_hi()
            } else {
                t::bg()
            },
        );
        text_center(
            p,
            tab.center(),
            *label,
            10.5,
            active,
            if active { t::accent() } else { t::muted() },
        );
        if resp.clicked() {
            RANGE.store(i as u8, Ordering::Relaxed);
        }
        x += tab_w + 4.0;
    }
    text_right(
        p,
        pos2(r.right() - 20.0, r.top() + 43.0),
        "ОБНОВЛЕНИЕ • 1 С",
        9.5,
        true,
        t::accent(),
    );

    let secs = ranges[selected].1;
    let series = tail(trend, secs);
    let plot = Rect::from_min_max(
        pos2(r.left() + 64.0, r.top() + 74.0),
        pos2(r.right() - 18.0, r.bottom() - 30.0),
    );
    // 0 / 25 / 50 / 75 / 100 % rules, exactly the instrument grid.
    for (i, pct) in [100.0f32, 75.0, 50.0, 25.0, 0.0].iter().enumerate() {
        let gy = plot.top() + plot.height() * i as f32 / 4.0;
        p.line_segment(
            [pos2(plot.left(), gy), pos2(plot.right(), gy)],
            Stroke::new(1.0_f32, t::stroke()),
        );
        text_right(
            p,
            pos2(plot.left() - 10.0, gy - 7.0),
            format!("{pct:.0}%"),
            10.0,
            false,
            t::muted(),
        );
    }
    let tint = if v.cpu >= 80.0 {
        t::warning()
    } else {
        t::accent()
    };
    if series.len() >= 2 {
        let n = series.len();
        let pts: Vec<egui::Pos2> = series
            .iter()
            .enumerate()
            .map(|(i, val)| {
                pos2(
                    plot.left() + plot.width() * i as f32 / (n - 1) as f32,
                    plot.bottom() - plot.height() * (val.clamp(0.0, 100.0) / 100.0),
                )
            })
            .collect();
        let mut area = pts.clone();
        area.push(plot.right_bottom());
        area.push(plot.left_bottom());
        p.add(Shape::convex_polygon(
            area,
            tint.gamma_multiply(0.11),
            Stroke::NONE,
        ));
        p.add(Shape::line(pts.clone(), Stroke::new(2.2_f32, tint)));
        if let Some(last) = pts.last() {
            p.circle_filled(*last, 3.2, tint);
            p.circle_stroke(*last, 5.5, Stroke::new(1.0_f32, tint.gamma_multiply(0.35)));
        }
    } else {
        text_center(
            p,
            plot.center(),
            "Собираю историю…",
            11.0,
            false,
            t::muted(),
        );
    }
    text(
        p,
        pos2(plot.left(), plot.bottom() + 8.0),
        format!("−{secs} с"),
        10.0,
        false,
        t::muted(),
    );
    text_right(
        p,
        pos2(plot.right(), plot.bottom() + 8.0),
        "Сейчас",
        10.0,
        false,
        t::muted(),
    );
}

fn pulse_table(ui: &mut Ui, p: &Painter, r: Rect, v: &Vitals, act: &mut Act, narrow: bool) {
    card(p, r, t::card_fill(), t::stroke(), t::radius());
    text(
        p,
        pos2(r.left() + 18.0, r.top() + 12.0),
        "Процессы",
        18.0,
        true,
        t::text(),
    );
    text_right(
        p,
        pos2(r.right() - 18.0, r.top() + 16.0),
        "CPU % от всей системы",
        10.5,
        false,
        t::muted(),
    );

    let hdr_y = r.top() + 46.0;
    let col_mem = r.left() + r.width() * 0.38;
    let col_bar = r.left() + r.width() * 0.55;
    text(
        p,
        pos2(r.left() + 18.0, hdr_y),
        "ПРОЦЕСС",
        9.5,
        true,
        t::muted(),
    );
    text(p, pos2(col_mem, hdr_y), "ПАМЯТЬ", 9.5, true, t::muted());
    text(
        p,
        pos2(col_bar, hdr_y),
        "ВКЛАД В CPU",
        9.5,
        true,
        t::muted(),
    );
    text_right(
        p,
        pos2(r.right() - 18.0, hdr_y),
        "CPU",
        9.5,
        true,
        t::muted(),
    );
    p.line_segment(
        [
            pos2(r.left() + 18.0, hdr_y + 20.0),
            pos2(r.right() - 18.0, hdr_y + 20.0),
        ],
        Stroke::new(1.0_f32, t::stroke()),
    );

    let row_h = 38.0;
    let mut ry = hdr_y + 22.0;
    if v.procs.is_empty() {
        text(
            p,
            pos2(r.left() + 18.0, ry + 8.0),
            "Собираю данные о процессах…",
            12.0,
            false,
            t::muted(),
        );
    }
    for (i, proc) in v.procs.iter().take(3).enumerate() {
        let row = Rect::from_min_size(pos2(r.left(), ry), vec2(r.width(), row_h));
        let resp = hit(ui, row, ("pulse-proc", i));
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        if hover > 0.0 {
            p.rect_filled(
                row.shrink2(vec2(10.0, 1.0)),
                Rounding::same(5.0),
                t::card_fill_hi(),
            );
        }
        text_fit(
            p,
            pos2(row.left() + 18.0, row.center().y - 8.0),
            &proc.name,
            13.0,
            false,
            t::text(),
            col_mem - row.left() - 26.0,
        );
        text(
            p,
            pos2(col_mem, row.center().y - 7.0),
            t::fmt_bytes(proc.mem),
            11.5,
            false,
            t::muted(),
        );
        let bar_w = (r.right() - 18.0 - col_bar - (if narrow { 60.0 } else { 80.0 })).max(40.0);
        let bar = Rect::from_min_size(pos2(col_bar, row.center().y - 3.0), vec2(bar_w, 6.0));
        meter(
            p,
            bar,
            proc.cpu / 100.0,
            if proc.cpu >= 25.0 {
                t::warning()
            } else {
                t::accent()
            },
        );
        text_right(
            p,
            pos2(row.right() - 18.0, row.center().y - 8.0),
            format!("{:.0}%", proc.cpu),
            12.5,
            true,
            t::text(),
        );
        if resp.clicked() {
            act.goto = Some(Page::Processes);
        }
        ry += row_h;
    }

    let link_y = if narrow {
        r.bottom() - 58.0
    } else {
        r.bottom() - 32.0
    };
    p.line_segment(
        [
            pos2(r.left() + 18.0, link_y - 6.0),
            pos2(r.right() - 18.0, link_y - 6.0),
        ],
        Stroke::new(1.0_f32, t::stroke()),
    );
    let mut fx = r.left() + 18.0;
    for (label, page, salt) in [
        ("Очистка", Page::Cleanup, "pulse-clean"),
        ("Крупные файлы", Page::Files, "pulse-files"),
        ("Автозагрузка", Page::Startup, "pulse-startup"),
    ] {
        let br = Rect::from_min_size(
            pos2(fx, link_y),
            vec2(if label.len() > 11 { 100.0 } else { 72.0 }, 24.0),
        );
        if button(ui, br, label, Btn::Link, None, salt).clicked() {
            act.goto = Some(page);
        }
        fx = br.right() + 4.0;
    }
    let action_y = if narrow { r.bottom() - 30.0 } else { link_y };
    let all = Rect::from_min_size(pos2(r.right() - 122.0, action_y), vec2(104.0, 24.0));
    if button(ui, all, "Все процессы →", Btn::Link, None, "pulse-all").clicked() {
        act.goto = Some(Page::Processes);
    }
    let boost = Rect::from_min_size(pos2(all.left() - 118.0, action_y - 2.0), vec2(112.0, 28.0));
    if button(
        ui,
        boost,
        if v.boosting {
            "Оптимизирую…"
        } else {
            "Ускорить RAM"
        },
        Btn::Ghost,
        Some(Icon::Bolt),
        "pulse-boost",
    )
    .clicked()
        && !v.boosting
    {
        act.boost = true;
    }
}

fn avg(data: &[f32], fallback: f32) -> f32 {
    if data.is_empty() {
        fallback
    } else {
        data.iter().sum::<f32>() / data.len() as f32
    }
}

// ── entry point ────────────────────────────────────────────────────────────

impl TuneForgeApp {
    /// Render the live board for the active SVG-authored design.
    ///
    /// Called by `central()` for `Page::Dashboard` when `theme::is_design()`.
    /// Returning actions are applied after the immutable snapshot is dropped.
    pub(super) fn svg_dashboard(&mut self, ui: &mut egui::Ui) {
        let vitals = Vitals::gather(self);
        let mut act = Act::default();
        match t::theme_id() {
            t::ThemeId::Alloy => alloy(ui, &vitals, &mut act),
            t::ThemeId::Pulse => pulse(ui, &vitals, &mut act),
            t::ThemeId::Ember => ember(ui, &vitals, &mut act),
            _ => alloy(ui, &vitals, &mut act),
        }
        if act.boost {
            self.boost_ram();
        }
        if let Some(page) = act.goto {
            self.page = page;
        }
    }
}

// ── tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn deterministic_app(theme: t::ThemeId) -> (egui::Context, TuneForgeApp) {
        let ctx = egui::Context::default();
        let mut app = TuneForgeApp::with_settings(&ctx, Settings { theme });
        app.monitor.cpu = 84.0;
        app.monitor.mem_used = 13_421_772_800;
        app.monitor.mem_total = 34_000_000_000;
        app.monitor.disk_total = 500_000_000_000;
        app.monitor.disk_free = 57_200_000_000;
        app.monitor.cpu_hist = (0..60)
            .map(|i| 62.0 + ((i as f32) * 0.31).sin() * 16.0 + i as f32 * 0.18)
            .collect();
        app.monitor.mem_hist = (0..60).map(|_| 39.0).collect();
        app.monitor.process_count = 142;
        (ctx, app)
    }

    fn render(app: &mut TuneForgeApp, ctx: &egui::Context, size: Vec2) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.svg_dashboard(ui);
                });
            },
        )
    }

    fn texts(frame: &egui::FullOutput) -> Vec<String> {
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_design_renders_live_metrics_and_real_actions_at_min_and_wide_sizes() {
        let _lock = t::test_lock();
        for theme in [t::ThemeId::Alloy, t::ThemeId::Pulse, t::ThemeId::Ember] {
            let (ctx, mut app) = deterministic_app(theme);
            for size in [
                Vec2::new(760.0, 620.0),
                Vec2::new(1040.0, 700.0),
                Vec2::new(1440.0, 900.0),
            ] {
                let frame = render(&mut app, &ctx, size);
                let all = texts(&frame);
                let has = |needle: &str| all.iter().any(|s| s.contains(needle));
                // Live readings from the deterministic monitor.
                assert!(has("84%"), "{theme:?} {size:?} lost CPU: {all:?}");
                assert!(has("39%"), "{theme:?} {size:?} lost memory: {all:?}");
                // Every board keeps the same action set.
                assert!(has("Ускорить RAM"), "{theme:?} {size:?} lost RAM action");
                assert!(
                    has("Все процессы →") || has("Показать процессы"),
                    "{theme:?} {size:?} lost process action"
                );
                assert!(
                    has("Крупные файлы") || has("крупные файлы"),
                    "{theme:?} {size:?} lost files action"
                );
                match theme {
                    t::ThemeId::Alloy => {
                        assert!(has("Посмотреть процессы →"), "alloy CTA");
                        assert!(has("Проверить временные файлы"), "alloy cleanup");
                        assert!(has("Открыть автозагрузку"), "alloy startup");
                    }
                    t::ThemeId::Pulse => {
                        assert!(has("Очистка"), "pulse cleanup");
                        assert!(has("Автозагрузка"), "pulse startup");
                        assert!(has("60 с"), "pulse range control");
                        assert!(has("ВКЛАД В CPU"), "pulse table header");
                    }
                    t::ThemeId::Ember => {
                        assert!(has("Показать процессы"), "ember CTA");
                        assert!(has("Проверить"), "ember cleanup");
                        assert!(has("Посмотреть"), "ember startup");
                        assert!(has("Перед изменениями"), "ember checklist");
                    }
                    _ => unreachable!(),
                }
                // Nothing may spill sideways at the narrowest board.
                for s in &frame.shapes {
                    if let egui::Shape::Text(t) = &s.shape {
                        assert!(
                            t.pos.x >= -1.0 && t.pos.x + t.galley.size().x <= size.x + 1.0,
                            "{theme:?} {size:?} text {:?} overflows to x={}",
                            t.galley.job.text,
                            t.pos.x + t.galley.size().x
                        );
                    }
                }
                assert!(
                    !ctx.tessellate(frame.shapes, frame.pixels_per_point)
                        .is_empty(),
                    "{theme:?} {size:?} produced no geometry"
                );
            }
        }
        t::set_theme(t::ThemeId::default());
    }

    #[test]
    fn time_windows_take_the_tail_of_the_live_trend() {
        let data: Vec<f32> = (0..120).map(|i| i as f32).collect();
        assert_eq!(tail(&data, 60), &data[60..]);
        assert_eq!(tail(&data, 300), &data[..]);
        assert_eq!(tail(&data[0..1], 60).len(), 1);
        assert!(tail(&[], 60).is_empty());
    }

    #[test]
    fn health_score_reacts_to_real_pressure() {
        let v = Vitals {
            cpu: 10.0,
            mem: 40.0,
            disk: 40.0,
            mem_used: 4,
            mem_total: 10,
            disk_free: 100,
            disk_total: 200,
            cpu_hist: vec![],
            mem_hist: vec![],
            procs: vec![],
            process_count: 0,
            junk: 0,
            startup_n: Some(3),
            boosting: false,
        };
        assert_eq!(v.health().score, 100);
        let heavy = Vitals {
            disk: 92.0,
            mem: 90.0,
            junk: 4 * 1024 * 1024 * 1024,
            startup_n: Some(30),
            ..v
        };
        assert!(heavy.health().score <= 55);
        assert_eq!(heavy.health().rating, "Требует внимания");
    }
}
