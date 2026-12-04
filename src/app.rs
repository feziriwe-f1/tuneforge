//! TuneForge app shell: pages, state machines, thread orchestration.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::bigfiles::{self, BigFile, DupGroup};
use crate::cleaner::{self, Category, CleanReport, ScanResult};
use crate::startup::{self, StartupEntry};
use crate::sys::{self, Monitor};
use crate::theme as t;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, RichText, Rounding, ScrollArea, Sense, Stroke,
    Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Dashboard,
    Cleanup,
    Files,
    Startup,
    Processes,
    About,
}

impl Page {
    fn icon(self) -> &'static str {
        match self {
            Page::Dashboard => "◉",
            Page::Cleanup => "✦",
            Page::Files => "▤",
            Page::Startup => "⚡",
            Page::Processes => "▦",
            Page::About => "ⓘ",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Page::Dashboard => "Обзор",
            Page::Cleanup => "Очистка",
            Page::Files => "Файлы",
            Page::Startup => "Автозагрузка",
            Page::Processes => "Процессы",
            Page::About => "О программе",
        }
    }
    fn subtitle(self) -> &'static str {
        match self {
            Page::Dashboard => "Состояние системы в реальном времени",
            Page::Cleanup => "Безопасная очистка мусора — всё уходит в Корзину",
            Page::Files => "Крупные файлы и дубликаты на диске",
            Page::Startup => "Программы, стартующие вместе с Windows",
            Page::Processes => "Что нагружает процессор и память",
            Page::About => "TuneForge — открытый проект на Rust",
        }
    }
}

enum CleanMsg {
    Scanned(&'static str, ScanResult),
    ScanDone,
    Cleaned(CleanReport),
}

#[derive(PartialEq, Clone, Copy)]
enum CleanPhase {
    Idle,
    Scanning,
    Ready,
    Cleaning,
}

struct CleanState {
    cats: Vec<Category>,
    results: HashMap<&'static str, ScanResult>,
    selected: HashSet<&'static str>,
    phase: CleanPhase,
    rx: Option<mpsc::Receiver<CleanMsg>>,
    last_report: Option<CleanReport>,
    cancel: Arc<AtomicBool>,
}

enum FilesJob {
    Big,
    Dup,
}

enum FilesMsg {
    Big(Vec<BigFile>),
    Dup(Vec<DupGroup>),
}

struct FilesState {
    min_mb: u64,
    big: Option<Vec<BigFile>>,
    dups: Option<Vec<DupGroup>>,
    job: Option<FilesJob>,
    progress: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<FilesMsg>>,
    confirm_dup: Option<usize>,
    expanded_dup: Option<usize>,
}

struct StartupState {
    entries: Option<Vec<StartupEntry>>,
    msg: Option<String>,
}

#[derive(PartialEq, Clone, Copy)]
enum ProcSort {
    Cpu,
    Mem,
    Name,
}

pub struct TuneForgeApp {
    page: Page,
    monitor: Monitor,
    last_tick: Instant,
    clean: CleanState,
    files: FilesState,
    startup: StartupState,
    proc_filter: String,
    proc_sort: ProcSort,
    proc_desc: bool,
    ram_rx: Option<mpsc::Receiver<String>>,
    toast: Option<(String, Instant, bool)>,
}

impl TuneForgeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        t::install(&cc.egui_ctx);
        let cats = cleaner::categories();
        let selected = cats
            .iter()
            .filter(|c| c.default_on)
            .map(|c| c.id)
            .collect::<HashSet<_>>();
        Self {
            page: Page::Dashboard,
            monitor: Monitor::new(),
            last_tick: Instant::now(),
            clean: CleanState {
                cats,
                results: HashMap::new(),
                selected,
                phase: CleanPhase::Idle,
                rx: None,
                last_report: None,
                cancel: Arc::new(AtomicBool::new(false)),
            },
            files: FilesState {
                min_mb: 200,
                big: None,
                dups: None,
                job: None,
                progress: Arc::new(AtomicU64::new(0)),
                cancel: Arc::new(AtomicBool::new(false)),
                rx: None,
                confirm_dup: None,
                expanded_dup: None,
            },
            startup: StartupState {
                entries: None,
                msg: None,
            },
            proc_filter: String::new(),
            proc_sort: ProcSort::Cpu,
            proc_desc: true,
            ram_rx: None,
            toast: None,
        }
    }

    fn notify(&mut self, msg: impl Into<String>, ok: bool) {
        self.toast = Some((msg.into(), Instant::now(), ok));
    }

    // ---------------- shared UI bits ----------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, Rounding::same(10.0), t::ACCENT);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "TF",
                t::bold(16.0),
                Color32::from_rgb(0x16, 0x0D, 0x05),
            );
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("TuneForge")
                        .font(t::bold(16.5))
                        .color(t::TEXT),
                );
                ui.label(
                    RichText::new("PC Optimizer · Rust")
                        .size(10.0)
                        .color(t::MUTED),
                );
            });
        });
        ui.add_space(22.0);
        ui.label(
            RichText::new("ИНСТРУМЕНТЫ")
                .size(9.5)
                .color(t::FAINT)
                .extra_letter_spacing(1.2),
        );
        ui.add_space(6.0);

        for p in [
            Page::Dashboard,
            Page::Cleanup,
            Page::Files,
            Page::Startup,
            Page::Processes,
        ] {
            if t::nav_item(ui, p.icon(), p.label(), self.page == p).clicked() {
                self.page = p;
            }
        }
        ui.add_space(14.0);
        ui.label(
            RichText::new("ПРИЛОЖЕНИЕ")
                .size(9.5)
                .color(t::FAINT)
                .extra_letter_spacing(1.2),
        );
        ui.add_space(6.0);
        if t::nav_item(
            ui,
            Page::About.icon(),
            Page::About.label(),
            self.page == Page::About,
        )
        .clicked()
        {
            self.page = Page::About;
        }

        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new("v0.1.0 · MIT License")
                    .size(10.0)
                    .color(t::FAINT),
            );
            ui.label(
                RichText::new("Made with Rust + egui")
                    .size(10.0)
                    .color(t::FAINT),
            );
            ui.add_space(10.0);
            t::divider(ui);
            ui.add_space(10.0);
            let boosting = self.ram_rx.is_some();
            let label = if boosting {
                "Оптимизация…"
            } else {
                "⚡  Ускорить RAM"
            };
            let w = ui.available_width();
            let btn = egui::Button::new(RichText::new(label).size(12.5).color(t::TEXT))
                .fill(t::CARD)
                .stroke(Stroke::new(1.0_f32, t::STROKE_HI))
                .rounding(Rounding::same(10.0))
                .min_size(Vec2::new(w, 34.0));
            if ui.add_enabled(!boosting, btn).clicked() {
                self.boost_ram();
            }
        });
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().circle_filled(
            rect.right_top() + Vec2::new(-40.0, 30.0),
            260.0,
            Color32::from_rgba_unmultiplied(0xFF, 0x8A, 0x3D, 7),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(self.page.label())
                        .font(t::bold(23.0))
                        .color(t::TEXT),
                );
                ui.label(
                    RichText::new(self.page.subtitle())
                        .size(12.0)
                        .color(t::MUTED),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let up = self.monitor.uptime();
                let d = up / 86_400;
                let h = (up % 86_400) / 3_600;
                let m = (up % 3_600) / 60;
                t::pill(ui, &format!("UP {d}д {h}ч {m}м"), t::GREEN);
                t::pill(ui, &self.monitor.host_name(), t::BLUE);
            });
        });
        ui.add_space(16.0);

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                match self.page {
                    Page::Dashboard => self.dashboard(ui),
                    Page::Cleanup => self.cleanup_page(ui),
                    Page::Files => self.files_page(ui),
                    Page::Startup => self.startup_page(ui),
                    Page::Processes => self.processes_page(ui),
                    Page::About => self.about_page(ui),
                }
                ui.add_space(24.0);
            });
    }

    // ---------------- dashboard ----------------

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let cpu = self.monitor.cpu;
        let mem = self.monitor.mem_pct();
        let disk = self.monitor.disk_pct();
        let cpu_hist: Vec<f32> = self.monitor.cpu_hist.iter().copied().collect();
        let mem_hist: Vec<f32> = self.monitor.mem_hist.iter().copied().collect();
        let mem_used = self.monitor.mem_used;
        let mem_total = self.monitor.mem_total;
        let disk_total = self.monitor.disk_total;
        let disk_free = self.monitor.disk_free;

        ui.columns(3, |cols| {
            dashboard_gauge(
                &mut cols[0],
                "Процессор",
                cpu,
                &cpu_hist,
                load_color(cpu),
                &format!("{:.0}%", cpu),
            );
            dashboard_gauge(
                &mut cols[1],
                "Память",
                mem,
                &mem_hist,
                t::BLUE,
                &format!("{} / {}", t::fmt_bytes(mem_used), t::fmt_bytes(mem_total)),
            );
            dashboard_gauge(
                &mut cols[2],
                "Диск C:",
                disk,
                &[],
                if disk > 90.0 {
                    t::RED
                } else if disk > 75.0 {
                    t::YELLOW
                } else {
                    t::GREEN
                },
                &format!("{} свободно", t::fmt_bytes(disk_free)),
            );
        });

        ui.add_space(6.0);
        ui.columns(2, |cols| {
            // quick actions
            t::card().show(&mut cols[0], |ui| {
                t::heading(
                    ui,
                    "Быстрые действия",
                    "Один клик — и система дышит свободнее",
                );
                ui.add_space(8.0);

                let boosting = self.ram_rx.is_some();
                let w = ui.available_width();
                let btn = egui::Button::new(
                    RichText::new(if boosting {
                        "Оптимизирую…"
                    } else {
                        "⚡  Оптимизировать память"
                    })
                    .size(13.5)
                    .color(Color32::from_rgb(0x14, 0x0C, 0x05)),
                )
                .fill(t::ACCENT)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(10.0))
                .min_size(Vec2::new(w, 40.0));
                if ui.add_enabled(!boosting, btn).clicked() {
                    self.boost_ram();
                }
                ui.add_space(6.0);
                if t::ghost_button(ui, "✦  Очистить диск от мусора").clicked()
                {
                    self.page = Page::Cleanup;
                }
                ui.add_space(6.0);
                if t::ghost_button(ui, "▤  Найти крупные файлы").clicked() {
                    self.page = Page::Files;
                }
                ui.add_space(6.0);
                if t::ghost_button(ui, "⚡  Проверить автозагрузку").clicked()
                {
                    self.page = Page::Startup;
                }
            });

            // top processes
            let mut procs = self.monitor.processes();
            procs.sort_by(|a, b| {
                b.cpu
                    .partial_cmp(&a.cpu)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            t::card().show(&mut cols[1], |ui| {
                ui.horizontal(|ui| {
                    t::heading(ui, "Нагрузка сейчас", "Топ процессов по CPU");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        t::pill(ui, &format!("{} процессов", procs.len()), t::MUTED);
                    });
                });
                ui.add_space(6.0);
                for p in procs.iter().take(5) {
                    ui.horizontal(|ui| {
                        let name = truncate(&p.name, 26);
                        ui.label(RichText::new(name).size(12.5).color(t::TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{:.1}%", p.cpu))
                                    .size(12.0)
                                    .color(load_color(p.cpu)),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(t::fmt_bytes(p.mem))
                                    .size(11.5)
                                    .color(t::MUTED),
                            );
                        });
                    });
                    let frac = (p.cpu / 100.0).clamp(0.0, 1.0);
                    let (r, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                    ui.painter().rect_filled(r, Rounding::same(2.0), t::STROKE);
                    let mut f = r;
                    f.set_width(r.width() * frac.max(0.02));
                    ui.painter()
                        .rect_filled(f, Rounding::same(2.0), load_color(p.cpu));
                    ui.add_space(2.0);
                }
                ui.add_space(2.0);
                if ui
                    .link(RichText::new("Все процессы →").size(12.0).color(t::BLUE))
                    .clicked()
                {
                    self.page = Page::Processes;
                }
            });
        });

        ui.add_space(6.0);
        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                t::heading(ui, "Система", "");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    t::pill(ui, &self.monitor.os_name(), t::MUTED);
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(self.monitor.cpu_brand())
                        .size(12.5)
                        .color(t::MUTED),
                );
                ui.label(RichText::new("·").size(12.0).color(t::FAINT));
                ui.label(
                    RichText::new(format!(
                        "диск {} из {}",
                        t::fmt_bytes(disk_total - disk_free),
                        t::fmt_bytes(disk_total)
                    ))
                    .size(12.5)
                    .color(t::MUTED),
                );
            });
        });
    }

    // ---------------- cleanup ----------------

    fn start_clean_scan(&mut self) {
        if matches!(
            self.clean.phase,
            CleanPhase::Scanning | CleanPhase::Cleaning
        ) {
            return;
        }
        self.clean.phase = CleanPhase::Scanning;
        self.clean.results.clear();
        self.clean.last_report = None;
        self.clean.cancel.store(false, Ordering::SeqCst);
        let cats = self.clean.cats.clone();
        let cancel = self.clean.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.clean.rx = Some(rx);
        std::thread::spawn(move || {
            for cat in cats.iter() {
                let r = cleaner::scan_category(cat, &cancel);
                let _ = tx.send(CleanMsg::Scanned(cat.id, r));
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
            }
            let _ = tx.send(CleanMsg::ScanDone);
        });
    }

    fn start_clean(&mut self) {
        let ids: Vec<&'static str> = self
            .clean
            .cats
            .iter()
            .filter(|c| self.clean.selected.contains(c.id))
            .map(|c| c.id)
            .collect();
        if ids.is_empty() {
            return;
        }
        self.clean.phase = CleanPhase::Cleaning;
        let cats: Vec<Category> = self
            .clean
            .cats
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect();
        let (tx, rx) = mpsc::channel();
        self.clean.rx = Some(rx);
        std::thread::spawn(move || {
            let mut total = CleanReport::default();
            for cat in cats.iter() {
                let r = cleaner::clean_category(cat);
                total.deleted_files += r.deleted_files;
                total.freed_bytes += r.freed_bytes;
                total.errors += r.errors;
                for e in r.error_sample.into_iter().take(3) {
                    if total.error_sample.len() < 6 {
                        total.error_sample.push(e);
                    }
                }
            }
            let _ = tx.send(CleanMsg::Cleaned(total));
        });
    }

    fn cleanup_page(&mut self, ui: &mut egui::Ui) {
        if self.clean.phase == CleanPhase::Idle {
            self.start_clean_scan();
        }
        let total: u64 = self.clean.results.values().map(|r| r.bytes).sum();
        let selected_bytes: u64 = self
            .clean
            .cats
            .iter()
            .filter(|c| self.clean.selected.contains(c.id))
            .filter_map(|c| self.clean.results.get(c.id))
            .map(|r| r.bytes)
            .sum();
        let scanning = self.clean.phase == CleanPhase::Scanning;
        let cleaning = self.clean.phase == CleanPhase::Cleaning;

        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Можно освободить")
                            .size(11.0)
                            .color(t::MUTED)
                            .extra_letter_spacing(0.6),
                    );
                    ui.label(
                        RichText::new(if scanning {
                            "сканирую…".to_string()
                        } else {
                            t::fmt_bytes(total)
                        })
                        .font(t::bold(30.0))
                        .color(t::ACCENT),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_clean = !scanning && !cleaning && selected_bytes > 0;
                    let label = if cleaning { "Очищаю…" } else { "Очистить выбранное" };
                    let btn = egui::Button::new(
                        RichText::new(label).size(13.5).color(Color32::from_rgb(0x14, 0x0C, 0x05)),
                    )
                    .fill(if can_clean { t::ACCENT } else { t::STROKE_HI })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(10.0))
                    .min_size(Vec2::new(190.0, 40.0));
                    if ui.add_enabled(can_clean, btn).clicked() {
                        self.start_clean();
                    }
                    ui.add_space(6.0);
                    {
                        let can = !scanning && !cleaning;
                        let mut clicked = false;
                        ui.add_enabled_ui(can, |ui| {
                            if t::ghost_button(ui, "↻ Пересканировать").clicked() {
                                clicked = true;
                            }
                        });
                        if clicked {
                            self.start_clean_scan();
                        }
                    }
                    if cleaning || scanning {
                        ui.spinner();
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Файлы перемещаются в Корзину — их можно восстановить. Системные файлы не затрагиваются.",
                )
                .size(11.0)
                .color(t::MUTED),
            );
            if let Some(rep) = &self.clean.last_report {
                ui.add_space(8.0);
                let ok = rep.errors == 0;
                egui::Frame::none()
                    .fill(t::GREEN.gamma_multiply(0.10))
                    .stroke(Stroke::new(1.0_f32, t::GREEN.gamma_multiply(0.35)))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "✓ Освобождено {} · удалено {} файлов{}",
                                t::fmt_bytes(rep.freed_bytes),
                                rep.deleted_files,
                                if ok {
                                    String::new()
                                } else {
                                    format!(" · {} пропущено (заняты)", rep.errors)
                                }
                            ))
                            .size(12.0)
                            .color(t::GREEN),
                        );
                    });
            }
        });

        ui.add_space(6.0);
        let cats = self.clean.cats.clone();
        for chunk in cats.chunks(2) {
            ui.columns(2, |cols| {
                for (i, cat) in chunk.iter().enumerate() {
                    self.clean_category_card(&mut cols[i], cat);
                }
            });
            ui.add_space(2.0);
        }
    }

    fn clean_category_card(&mut self, ui: &mut egui::Ui, cat: &Category) {
        let selected = self.clean.selected.contains(cat.id);
        let scanning = self.clean.phase == CleanPhase::Scanning;
        let res = self.clean.results.get(cat.id).cloned().unwrap_or_default();
        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut on = selected;
                if ui.checkbox(&mut on, "").changed() {
                    if on {
                        self.clean.selected.insert(cat.id);
                    } else {
                        self.clean.selected.remove(cat.id);
                    }
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(cat.title).size(13.5).color(t::TEXT));
                        if cat.requires_admin {
                            t::pill(ui, "ADMIN", t::YELLOW);
                        }
                    });
                    ui.label(RichText::new(cat.desc).size(11.0).color(t::MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(if scanning {
                            "…".to_string()
                        } else {
                            t::fmt_bytes(res.bytes)
                        })
                        .font(t::bold(14.0))
                        .color(if res.bytes > 0 {
                            t::TEXT
                        } else {
                            t::FAINT
                        }),
                    );
                });
            });
        });
    }

    // ---------------- files ----------------

    fn start_files_scan(&mut self, dup: bool) {
        if self.files.job.is_some() {
            return;
        }
        self.files.job = Some(if dup { FilesJob::Dup } else { FilesJob::Big });
        self.files.progress.store(0, Ordering::SeqCst);
        self.files.cancel.store(false, Ordering::SeqCst);

        let roots = vec![dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:/Users"))];
        let min = self.files.min_mb * 1024 * 1024;
        let p2 = self.files.progress.clone();
        let cancel = self.files.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.files.rx = Some(rx);
        std::thread::spawn(move || {
            let prog = |b: u64| {
                p2.store(b, Ordering::Relaxed);
            };
            if dup {
                let res = bigfiles::find_duplicates(&roots, min, &cancel, &prog);
                let _ = tx.send(FilesMsg::Dup(res));
            } else {
                let res = bigfiles::scan_big_files(&roots, min, &cancel, &prog);
                let _ = tx.send(FilesMsg::Big(res));
            }
        });
    }

    fn files_page(&mut self, ui: &mut egui::Ui) {
        let job_active = self.files.job.is_some();
        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Порог размера").size(11.0).color(t::MUTED));
                    ui.add(
                        egui::Slider::new(&mut self.files.min_mb, 50..=2048)
                            .suffix(" МБ")
                            .show_value(true),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn = egui::Button::new(
                        RichText::new("Найти дубликаты").size(13.0).color(t::TEXT),
                    )
                    .fill(t::CARD_HI)
                    .stroke(Stroke::new(1.0_f32, t::STROKE_HI))
                    .rounding(Rounding::same(10.0))
                    .min_size(Vec2::new(160.0, 36.0));
                    if ui.add_enabled(!job_active, btn).clicked() {
                        self.files.dups = None;
                        self.start_files_scan(true);
                    }
                    ui.add_space(6.0);
                    let btn2 = egui::Button::new(
                        RichText::new("Найти крупные файлы")
                            .size(13.0)
                            .color(Color32::from_rgb(0x14, 0x0C, 0x05)),
                    )
                    .fill(t::ACCENT)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(10.0))
                    .min_size(Vec2::new(190.0, 36.0));
                    if ui.add_enabled(!job_active, btn2).clicked() {
                        self.files.big = None;
                        self.start_files_scan(false);
                    }
                });
            });
            if job_active {
                let scanned = self.files.progress.load(Ordering::Relaxed);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(format!("Сканирую диск… {}", t::fmt_bytes(scanned)))
                            .size(11.5)
                            .color(t::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link("Отмена").clicked() {
                            self.files.cancel.store(true, Ordering::SeqCst);
                        }
                    });
                });
            }
        });

        ui.add_space(6.0);
        if let Some(list) = self.files.big.clone() {
            let total: u64 = list.iter().map(|f| f.size).sum();
            t::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    t::heading(
                        ui,
                        &format!("Крупные файлы · {}", list.len()),
                        &format!("Суммарно {}", t::fmt_bytes(total)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link("Скрыть").clicked() {
                            self.files.big = None;
                        }
                    });
                });
                ui.add_space(4.0);
                let mut reveal: Option<PathBuf> = None;
                for f in list.iter().take(60) {
                    ui.horizontal(|ui| {
                        let name = f
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        ui.label(RichText::new(name).size(12.5).color(t::TEXT));
                        ui.label(
                            RichText::new(truncate(
                                &f.path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default(),
                                52,
                            ))
                            .size(10.5)
                            .color(t::FAINT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Показать").size(11.0).color(t::BLUE),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                                )
                                .clicked()
                            {
                                reveal = Some(f.path.clone());
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(t::fmt_bytes(f.size))
                                    .size(12.0)
                                    .color(t::TEXT),
                            );
                        });
                    });
                    ui.add_space(1.0);
                }
                if let Some(p) = reveal {
                    bigfiles::reveal_in_explorer(&p);
                }
            });
            ui.add_space(6.0);
        }

        if let Some(groups) = self.files.dups.clone() {
            let waste: u64 = groups
                .iter()
                .map(|g| g.size * (g.paths.len() as u64 - 1))
                .sum();
            t::card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    t::heading(
                        ui,
                        &format!("Дубликаты · {} групп", groups.len()),
                        &format!("Можно освободить {}", t::fmt_bytes(waste)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link("Скрыть").clicked() {
                            self.files.dups = None;
                        }
                    });
                });
                ui.add_space(4.0);
                let mut delete_group: Option<(usize, Vec<PathBuf>)> = None;
                for (gi, g) in groups.iter().take(40).enumerate() {
                    let expanded = self.files.expanded_dup == Some(gi);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(truncate(
                                        &g.paths[0]
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_default(),
                                        40,
                                    ))
                                    .size(12.5)
                                    .color(t::TEXT),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .on_hover_text(g.paths[0].display().to_string())
                            .clicked()
                        {
                            self.files.expanded_dup = if expanded { None } else { Some(gi) };
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let confirm = self.files.confirm_dup == Some(gi);
                            let label = if confirm {
                                "Точно?"
                            } else {
                                "В корзину"
                            };
                            let btn = egui::Button::new(
                                RichText::new(label).size(11.0).color(if confirm {
                                    t::RED
                                } else {
                                    t::MUTED
                                }),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0_f32, t::STROKE_HI))
                            .rounding(Rounding::same(8.0));
                            if ui.add(btn).clicked() {
                                if confirm {
                                    delete_group = Some((gi, g.paths.clone()));
                                } else {
                                    self.files.confirm_dup = Some(gi);
                                }
                            }
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "×{} · {}",
                                    g.paths.len(),
                                    t::fmt_bytes(g.size)
                                ))
                                .size(11.5)
                                .color(t::MUTED),
                            );
                        });
                    });
                    if expanded {
                        for p in g.paths.iter().take(8) {
                            ui.horizontal(|ui| {
                                ui.add_space(22.0);
                                ui.label(
                                    RichText::new(truncate(&p.display().to_string(), 90))
                                        .size(10.5)
                                        .color(t::FAINT),
                                );
                            });
                        }
                    }
                    if let Some((gi, paths)) = delete_group.take() {
                        let mut ok = 0;
                        let mut err = 0;
                        for p in paths.iter().skip(1) {
                            match trash::delete(p) {
                                Ok(_) => ok += 1,
                                Err(_) => err += 1,
                            }
                        }
                        self.files.confirm_dup = None;
                        if let Some(d) = &mut self.files.dups {
                            d.remove(gi);
                        }
                        self.notify(format!("Удалено копий: {ok}, ошибок: {err}"), err == 0);
                        break;
                    }
                }
            });
        }
    }

    // ---------------- startup ----------------

    fn startup_page(&mut self, ui: &mut egui::Ui) {
        if self.startup.entries.is_none() {
            self.startup.entries = Some(startup::list());
        }
        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                t::heading(
                    ui,
                    "Автозагрузка Windows",
                    "Отключение сохраняет запись — можно включить обратно",
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if t::ghost_button(ui, "↻ Обновить").clicked() {
                        self.startup.entries = Some(startup::list());
                    }
                });
            });
            if let Some(msg) = &self.startup.msg {
                ui.add_space(4.0);
                ui.label(RichText::new(msg).size(11.5).color(t::YELLOW));
            }
            ui.add_space(6.0);
            t::divider(ui);
            let entries = self.startup.entries.take().unwrap_or_default();
            if entries.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Записи автозагрузки не найдены (или нет доступа к реестру).")
                        .size(12.0)
                        .color(t::MUTED),
                );
            }
            let mut action: Option<(String, bool)> = None;
            for e in entries.iter() {
                let mut enabled = e.enabled;
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let toggle =
                        ui.add_enabled(e.can_toggle, egui::Checkbox::without_text(&mut enabled));
                    if toggle.changed() {
                        let res = if enabled {
                            startup::enable(e)
                        } else {
                            startup::disable(e)
                        };
                        match res {
                            Ok(_) => {
                                let verb = if enabled {
                                    "включена"
                                } else {
                                    "отключена"
                                };
                                action =
                                    Some((format!("«{}» {verb} в автозагрузке", e.name), true));
                            }
                            Err(err) => {
                                action = Some((format!("Ошибка: {err}"), false));
                            }
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&e.name).size(13.0).color(t::TEXT));
                        ui.label(
                            RichText::new(truncate(&e.command, 72))
                                .size(10.5)
                                .color(t::FAINT),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        t::pill(
                            ui,
                            &e.location,
                            if e.can_toggle { t::BLUE } else { t::MUTED },
                        );
                    });
                });
                t::divider(ui);
            }
            if let Some((msg, ok)) = action {
                self.notify(msg.clone(), ok);
                self.startup.msg = Some(msg);
                self.startup.entries = Some(startup::list());
            } else {
                self.startup.entries = Some(entries);
            }
        });
    }

    // ---------------- processes ----------------

    fn processes_page(&mut self, ui: &mut egui::Ui) {
        let mut procs = self.monitor.processes();
        if !self.proc_filter.trim().is_empty() {
            let q = self.proc_filter.to_lowercase();
            procs.retain(|p| p.name.to_lowercase().contains(&q));
        }
        match self.proc_sort {
            ProcSort::Cpu => procs.sort_by(|a, b| {
                b.cpu
                    .partial_cmp(&a.cpu)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            ProcSort::Mem => procs.sort_by(|a, b| b.mem.cmp(&a.mem)),
            ProcSort::Name => {
                procs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }
        }
        if !self.proc_desc {
            procs.reverse();
        }

        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.proc_filter)
                        .hint_text("Поиск процесса…")
                        .desired_width(220.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut sort_btn = |ui: &mut egui::Ui, label: &str, s: ProcSort| {
                        let on = self.proc_sort == s;
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).size(11.5).color(if on {
                                    t::ACCENT
                                } else {
                                    t::MUTED
                                }))
                                .fill(if on {
                                    t::ACCENT_SOFT
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if on {
                                    Stroke::new(1.0_f32, t::ACCENT.gamma_multiply(0.4))
                                } else {
                                    Stroke::NONE
                                })
                                .rounding(Rounding::same(8.0)),
                            )
                            .clicked()
                        {
                            self.proc_sort = s;
                        }
                    };
                    sort_btn(ui, "Имя", ProcSort::Name);
                    sort_btn(ui, "Память", ProcSort::Mem);
                    sort_btn(ui, "CPU", ProcSort::Cpu);
                });
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{:<28}", "Процесс"))
                        .size(10.5)
                        .color(t::FAINT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Действие").size(10.5).color(t::FAINT));
                    ui.add_space(60.0);
                    ui.label(RichText::new("Память").size(10.5).color(t::FAINT));
                    ui.add_space(40.0);
                    ui.label(RichText::new("CPU").size(10.5).color(t::FAINT));
                });
            });
            t::divider(ui);

            ScrollArea::vertical()
                .max_height(520.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut kill: Option<u32> = None;
                    for p in procs.iter().take(80) {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&p.name).size(12.0).color(t::TEXT));
                            ui.label(
                                RichText::new(format!("PID {}", p.pid))
                                    .size(10.0)
                                    .color(t::FAINT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Завершить").size(10.5).color(t::RED),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::new(1.0_f32, t::STROKE))
                                        .rounding(Rounding::same(7.0)),
                                    )
                                    .clicked()
                                {
                                    kill = Some(p.pid);
                                }
                                ui.add_space(30.0);
                                ui.label(
                                    RichText::new(t::fmt_bytes(p.mem))
                                        .size(11.5)
                                        .color(t::MUTED),
                                );
                                ui.add_space(46.0);
                                ui.label(
                                    RichText::new(format!("{:.1}%", p.cpu))
                                        .size(11.5)
                                        .color(load_color(p.cpu)),
                                );
                            });
                        });
                        t::divider(ui);
                    }
                    if let Some(pid) = kill {
                        match self.monitor.kill(pid) {
                            Ok(m) => self.notify(m, true),
                            Err(e) => self.notify(e, false),
                        }
                    }
                });
        });
    }

    // ---------------- about ----------------

    fn about_page(&mut self, ui: &mut egui::Ui) {
        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::hover());
                ui.painter().rect_filled(rect, Rounding::same(14.0), t::ACCENT);
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "TF",
                    t::bold(22.0),
                    Color32::from_rgb(0x16, 0x0D, 0x05),
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("TuneForge").font(t::bold(22.0)).color(t::TEXT));
                    ui.label(
                        RichText::new("v0.1.0 · открытый проект · MIT License")
                            .size(11.5)
                            .color(t::MUTED),
                    );
                });
            });
            ui.add_space(12.0);
            ui.label(
                RichText::new(
                    "TuneForge очищает диск от безопасного мусора, находит крупные файлы и дубликаты, \
                     управляет автозагрузкой и освобождает оперативную память. Всё удаляется в Корзину — \
                     вы можете восстановить любой файл.",
                )
                .size(12.5)
                .color(t::MUTED),
            );
            ui.add_space(10.0);
            t::divider(ui);
            ui.add_space(8.0);
            ui.label(
                RichText::new("Сделано на Rust + egui · один бинарник · без телеметрии")
                    .size(12.0)
                    .color(t::TEXT),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if t::primary_button(ui, "Открыть GitHub").clicked() {
                    open_url("https://github.com/feziriwe-f1/tuneforge");
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "⚠ Используйте с осторожностью: очистка временных файлов безопасна, \
                     но проверяйте списки перед удалением.",
                )
                .size(11.0)
                .color(t::YELLOW),
            );
        });
    }

    // ---------------- threads / notifications ----------------

    fn boost_ram(&mut self) {
        if self.ram_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (n, freed) = sys::trim_ram();
            let _ = tx.send(format!(
                "Память оптимизирована: обрезано у {n} процессов, освобождено ~{}",
                t::fmt_bytes(freed)
            ));
        });
        self.ram_rx = Some(rx);
    }

    fn poll(&mut self) {
        // cleanup channel
        let mut msgs = Vec::new();
        if let Some(rx) = &self.clean.rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                CleanMsg::Scanned(id, r) => {
                    self.clean.results.insert(id, r);
                }
                CleanMsg::ScanDone => {
                    if self.clean.phase == CleanPhase::Scanning {
                        self.clean.phase = CleanPhase::Ready;
                    }
                }
                CleanMsg::Cleaned(rep) => {
                    self.clean.last_report = Some(rep);
                    self.clean.phase = CleanPhase::Ready;
                    self.clean.rx = None;
                    self.start_clean_scan();
                }
            }
        }

        // files channel
        let mut fmsgs = Vec::new();
        if let Some(rx) = &self.files.rx {
            while let Ok(m) = rx.try_recv() {
                fmsgs.push(m);
            }
        }
        for m in fmsgs {
            match m {
                FilesMsg::Big(v) => self.files.big = Some(v),
                FilesMsg::Dup(v) => self.files.dups = Some(v),
            }
            self.files.job = None;
            self.files.rx = None;
            self.files.cancel.store(false, Ordering::SeqCst);
        }

        // ram channel
        let mut ram_msg = None;
        if let Some(rx) = &self.ram_rx {
            if let Ok(m) = rx.try_recv() {
                ram_msg = Some(m);
            }
        }
        if let Some(m) = ram_msg {
            self.ram_rx = None;
            self.monitor.update();
            self.notify(m, true);
        }
    }
}

impl eframe::App for TuneForgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_tick.elapsed() >= Duration::from_millis(1000) {
            self.monitor.update();
            self.last_tick = Instant::now();
        }
        self.poll();

        egui::SidePanel::left("sidebar")
            .exact_width(222.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(t::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(14.0, 16.0)),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(t::BG)
                    .inner_margin(egui::Margin::symmetric(26.0, 18.0)),
            )
            .show(ctx, |ui| self.central(ui));

        if let Some((msg, at, ok)) = &self.toast {
            if at.elapsed() < Duration::from_secs(5) {
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-26.0, -22.0))
                    .show(ctx, |ui| {
                        egui::Frame::none()
                            .fill(t::CARD_HI)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if *ok {
                                    t::GREEN.gamma_multiply(0.5)
                                } else {
                                    t::RED.gamma_multiply(0.5)
                                },
                            ))
                            .rounding(Rounding::same(12.0))
                            .inner_margin(egui::Margin::symmetric(16.0, 11.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).size(12.0).color(if *ok {
                                    t::TEXT
                                } else {
                                    t::RED
                                }));
                            });
                    });
            } else {
                self.toast = None;
            }
        }

        ctx.request_repaint_after(Duration::from_millis(600));
    }
}

// ---------------- widgets / helpers ----------------

fn dashboard_gauge(
    ui: &mut egui::Ui,
    title: &str,
    pct: f32,
    history: &[f32],
    color: Color32,
    value: &str,
) {
    t::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(12.0).color(t::MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.0}%", pct))
                        .font(t::bold(12.0))
                        .color(color),
                );
            });
        });
        ui.add_space(2.0);
        ui.vertical_centered(|ui| {
            t::ring(ui, 112.0, pct / 100.0, color, "", &format!("{pct:.0}%"));
        });
        ui.add_space(2.0);
        if !history.is_empty() {
            t::sparkline(ui, Vec2::new(ui.available_width(), 34.0), history, color);
        } else {
            ui.add_space(34.0);
        }
        ui.add_space(2.0);
        ui.label(RichText::new(value).size(11.5).color(t::MUTED));
    });
}

fn load_color(v: f32) -> Color32 {
    if v < 50.0 {
        t::GREEN
    } else if v < 80.0 {
        t::YELLOW
    } else {
        t::RED
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn open_url(url: &str) {
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
}

// keep the FontId import obviously used (avoids cfg-dependent warnings)
#[allow(dead_code)]
fn _font_ref() -> FontId {
    FontId::proportional(12.0)
}
