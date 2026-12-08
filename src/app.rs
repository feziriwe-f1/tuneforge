//! TuneForge app shell: pages, state machines, thread orchestration.
mod atelier;
mod design_shell;
#[cfg(test)]
mod render_tests;
mod shell;
mod svg_dashboard;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::autoclean;
use crate::bigfiles::{self, BigFile, DupGroup};
use crate::cleaner::{self, Category, CleanReport, ScanResult};
use crate::diskusage::{self, FolderSlice};
use crate::icons::{self, Icon};
use crate::optimize::{self, PowerPlan};
use crate::privacy;
use crate::report;
use crate::selfupdate::{self, ReleaseInfo};
use crate::settings::{self, Settings};
use crate::shredder::{self, ShredReport};
use crate::startup::{self, StartupEntry};
use crate::sys::{self, Monitor};
use crate::theme as t;
use crate::uninstaller::{self, InstalledApp};
use crate::updater::{self, UpdMsg, UpdateItem};
use egui::{
    self, pos2, Align, Align2, Color32, FontId, Layout, Rect, Response, RichText, Rounding,
    ScrollArea, Sense, Stroke, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Dashboard,
    Cleanup,
    Privacy,
    Optimize,
    Disk,
    Files,
    Shredder,
    Programs,
    Updates,
    Startup,
    Processes,
    Settings,
    About,
}

impl Page {
    fn icon(self) -> Icon {
        match self {
            Page::Dashboard => Icon::Gauge,
            Page::Cleanup => Icon::Sparkles,
            Page::Privacy => Icon::Shield,
            Page::Optimize => Icon::Chip,
            Page::Disk => Icon::Disk,
            Page::Files => Icon::Folder,
            Page::Shredder => Icon::Trash,
            Page::Programs => Icon::Package,
            Page::Updates => Icon::Download,
            Page::Startup => Icon::Bolt,
            Page::Processes => Icon::Bars,
            Page::Settings => Icon::Gear,
            Page::About => Icon::Info,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Page::Dashboard => "Обзор",
            Page::Cleanup => "Очистка",
            Page::Privacy => "Приватность",
            Page::Optimize => "Оптимизация",
            Page::Disk => "Диск",
            Page::Files => "Файлы",
            Page::Shredder => "Шредер",
            Page::Programs => "Программы",
            Page::Updates => "Обновления",
            Page::Startup => "Автозагрузка",
            Page::Processes => "Процессы",
            Page::Settings => "Настройки",
            Page::About => "О программе",
        }
    }
    fn subtitle(self) -> &'static str {
        match self {
            Page::Dashboard => "Состояние системы в реальном времени",
            Page::Cleanup => "Безопасная очистка мусора — всё уходит в Корзину",
            Page::Privacy => "Следы, рекламный ID и подсказки Windows",
            Page::Optimize => "Игровой режим, питание и быстродействие системы",
            Page::Disk => "Какие папки занимают место на диске C:",
            Page::Files => "Крупные файлы и дубликаты на диске",
            Page::Shredder => "Безвозвратное удаление файлов перезаписью",
            Page::Programs => "Установленные программы и их удаление",
            Page::Updates => "Доступные обновления программ через winget",
            Page::Startup => "Программы, стартующие вместе с Windows",
            Page::Processes => "Что нагружает процессор и память",
            Page::Settings => "Оформление, автозапуск и поведение TuneForge",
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

struct DiskState {
    slices: Option<Vec<FolderSlice>>,
    busy: bool,
    progress: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<Vec<FolderSlice>>>,
    used: u64,
    total: u64,
}

struct PrivacyState {
    scan: Option<privacy::Scan>,
    selected: HashSet<privacy::Action>,
    scan_rx: Option<mpsc::Receiver<privacy::Scan>>,
    clean_rx: Option<mpsc::Receiver<privacy::Report>>,
    pending: bool,
    last_report: Option<privacy::Report>,
    ads_off: bool,
    suggestions_off: bool,
}

struct ProgramsState {
    apps: Option<Vec<InstalledApp>>,
    filter: String,
    loading: bool,
    rx: Option<mpsc::Receiver<Vec<InstalledApp>>>,
}

struct UpdatesState {
    items: Option<Vec<UpdateItem>>,
    job: Option<String>,
    rx: Option<mpsc::Receiver<UpdMsg>>,
    error: Option<String>,
    checked: Option<Instant>,
    available: Option<bool>,
}

struct OptimizeState {
    loaded: bool,
    game_mode: Option<bool>,
    dvr: Option<bool>,
    game_bar: Option<bool>,
    mouse_accel: Option<bool>,
    best_perf: Option<bool>,
    restore: Option<bool>,
    plan: Option<PowerPlan>,
    busy: Option<String>,
    rx: Option<mpsc::Receiver<(String, Result<String, String>)>>,
    pending_mode: Option<optimize::GamePreset>,
    pending_close: Vec<optimize::Closeable>,
    pending_selected: HashSet<String>,
}

struct ShredState {
    files: Vec<PathBuf>,
    confirm: bool,
    busy: bool,
    done: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    total: u64,
    rx: Option<mpsc::Receiver<ShredReport>>,
    skipped: usize,
}

enum SelfUpdMsg {
    Checked(Result<ReleaseInfo, String>),
    Downloaded(Result<PathBuf, String>),
}

struct SelfUpdateState {
    checked: bool,
    busy_check: bool,
    info: Option<ReleaseInfo>,
    error: Option<String>,
    downloading: bool,
    progress: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    installer: Option<PathBuf>,
    rx: Option<mpsc::Receiver<SelfUpdMsg>>,
}

#[derive(PartialEq, Clone, Copy)]
enum ProcSort {
    Cpu,
    Mem,
    Name,
}

#[derive(Clone)]
enum OptAct {
    GameMode(bool),
    Dvr(bool),
    GameBar(bool),
    Mouse(bool),
    Visual(bool),
    PlanHigh,
    PlanLow,
    Reset,
    RestorePoint,
}

pub struct TuneForgeApp {
    page: Page,
    monitor: Monitor,
    last_tick: Instant,
    clean: CleanState,
    files: FilesState,
    startup: StartupState,
    disk: DiskState,
    privacy: PrivacyState,
    programs: ProgramsState,
    updates: UpdatesState,
    optimize: OptimizeState,
    shred: ShredState,
    self_upd: SelfUpdateState,
    settings: Settings,
    autostart: bool,
    last_report: Option<String>,
    report_rx: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    pending_uninstall: Option<InstalledApp>,
    uninstall_rx: Option<mpsc::Receiver<Result<(), String>>>,
    uninstalling: Option<String>,
    proc_filter: String,
    proc_sort: ProcSort,
    proc_desc: bool,
    ram_rx: Option<mpsc::Receiver<String>>,
    toast: Option<(String, Instant, bool)>,
    autoclean_on: Option<bool>,
    autoclean_rx: Option<mpsc::Receiver<CleanReport>>,
}

impl TuneForgeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_settings(&cc.egui_ctx, settings::load())
    }

    fn with_settings(ctx: &egui::Context, settings: Settings) -> Self {
        t::set_theme(settings.theme);
        t::install(ctx);
        let autostart = settings::autostart_enabled();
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
            disk: DiskState {
                slices: None,
                busy: false,
                progress: Arc::new(AtomicU64::new(0)),
                cancel: Arc::new(AtomicBool::new(false)),
                rx: None,
                used: 0,
                total: 0,
            },
            privacy: PrivacyState {
                scan: None,
                selected: [
                    privacy::Action::Recent,
                    privacy::Action::Thumbs,
                    privacy::Action::Dns,
                ]
                .into_iter()
                .collect(),
                scan_rx: None,
                clean_rx: None,
                pending: false,
                last_report: None,
                ads_off: privacy::ads_disabled(),
                suggestions_off: privacy::suggestions_disabled(),
            },
            programs: ProgramsState {
                apps: None,
                filter: String::new(),
                loading: false,
                rx: None,
            },
            updates: UpdatesState {
                items: None,
                job: None,
                rx: None,
                error: None,
                checked: None,
                available: None,
            },
            optimize: OptimizeState {
                loaded: false,
                game_mode: None,
                dvr: None,
                game_bar: None,
                mouse_accel: None,
                best_perf: None,
                restore: None,
                plan: None,
                busy: None,
                rx: None,
                pending_mode: None,
                pending_close: Vec::new(),
                pending_selected: HashSet::new(),
            },
            shred: ShredState {
                files: Vec::new(),
                confirm: false,
                busy: false,
                done: Arc::new(AtomicU64::new(0)),
                cancel: Arc::new(AtomicBool::new(false)),
                total: 0,
                rx: None,
                skipped: 0,
            },
            self_upd: SelfUpdateState {
                checked: false,
                busy_check: false,
                info: None,
                error: None,
                downloading: false,
                progress: Arc::new(AtomicU64::new(0)),
                total: Arc::new(AtomicU64::new(0)),
                installer: None,
                rx: None,
            },
            settings,
            autostart,
            report_rx: None,
            last_report: None,
            pending_uninstall: None,
            uninstall_rx: None,
            uninstalling: None,
            proc_filter: String::new(),
            proc_sort: ProcSort::Cpu,
            proc_desc: true,
            ram_rx: None,
            toast: None,
            autoclean_on: None,
            autoclean_rx: None,
        }
    }

    fn notify(&mut self, msg: impl Into<String>, ok: bool) {
        self.toast = Some((msg.into(), Instant::now(), ok));
    }

    // ---------------- shared UI bits ----------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if t::is_design() {
            self.design_nav(ui);
            return;
        }
        if t::is_atelier() {
            self.atelier_nav(ui);
            return;
        }
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, Rounding::same(10.0), t::accent());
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
                        .color(t::text()),
                );
                ui.label(
                    RichText::new("PC Optimizer · Rust")
                        .size(10.0)
                        .color(t::muted()),
                );
            });
        });
        let nav_height = (ui.available_height() - 112.0).max(150.0);
        ScrollArea::vertical()
            .max_height(nav_height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("ИНСТРУМЕНТЫ")
                        .size(9.5)
                        .color(t::faint())
                        .extra_letter_spacing(1.2),
                );
                ui.add_space(6.0);

                for p in [
                    Page::Dashboard,
                    Page::Cleanup,
                    Page::Privacy,
                    Page::Optimize,
                    Page::Disk,
                    Page::Files,
                    Page::Shredder,
                    Page::Programs,
                    Page::Updates,
                    Page::Startup,
                    Page::Processes,
                ] {
                    if t::nav_item(ui, p.icon(), p.label(), self.page == p).clicked() {
                        self.page = p;
                    }
                }
                ui.add_space(12.0);
                ui.label(
                    RichText::new("ПРИЛОЖЕНИЕ")
                        .size(9.5)
                        .color(t::faint())
                        .extra_letter_spacing(1.2),
                );
                ui.add_space(6.0);
                for p in [Page::Settings, Page::About] {
                    if t::nav_item(ui, p.icon(), p.label(), self.page == p).clicked() {
                        self.page = p;
                    }
                }
            });

        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            ui.add_space(2.0);
            ui.label(
                RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), " · MIT License"))
                    .size(10.0)
                    .color(t::faint()),
            );
            ui.label(
                RichText::new("Made with Rust + egui")
                    .size(10.0)
                    .color(t::faint()),
            );
            ui.add_space(10.0);
            t::divider(ui);
            ui.add_space(10.0);
            let boosting = self.ram_rx.is_some();
            let mut clicked = false;
            ui.add_enabled_ui(!boosting, |ui| {
                let label = if boosting {
                    "Оптимизация…"
                } else {
                    "Ускорить RAM"
                };
                if t::button_wide(ui, Icon::Bolt, label, t::BtnKind::Ghost).clicked() {
                    clicked = true;
                }
            });
            if clicked {
                self.boost_ram();
            }
        });
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        t::paint_background(ui);
        if t::is_design() {
            self.design_header(ui);
        } else if t::is_atelier() {
            self.atelier_header(ui);
        } else {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(self.page.label())
                            .font(t::bold(23.0))
                            .color(t::text()),
                    );
                    ui.label(
                        RichText::new(self.page.subtitle())
                            .size(12.0)
                            .color(t::muted()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let up = self.monitor.uptime();
                    let d = up / 86_400;
                    let h = (up % 86_400) / 3_600;
                    let m = (up % 3_600) / 60;
                    t::pill(ui, &format!("UP {d}д {h}ч {m}м"), t::success());
                    t::pill(ui, &self.monitor.host_name(), t::info());
                });
            });
        }
        ui.add_space(16.0);

        ScrollArea::vertical()
            .id_salt(("page", self.page.label()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                match self.page {
                    Page::Dashboard if t::is_atelier() => self.atelier_dashboard(ui),
                    Page::Dashboard if t::is_svg_design() => self.svg_dashboard(ui),
                    Page::Dashboard => self.dashboard(ui),
                    Page::Cleanup => self.cleanup_page(ui),
                    Page::Privacy => self.privacy_page(ui),
                    Page::Optimize => self.optimize_page(ui),
                    Page::Disk => self.disk_page(ui),
                    Page::Files => self.files_page(ui),
                    Page::Shredder => self.shredder_page(ui),
                    Page::Programs => self.programs_page(ui),
                    Page::Updates => self.updates_page(ui),
                    Page::Startup => self.startup_page(ui),
                    Page::Processes => self.processes_page(ui),
                    Page::Settings => self.settings_page(ui),
                    Page::About => self.about_page(ui),
                }
                ui.add_space(14.0);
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
        let disk_free = self.monitor.disk_free;

        ui.columns(3, |cols| {
            let cpu_avg = if cpu_hist.is_empty() {
                cpu
            } else {
                cpu_hist.iter().sum::<f32>() / cpu_hist.len() as f32
            };
            dashboard_gauge(
                &mut cols[0],
                "Процессор",
                cpu,
                &cpu_hist,
                load_color(cpu),
                &format!("ср. {cpu_avg:.0}%"),
            );
            dashboard_gauge(
                &mut cols[1],
                "Память",
                mem,
                &mem_hist,
                t::info(),
                &format!("{} / {}", t::fmt_bytes(mem_used), t::fmt_bytes(mem_total)),
            );
            dashboard_gauge(
                &mut cols[2],
                "Диск C:",
                disk,
                &[],
                if disk > 90.0 {
                    t::danger()
                } else if disk > 75.0 {
                    t::warning()
                } else {
                    t::success()
                },
                &format!("{} свободно", t::fmt_bytes(disk_free)),
            );
        });

        ui.add_space(2.0);
        self.health_card(ui);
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
                let mut boost_clicked = false;
                ui.add_enabled_ui(!boosting, |ui| {
                    let label = if boosting {
                        "Оптимизирую…"
                    } else {
                        "Оптимизировать память"
                    };
                    if t::button_wide(ui, Icon::Bolt, label, t::BtnKind::Primary).clicked() {
                        boost_clicked = true;
                    }
                });
                if boost_clicked {
                    self.boost_ram();
                }
                ui.add_space(6.0);
                if t::button_wide(
                    ui,
                    Icon::Sparkles,
                    "Очистить диск от мусора",
                    t::BtnKind::Ghost,
                )
                .clicked()
                {
                    self.page = Page::Cleanup;
                }
                ui.add_space(6.0);
                if t::button_wide(ui, Icon::Folder, "Найти крупные файлы", t::BtnKind::Ghost)
                    .clicked()
                {
                    self.page = Page::Files;
                }
                ui.add_space(6.0);
                if t::button_wide(ui, Icon::Bolt, "Проверить автозагрузку", t::BtnKind::Ghost)
                    .clicked()
                {
                    self.page = Page::Startup;
                }
            });

            // top processes (pre-sorted in Monitor::update)
            let procs = self.monitor.top_processes();
            t::card().show(&mut cols[1], |ui| {
                ui.horizontal(|ui| {
                    t::heading(ui, "Нагрузка сейчас", "Топ процессов по CPU");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        t::pill(
                            ui,
                            &format!("{} процессов", self.monitor.process_count),
                            t::muted(),
                        );
                    });
                });
                ui.add_space(6.0);
                for p in procs.iter().take(3) {
                    ui.horizontal(|ui| {
                        let name = truncate(&p.name, 26);
                        ui.label(RichText::new(name).size(12.5).color(t::text()));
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
                                    .color(t::muted()),
                            );
                        });
                    });
                    let frac = (p.cpu / 100.0).clamp(0.0, 1.0);
                    let (r, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, Rounding::same(2.0), t::stroke());
                    let mut f = r;
                    f.set_width(r.width() * frac.max(0.02));
                    ui.painter()
                        .rect_filled(f, Rounding::same(2.0), load_color(p.cpu));
                    ui.add_space(2.0);
                }
                ui.add_space(2.0);
                if ui
                    .link(RichText::new("Все процессы →").size(12.0).color(t::info()))
                    .clicked()
                {
                    self.page = Page::Processes;
                }
            });
        });

        ui.add_space(6.0);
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
                            .color(t::muted())
                            .extra_letter_spacing(0.6),
                    );
                    ui.label(
                        RichText::new(if scanning {
                            "сканирую…".to_string()
                        } else {
                            t::fmt_bytes(total)
                        })
                        .font(t::bold(30.0))
                        .color(t::accent()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_clean = !scanning && !cleaning && selected_bytes > 0;
                    let label = if cleaning { "Очищаю…" } else { "Очистить выбранное" };
                    let mut clean_clicked = false;
                    ui.add_enabled_ui(can_clean, |ui| {
                        if t::button(ui, Icon::Trash, label, t::BtnKind::Primary).clicked() {
                            clean_clicked = true;
                        }
                    });
                    if clean_clicked {
                        self.start_clean();
                    }
                    ui.add_space(6.0);
                    {
                        let can = !scanning && !cleaning;
                        let mut clicked = false;
                        ui.add_enabled_ui(can, |ui| {
                            if t::button(ui, Icon::Refresh, "Пересканировать", t::BtnKind::Ghost)
                                .clicked()
                            {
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
                .color(t::muted()),
            );
            if let Some(rep) = &self.clean.last_report {
                ui.add_space(8.0);
                let ok = rep.errors == 0;
                egui::Frame::none()
                    .fill(t::success().gamma_multiply(0.10))
                    .stroke(Stroke::new(1.0_f32, t::success().gamma_multiply(0.35)))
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
                            .color(t::success()),
                        );
                    });
            }
        });

        ui.add_space(6.0);
        self.autoclean_card(ui);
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
        t::card_selectable(selected).show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut on = selected;
                if ui.checkbox(&mut on, "").changed() {
                    if on {
                        self.clean.selected.insert(cat.id);
                    } else {
                        self.clean.selected.remove(cat.id);
                    }
                }
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                icons::paint(ui.painter(), icon_rect, cat_icon(cat.id), t::muted());
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(cat.title).size(13.5).color(t::text()));
                        if cat.requires_admin {
                            t::pill(ui, "ADMIN", t::warning());
                        }
                    });
                    ui.label(RichText::new(cat.desc).size(11.0).color(t::muted()));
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
                            t::text()
                        } else {
                            t::faint()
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
                    ui.label(RichText::new("Порог размера").size(11.0).color(t::muted()));
                    ui.add(
                        egui::Slider::new(&mut self.files.min_mb, 50..=2048)
                            .suffix(" МБ")
                            .show_value(true),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut dup_clicked = false;
                    let mut big_clicked = false;
                    ui.add_enabled_ui(!job_active, |ui| {
                        if t::button(ui, Icon::Copy, "Найти дубликаты", t::BtnKind::Ghost).clicked()
                        {
                            dup_clicked = true;
                        }
                        ui.add_space(6.0);
                        if t::button(ui, Icon::Search, "Найти крупные файлы", t::BtnKind::Primary)
                            .clicked()
                        {
                            big_clicked = true;
                        }
                    });
                    if big_clicked {
                        self.files.big = None;
                        self.start_files_scan(false);
                    }
                    if dup_clicked {
                        self.files.dups = None;
                        self.start_files_scan(true);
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
                            .color(t::muted()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link("Отмена").clicked() {
                            self.files.cancel.store(true, Ordering::SeqCst);
                        }
                    });
                });
            }
        });

        if self.files.big.is_none() && self.files.dups.is_none() && !job_active {
            t::card().show(ui, |ui| {
                t::empty_state(
                    ui,
                    Icon::Search,
                    "Пока ничего не найдено",
                    "Запустите поиск крупных файлов или дубликатов — результаты появятся здесь",
                );
            });
            ui.add_space(6.0);
        }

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
                        if t::button_colored(ui, Icon::X, "Скрыть", t::BtnKind::Link, t::muted())
                            .clicked()
                        {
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
                        ui.label(RichText::new(name).size(12.5).color(t::text()));
                        ui.label(
                            RichText::new(truncate(
                                &f.path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default(),
                                52,
                            ))
                            .size(10.5)
                            .color(t::faint()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if t::button_colored(
                                ui,
                                Icon::Link,
                                "Показать",
                                t::BtnKind::Link,
                                t::info(),
                            )
                            .clicked()
                            {
                                reveal = Some(f.path.clone());
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(t::fmt_bytes(f.size))
                                    .size(12.0)
                                    .color(t::text()),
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
                        if t::button_colored(ui, Icon::X, "Скрыть", t::BtnKind::Link, t::muted())
                            .clicked()
                        {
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
                                    .color(t::text()),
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
                            let tint = if confirm { t::danger() } else { t::muted() };
                            if t::button_colored(ui, Icon::Trash, label, t::BtnKind::Link, tint)
                                .clicked()
                            {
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
                                .color(t::muted()),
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
                                        .color(t::faint()),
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
                    if t::button(ui, Icon::Refresh, "Обновить", t::BtnKind::Ghost).clicked()
                    {
                        self.startup.entries = Some(startup::list());
                    }
                });
            });
            if let Some(msg) = &self.startup.msg {
                ui.add_space(4.0);
                ui.label(RichText::new(msg).size(11.5).color(t::warning()));
            }
            ui.add_space(6.0);
            t::divider(ui);
            let entries = self.startup.entries.take().unwrap_or_default();
            if entries.is_empty() {
                t::empty_state(
                    ui,
                    Icon::Package,
                    "Записей нет",
                    "Автозагрузка пуста или реестр недоступен",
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
                        ui.label(RichText::new(&e.name).size(13.0).color(t::text()));
                        ui.label(
                            RichText::new(truncate(&e.command, 72))
                                .size(10.5)
                                .color(t::faint()),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        t::pill(
                            ui,
                            &e.location,
                            if e.can_toggle { t::info() } else { t::muted() },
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
                                    t::accent()
                                } else {
                                    t::muted()
                                }))
                                .fill(if on {
                                    t::accent_soft()
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if on {
                                    Stroke::new(1.0_f32, t::accent().gamma_multiply(0.4))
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
                ui.label(RichText::new("Процесс").size(10.5).color(t::faint()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_sized(
                        [96.0, 18.0],
                        egui::Label::new(RichText::new("Действие").size(10.5).color(t::faint())),
                    );
                    ui.add_sized(
                        [90.0, 18.0],
                        egui::Label::new(RichText::new("Память").size(10.5).color(t::faint())),
                    );
                    ui.add_sized(
                        [56.0, 18.0],
                        egui::Label::new(RichText::new("CPU").size(10.5).color(t::faint())),
                    );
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
                            ui.label(RichText::new(&p.name).size(12.0).color(t::text()));
                            ui.label(
                                RichText::new(format!("PID {}", p.pid))
                                    .size(10.0)
                                    .color(t::faint()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if t::button_sized(ui, Icon::X, "Завершить", t::BtnKind::Link, 96.0)
                                    .clicked()
                                {
                                    kill = Some(p.pid);
                                }
                                ui.add_sized(
                                    [90.0, 18.0],
                                    egui::Label::new(
                                        RichText::new(t::fmt_bytes(p.mem))
                                            .size(11.5)
                                            .color(t::muted()),
                                    ),
                                );
                                ui.add_sized(
                                    [56.0, 18.0],
                                    egui::Label::new(
                                        RichText::new(format!("{:.1}%", p.cpu))
                                            .size(11.5)
                                            .color(load_color(p.cpu)),
                                    ),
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

    // ---------------- privacy ----------------

    fn start_privacy_scan(&mut self) {
        if self.privacy.scan_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(privacy::scan());
        });
        self.privacy.scan_rx = Some(rx);
    }

    fn start_privacy_clean(&mut self, actions: Vec<privacy::Action>) {
        if self.privacy.clean_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(privacy::clean(&actions));
        });
        self.privacy.clean_rx = Some(rx);
    }

    fn privacy_page(&mut self, ui: &mut egui::Ui) {
        if self.privacy.scan.is_none() && self.privacy.scan_rx.is_none() {
            self.start_privacy_scan();
        }
        let scan = self.privacy.scan.clone().unwrap_or_default();
        let selected = self.privacy.selected.clone();
        let scanning = self.privacy.scan_rx.is_some();
        let cleaning = self.privacy.clean_rx.is_some();
        let mut rescan = false;
        let mut clean_click = false;
        let mut toggle: Option<privacy::Action> = None;

        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    t::heading_icon(
                        ui,
                        Icon::Shield,
                        "Приватность",
                        "Локальные следы без телеметрии и облака",
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled = !selected.is_empty() && !scanning && !cleaning;
                    ui.add_enabled_ui(enabled, |ui| {
                        if t::button(ui, Icon::Shield, "Очистить", t::BtnKind::Primary)
                            .clicked()
                        {
                            clean_click = true;
                        }
                    });
                    ui.add_space(6.0);
                    let mut rescan_clicked = false;
                    ui.add_enabled_ui(!scanning && !cleaning, |ui| {
                        if t::button(ui, Icon::Refresh, "Пересканировать", t::BtnKind::Ghost)
                            .clicked()
                        {
                            rescan_clicked = true;
                        }
                    });
                    if rescan_clicked {
                        rescan = true;
                    }
                    if scanning || cleaning {
                        ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if scanning {
                        "Сканирую…".to_string()
                    } else {
                        format!("{} файлов · {}", scan.file_count(), t::fmt_bytes(scan.bytes()))
                    })
                    .font(t::bold(20.0))
                    .color(t::accent()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    t::pill(ui, "удаление в Корзину", t::success());
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Недавние документы и эскизы перемещаются в Корзину. DNS-кэш и буфер очищаются сразу, без возможности отмены.",
                )
                .size(11.0)
                .color(t::muted()),
            );
            if let Some(rep) = &self.privacy.last_report {
                ui.add_space(10.0);
                let ok = rep.errors == 0;
                egui::Frame::none()
                    .fill(if ok {
                        t::success().gamma_multiply(0.10)
                    } else {
                        t::warning().gamma_multiply(0.10)
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if ok {
                            t::success().gamma_multiply(0.35)
                        } else {
                            t::warning().gamma_multiply(0.35)
                        },
                    ))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                    .show(ui, |ui| {
                        let mut text = format!(
                            "Удалено {} файлов · освобождено {}",
                            rep.deleted_files,
                            t::fmt_bytes(rep.freed_bytes)
                        );
                        if !rep.notes.is_empty() {
                            text.push_str(" · ");
                            text.push_str(&rep.notes.join(" · "));
                        }
                        if rep.errors > 0 {
                            text.push_str(&format!(" · ошибок: {}", rep.errors));
                        }
                        ui.label(RichText::new(text).size(11.5).color(t::text()));
                    });
            }
        });

        ui.add_space(10.0);
        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Shield,
                "Что очистить",
                "Выбери категории — по умолчанию отмечены безопасные",
            );
            ui.add_space(6.0);
            for (i, action) in privacy::Action::ALL.iter().enumerate() {
                if i > 0 {
                    t::divider(ui);
                }
                let on = selected.contains(action);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(action.title()).size(13.0).color(t::text()));
                        let detail = match action {
                            privacy::Action::Recent => format!(
                                "{} · {}",
                                action.desc(),
                                if scan.recent_files > 0 {
                                    format!(
                                        "{} файлов, {}",
                                        scan.recent_files,
                                        t::fmt_bytes(scan.recent_bytes)
                                    )
                                } else {
                                    "не найдено".to_string()
                                }
                            ),
                            privacy::Action::Thumbs => format!(
                                "{} · {}",
                                action.desc(),
                                if scan.thumb_files > 0 {
                                    format!(
                                        "{} файлов, {}",
                                        scan.thumb_files,
                                        t::fmt_bytes(scan.thumb_bytes)
                                    )
                                } else {
                                    "не найдено".to_string()
                                }
                            ),
                            privacy::Action::Dns => {
                                format!("{} · Windows покажет UAC", action.desc())
                            }
                            privacy::Action::Clipboard => {
                                format!("{} · выполняется сразу", action.desc())
                            }
                        };
                        ui.label(RichText::new(detail).size(10.8).color(t::faint()));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if on { "Убрать" } else { "Выбрать" };
                        if t::button(ui, Icon::Gear, label, t::BtnKind::Ghost).clicked() {
                            toggle = Some(*action);
                        }
                        t::pill(
                            ui,
                            if on {
                                "выбрано"
                            } else {
                                "пропущено"
                            },
                            if on { t::success() } else { t::muted() },
                        );
                    });
                });
            }
        });

        ui.add_space(10.0);
        let mut ad_click = false;
        let mut sug_click = false;
        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Gear,
                "Реклама и подсказки",
                "Настройки текущего пользователя, обратимы в любой момент",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Рекламный ID").size(13.0).color(t::text()));
                    ui.label(
                        RichText::new("Используется приложениями для персонализации рекламы")
                            .size(10.8)
                            .color(t::faint()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if t::button(
                        ui,
                        Icon::Gear,
                        if self.privacy.ads_off {
                            "Включить"
                        } else {
                            "Отключить"
                        },
                        t::BtnKind::Ghost,
                    )
                    .clicked()
                    {
                        ad_click = true;
                    }
                    t::pill(
                        ui,
                        if self.privacy.ads_off {
                            "отключён"
                        } else {
                            "включён"
                        },
                        if self.privacy.ads_off {
                            t::success()
                        } else {
                            t::muted()
                        },
                    );
                });
            });
            t::divider(ui);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Подсказки в Пуске")
                            .size(13.0)
                            .color(t::text()),
                    );
                    ui.label(
                        RichText::new("Рекомендации, промо и «советы» Windows в меню Пуск")
                            .size(10.8)
                            .color(t::faint()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if t::button(
                        ui,
                        Icon::Gear,
                        if self.privacy.suggestions_off {
                            "Включить"
                        } else {
                            "Отключить"
                        },
                        t::BtnKind::Ghost,
                    )
                    .clicked()
                    {
                        sug_click = true;
                    }
                    t::pill(
                        ui,
                        if self.privacy.suggestions_off {
                            "отключены"
                        } else {
                            "включены"
                        },
                        if self.privacy.suggestions_off {
                            t::success()
                        } else {
                            t::muted()
                        },
                    );
                });
            });
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Изменения рекламного ID и подсказок применяются сразу и не требуют прав администратора. TuneForge не отправляет данные в сеть.",
            )
            .size(10.5)
            .color(t::faint()),
        );

        if rescan {
            self.start_privacy_scan();
        }
        if let Some(action) = toggle {
            if self.privacy.selected.contains(&action) {
                self.privacy.selected.remove(&action);
            } else {
                self.privacy.selected.insert(action);
            }
        }
        if ad_click {
            let off = !self.privacy.ads_off;
            match privacy::set_ads_disabled(off) {
                Ok(()) => {
                    self.privacy.ads_off = off;
                    self.notify(
                        if off {
                            "Рекламный ID отключён"
                        } else {
                            "Рекламный ID включён"
                        },
                        true,
                    );
                }
                Err(e) => self.notify(e, false),
            }
        }
        if sug_click {
            let off = !self.privacy.suggestions_off;
            match privacy::set_suggestions_disabled(off) {
                Ok(()) => {
                    self.privacy.suggestions_off = off;
                    self.notify(
                        if off {
                            "Подсказки Windows отключены"
                        } else {
                            "Подсказки Windows включены"
                        },
                        true,
                    );
                }
                Err(e) => self.notify(e, false),
            }
        }
        if clean_click {
            self.privacy.pending = true;
        }

        if self.privacy.pending {
            let chosen: Vec<privacy::Action> = privacy::Action::ALL
                .iter()
                .copied()
                .filter(|a| self.privacy.selected.contains(a))
                .collect();
            let mut cancel = false;
            let mut confirm = false;
            egui::Window::new("Очистить личные данные?")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    ui.set_width(430.0);
                    ui.label(
                        RichText::new(format!("Выбрано категорий: {}", chosen.len()))
                            .font(t::bold(15.0))
                            .color(t::text()),
                    );
                    ui.add_space(6.0);
                    for action in &chosen {
                        ui.label(
                            RichText::new(format!("• {}", action.title()))
                                .size(11.5)
                                .color(t::muted()),
                        );
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Недавние документы и эскизы можно восстановить из Корзины. Сброс DNS и очистка буфера необратимы; для DNS Windows покажет запрос UAC.",
                        )
                        .size(10.5)
                        .color(t::warning()),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if t::button(ui, Icon::X, "Отмена", t::BtnKind::Ghost).clicked() {
                            cancel = true;
                        }
                        if t::button(ui, Icon::Shield, "Очистить", t::BtnKind::Primary).clicked() {
                            confirm = true;
                        }
                    });
                });
            if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                cancel = true;
            }
            if confirm {
                self.privacy.pending = false;
                self.start_privacy_clean(chosen);
            } else if cancel {
                self.privacy.pending = false;
            }
        }
    }

    // ---------------- optimize ----------------

    fn refresh_optimize(&mut self) {
        self.optimize.game_mode = optimize::game_mode();
        self.optimize.dvr = optimize::game_dvr();
        self.optimize.game_bar = optimize::game_bar();
        self.optimize.mouse_accel = optimize::mouse_accel();
        self.optimize.best_perf = optimize::best_performance();
        self.optimize.restore = optimize::restore_enabled();
        self.optimize.plan = optimize::active_plan();
        self.optimize.loaded = true;
    }

    fn opt_start<F>(&mut self, label: impl Into<String>, f: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.optimize.rx.is_some() {
            return;
        }
        let label = label.into();
        let (tx, rx) = mpsc::channel();
        let thread_label = label.clone();
        std::thread::spawn(move || {
            let result = f();
            let _ = tx.send((thread_label, result));
        });
        self.optimize.busy = Some(label);
        self.optimize.rx = Some(rx);
    }

    fn optimize_page(&mut self, ui: &mut egui::Ui) {
        if !self.optimize.loaded && self.optimize.rx.is_none() {
            self.refresh_optimize();
        }
        let busy = self.optimize.busy.clone();
        let mut act: Option<OptAct> = None;
        let mut profile_click = false;

        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Bolt,
                "Игровой режим",
                "Game Mode, отключение фоновой записи, план высокой производительности и закрытие браузеров ради свободной RAM. План питания меняется через powercfg — Windows покажет запрос UAC.",
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(busy.is_none(), |ui| {
                    if t::button(
                        ui,
                        Icon::Bolt,
                        "Включить игровой режим",
                        t::BtnKind::Primary,
                    )
                    .clicked()
                    {
                        profile_click = true;
                    }
                    if t::button(ui, Icon::Refresh, "Сбросить к Windows", t::BtnKind::Ghost)
                        .clicked()
                    {
                        act = Some(OptAct::Reset);
                    }
                });
                if let Some(b) = &busy {
                    ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                    ui.label(RichText::new(b).size(11.5).color(t::muted()));
                }
            });
            ui.add_space(8.0);
            t::divider(ui);
            let restore = self.optimize.restore;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Точка восстановления").size(12.0).color(t::text()));
                    ui.label(
                        RichText::new(if restore == Some(false) {
                            "Защита системы выключена — включи её в свойствах системы"
                        } else {
                            "Checkpoint-Computer · Windows покажет UAC"
                        })
                        .size(10.2)
                        .color(t::faint()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(restore != Some(false) && busy.is_none(), |ui| {
                        if t::button(ui, Icon::Refresh, "Создать", t::BtnKind::Ghost).clicked() {
                            act = Some(OptAct::RestorePoint);
                        }
                    });
                    ui.add_space(6.0);
                    match restore {
                        Some(true) => t::pill(ui, "включена", t::success()),
                        Some(false) => t::pill(ui, "выключена", t::muted()),
                        None => t::pill(ui, "неизвестно", t::faint()),
                    }
                });
            });
        });

        ui.add_space(10.0);

        let mut preset_click: Option<optimize::GamePreset> = None;
        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Bolt,
                "Игровые режимы",
                "Выбери, что закрывать ради свободной оперативной памяти",
            );
            ui.add_space(6.0);
            let presets = [
                optimize::GamePreset::System,
                optimize::GamePreset::Balanced,
                optimize::GamePreset::Max,
            ];
            for (i, preset) in presets.iter().enumerate() {
                if i > 0 {
                    t::divider(ui);
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(preset.label()).size(13.0).color(t::text()));
                        ui.label(RichText::new(preset.desc()).size(10.8).color(t::faint()));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if t::button(ui, Icon::Bolt, "Включить", t::BtnKind::Ghost).clicked()
                        {
                            preset_click = Some(*preset);
                        }
                        if *preset != optimize::GamePreset::System {
                            t::pill(ui, "закрывает приложения", t::warning());
                        }
                    });
                });
            }
        });

        if let Some(preset) = preset_click {
            if preset == optimize::GamePreset::System {
                self.opt_start("Игровой режим", move || {
                    optimize::apply_game_mode(preset, false)
                });
            } else {
                self.optimize.pending_mode = Some(preset);
                self.optimize.pending_close = optimize::find_closeable(preset);
                self.optimize.pending_selected = self
                    .optimize
                    .pending_close
                    .iter()
                    .map(|c| c.name.clone())
                    .collect();
            }
        }
        if profile_click {
            let preset = optimize::GamePreset::Balanced;
            self.optimize.pending_mode = Some(preset);
            self.optimize.pending_close = optimize::find_closeable(preset);
            self.optimize.pending_selected = self
                .optimize
                .pending_close
                .iter()
                .map(|c| c.name.clone())
                .collect();
        }

        if let Some(preset) = self.optimize.pending_mode {
            let mut selected = self.optimize.pending_selected.clone();
            let mut cancel = false;
            let mut confirm = false;
            egui::Window::new("Включить игровой режим?")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    ui.set_width(460.0);
                    ui.label(
                        RichText::new(format!("Режим «{}»", preset.label()))
                            .font(t::bold(16.0))
                            .color(t::text()),
                    );
                    ui.add_space(4.0);
                    let chosen_count = self
                        .optimize
                        .pending_close
                        .iter()
                        .filter(|c| selected.contains(&c.name))
                        .count();
                    let chosen_ram: u64 = self
                        .optimize
                        .pending_close
                        .iter()
                        .filter(|c| selected.contains(&c.name))
                        .map(|c| c.memory)
                        .sum();
                    if self.optimize.pending_close.is_empty() {
                        ui.label(
                            RichText::new(
                                "Запущенных браузеров и фоновых приложений не найдено — применятся только системные настройки.",
                            )
                            .size(11.5)
                            .color(t::muted()),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "Закроется приложений: {chosen_count} · освободится ~{} RAM",
                                t::fmt_bytes(chosen_ram)
                            ))
                            .size(11.5)
                            .color(t::muted()),
                        );
                        ui.horizontal(|ui| {
                            if t::button(ui, Icon::X, "Снять все", t::BtnKind::Link).clicked() {
                                selected.clear();
                            }
                            if t::button(ui, Icon::Bolt, "Выбрать все", t::BtnKind::Link).clicked()
                            {
                                selected = self
                                    .optimize
                                    .pending_close
                                    .iter()
                                    .map(|c| c.name.clone())
                                    .collect();
                            }
                        });
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .max_height(170.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for c in self.optimize.pending_close.iter() {
                                    let on = selected.contains(&c.name);
                                    ui.horizontal(|ui| {
                                        if t::check(ui, on).clicked() {
                                            if on {
                                                selected.remove(&c.name);
                                            } else {
                                                selected.insert(c.name.clone());
                                            }
                                        }
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new(&c.name).size(11.2).color(t::text()),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(t::fmt_bytes(c.memory))
                                                        .size(10.5)
                                                        .color(t::faint()),
                                                );
                                            },
                                        );
                                    });
                                }
                            });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Сними галочку, чтобы оставить приложение открытым. Несохранённые вкладки закрытых программ будут потеряны.",
                            )
                            .size(10.5)
                            .color(t::warning()),
                        );
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if t::button(ui, Icon::X, "Отмена", t::BtnKind::Ghost).clicked() {
                            cancel = true;
                        }
                        if t::button(ui, Icon::Bolt, "Включить", t::BtnKind::Primary).clicked()
                        {
                            confirm = true;
                        }
                    });
                });
            if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                cancel = true;
            }
            self.optimize.pending_selected = selected.clone();
            if confirm {
                let names: Vec<String> = selected.into_iter().collect();
                self.optimize.pending_mode = None;
                self.optimize.pending_close.clear();
                self.optimize.pending_selected.clear();
                self.opt_start("Игровой режим", move || {
                    optimize::apply_game_mode_selected(preset, &names)
                });
            } else if cancel {
                self.optimize.pending_mode = None;
                self.optimize.pending_close.clear();
                self.optimize.pending_selected.clear();
            }
        }

        ui.add_space(10.0);

        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Gear,
                "Твики системы",
                "Каждый переключатель обратим; реестровые настройки применяются сразу",
            );
            ui.add_space(6.0);

            let gm = self.optimize.game_mode;
            if opt_row(
                ui,
                "Игровой режим Windows",
                "Приоритет игры и меньше фоновой активности",
                gm,
                if gm == Some(true) {
                    "Выключить"
                } else {
                    "Включить"
                },
            ) {
                act = Some(OptAct::GameMode(gm != Some(true)));
            }
            t::divider(ui);

            let dvr = self.optimize.dvr;
            if opt_row(
                ui,
                "Фоновая запись Game DVR",
                "Постоянная запись клипов снижает FPS в играх",
                dvr,
                if dvr == Some(false) {
                    "Включить"
                } else {
                    "Отключить"
                },
            ) {
                act = Some(OptAct::Dvr(dvr != Some(false)));
            }
            t::divider(ui);

            let gb = self.optimize.game_bar;
            if opt_row(
                ui,
                "Xbox Game Bar",
                "Оверлей и виджеты Game Bar могут отнимать FPS",
                gb,
                if gb == Some(false) {
                    "Включить"
                } else {
                    "Отключить"
                },
            ) {
                act = Some(OptAct::GameBar(gb != Some(false)));
            }
            t::divider(ui);

            let mouse = self.optimize.mouse_accel;
            if opt_row(
                ui,
                "Ускорение мыши",
                "Отключить акселерацию для точного прицела (1:1)",
                mouse,
                if mouse == Some(false) {
                    "Включить"
                } else {
                    "Отключить"
                },
            ) {
                act = Some(OptAct::Mouse(mouse != Some(false)));
            }
            t::divider(ui);

            let vis = self.optimize.best_perf;
            if opt_row(
                ui,
                "Визуальные эффекты Windows",
                "Отключить анимации и тени для максимальной отзывчивости",
                vis,
                if vis == Some(true) {
                    "Вернуть анимации"
                } else {
                    "Макс. производительность"
                },
            ) {
                act = Some(OptAct::Visual(vis != Some(true)));
            }
            t::divider(ui);

            let plan_name = self
                .optimize
                .plan
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "неизвестно".into());
            let high = self
                .optimize
                .plan
                .as_ref()
                .map(|p| p.guid.eq_ignore_ascii_case(optimize::HIGH_PERFORMANCE))
                .unwrap_or(false);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("План питания").size(13.0).color(t::text()));
                    ui.label(
                        RichText::new(truncate(
                            &format!(
                                "Сейчас: {plan_name}. Высокая производительность даёт стабильные частоты CPU"
                            ),
                            92,
                        ))
                        .size(10.8)
                        .color(t::faint()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if t::button(
                        ui,
                        Icon::Gear,
                        if high {
                            "Сбалансированный"
                        } else {
                            "Высокая производительность"
                        },
                        t::BtnKind::Ghost,
                    )
                    .clicked()
                    {
                        act = Some(if high {
                            OptAct::PlanLow
                        } else {
                            OptAct::PlanHigh
                        });
                    }
                    ui.add_space(6.0);
                    t::pill(ui, "нужен админ", t::warning());
                });
            });
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Совет: после смены плана питания и Game Mode запусти игру заново. Все изменения можно откатить кнопкой «Сбросить к Windows».",
            )
            .size(10.8)
            .color(t::faint()),
        );

        match act {
            Some(OptAct::GameMode(on)) => self.opt_start("Игровой режим", move || {
                optimize::set_game_mode(on)?;
                Ok(if on {
                    "включён"
                } else {
                    "выключен"
                }
                .into())
            }),
            Some(OptAct::Dvr(on)) => self.opt_start("Game DVR", move || {
                optimize::set_game_dvr(on)?;
                Ok(if on {
                    "включена"
                } else {
                    "отключена"
                }
                .into())
            }),
            Some(OptAct::GameBar(on)) => self.opt_start("Xbox Game Bar", move || {
                optimize::set_game_bar(on)?;
                Ok(if on {
                    "включён"
                } else {
                    "отключён"
                }
                .into())
            }),
            Some(OptAct::Mouse(on)) => self.opt_start("Ускорение мыши", move || {
                optimize::set_mouse_accel(on)?;
                Ok(if on {
                    "включено"
                } else {
                    "отключено"
                }
                .into())
            }),
            Some(OptAct::RestorePoint) => self
                .opt_start("Точка восстановления", || {
                    optimize::create_restore_point()
                }),
            Some(OptAct::Visual(best)) => {
                self.opt_start("Визуальные эффекты", move || {
                    optimize::set_best_performance(best)?;
                    Ok(if best {
                        "максимальная производительность"
                    } else {
                        "настройки Windows"
                    }
                    .into())
                })
            }
            Some(OptAct::PlanHigh) => self.opt_start("План питания", || {
                optimize::set_plan(optimize::HIGH_PERFORMANCE)?;
                Ok("высокая производительность".into())
            }),
            Some(OptAct::PlanLow) => self.opt_start("План питания", || {
                optimize::set_plan(optimize::BALANCED)?;
                Ok("сбалансированный".into())
            }),
            Some(OptAct::Reset) => self.opt_start("Сброс к Windows", optimize::reset_defaults),
            None => {}
        }
    }

    // ---------------- updates ----------------

    fn start_update_check(&mut self) {
        if self.updates.rx.is_some() {
            return;
        }
        self.updates.error = None;
        self.updates.job = Some("Проверка обновлений…".to_string());
        self.updates.rx = Some(updater::spawn_list());
    }

    fn start_update_install(&mut self, id: Option<String>, label: String) {
        if self.updates.rx.is_some() {
            return;
        }
        self.updates.job = Some(format!("Обновление: {label}…"));
        self.updates.rx = Some(updater::spawn_install(id, label));
    }

    fn updates_page(&mut self, ui: &mut egui::Ui) {
        if self.updates.available.is_none() {
            self.updates.available = Some(updater::available());
        }
        if self.updates.available == Some(false) {
            t::card().show(ui, |ui| {
                t::heading_icon(
                    ui,
                    Icon::Warning,
                    "winget не найден",
                    "Установи App Installer из Microsoft Store — через него TuneForge обновляет программы.",
                );
            });
            return;
        }

        let busy = self.updates.rx.is_some();
        if self.updates.items.is_none() && !busy && self.updates.error.is_none() {
            self.start_update_check();
        }
        let count = self.updates.items.as_ref().map(|v| v.len()).unwrap_or(0);
        let status = match &self.updates.job {
            Some(j) => j.clone(),
            None => match self.updates.checked {
                Some(t0) => format!("Проверено {}", ago(t0.elapsed())),
                None => String::new(),
            },
        };

        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if t::button(ui, Icon::Refresh, "Проверить", t::BtnKind::Ghost).clicked() {
                    self.start_update_check();
                }
                if count > 0
                    && t::button(ui, Icon::Download, "Обновить всё", t::BtnKind::Primary).clicked()
                {
                    self.start_update_install(None, "все пакеты".to_string());
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if busy {
                    ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                }
                if !status.is_empty() {
                    ui.label(RichText::new(status).size(11.5).color(t::muted()));
                }
            });
        });
        ui.add_space(12.0);

        if let Some(err) = self.updates.error.clone() {
            t::card().show(ui, |ui| {
                t::heading_icon(
                    ui,
                    Icon::Warning,
                    "Не удалось получить список обновлений",
                    &err,
                );
            });
            ui.add_space(10.0);
        }

        let mut pending: Option<(Option<String>, String)> = None;
        match &self.updates.items {
            Some(items) if items.is_empty() => {
                t::card().show(ui, |ui| {
                    t::empty_state(
                        ui,
                        Icon::Shield,
                        "Всё актуально",
                        "winget не нашёл доступных обновлений — можно выдохнуть.",
                    );
                });
            }
            Some(items) => {
                t::card().show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("Найдено обновлений: {count}"))
                            .size(11.0)
                            .color(t::muted()),
                    );
                    ui.add_space(8.0);
                    for (i, it) in items.iter().enumerate() {
                        if i > 0 {
                            t::divider(ui);
                        }
                        ui.horizontal(|ui| {
                            let name_w = (ui.available_width() - 390.0).max(150.0);
                            let x_start = ui.cursor().left();
                            ui.allocate_ui_with_layout(
                                Vec2::new(name_w, 36.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.label(RichText::new(&it.name).size(12.5).color(t::text()));
                                    ui.label(RichText::new(&it.id).size(10.0).color(t::faint()));
                                },
                            );
                            let used = ui.cursor().left() - x_start;
                            if used < name_w {
                                ui.add_space(name_w - used);
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new(&it.current).size(11.0).color(t::muted()));
                            ui.label(RichText::new("→").size(11.0).color(t::faint()));
                            t::pill(ui, &it.available, t::success());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if t::button_sized(
                                    ui,
                                    Icon::Download,
                                    "Обновить",
                                    t::BtnKind::Ghost,
                                    106.0,
                                )
                                .clicked()
                                {
                                    pending = Some((Some(it.id.clone()), it.name.clone()));
                                }
                            });
                        });
                    }
                });
            }
            None => {
                t::card().show(ui, |ui| {
                    t::empty_state(
                        ui,
                        Icon::Download,
                        "Проверка…",
                        "winget ищет доступные обновления.",
                    );
                });
            }
        }

        if let Some((id, label)) = pending {
            self.start_update_install(id, label);
        }
    }

    // ---------------- settings ----------------

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let mut theme_choice = None;
        let mut autostart_toggle = None;

        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Image,
                "Оформление",
                "Шесть тем: светлая Alloy по умолчанию, тёмные Pulse и Ember, а также прежние Atelier, Aurora и Классика.",
            );
            ui.add_space(10.0);
            let current = t::theme_id();
            let options = [
                (
                    t::ThemeId::Alloy,
                    "Alloy",
                    "Светлая приборная панель: прохладный туман, белые карточки, минеральный тил",
                    Color32::from_rgb(0x12, 0x67, 0x5E),
                    Color32::from_rgb(0x58, 0x6C, 0x9B),
                ),
                (
                    t::ThemeId::Pulse,
                    "Pulse",
                    "Тёмная телеметрическая консоль: циановые графики и плотные таблицы процессов",
                    Color32::from_rgb(0x6C, 0xE0, 0xFA),
                    Color32::from_rgb(0xB5, 0xAB, 0xF9),
                ),
                (
                    t::ThemeId::Ember,
                    "Ember",
                    "Тёплый уголь: персиковый акцент, карточки действий и подтверждение перед изменением",
                    Color32::from_rgb(0xFF, 0xBA, 0x94),
                    Color32::from_rgb(0x99, 0xCD, 0xB6),
                ),
                (
                    t::ThemeId::Atelier,
                    "Atelier",
                    "Графит, шампань и приборная панель с живыми показателями",
                    Color32::from_rgb(212, 185, 134),
                    Color32::from_rgb(69, 123, 105),
                ),
                (
                    t::ThemeId::Aurora,
                    "Aurora",
                    "Глубокий синий фон, фиолетово-бирюзовые акценты, мягкие карточки",
                    Color32::from_rgb(0x8B, 0x5C, 0xF6),
                    Color32::from_rgb(0x22, 0xD3, 0xEE),
                ),
                (
                    t::ThemeId::Classic,
                    "Классика",
                    "Оригинальный тёмный дизайн с оранжевым акцентом",
                    Color32::from_rgb(0xFF, 0x8A, 0x3D),
                    Color32::from_rgb(0x4D, 0xA3, 0xFF),
                ),
            ];
            // Six cards: two balanced rows of three instead of six cramped columns.
            for row in options.chunks(3) {
                ui.columns(row.len(), |cols| {
                    for (i, (id, title, desc, c1, c2)) in row.iter().enumerate() {
                        t::card_selectable(current == *id).show(&mut cols[i], |ui| {
                            ui.label(RichText::new(*title).font(t::bold(16.0)).color(t::text()));
                            ui.label(RichText::new(*desc).size(10.8).color(t::muted()));
                            ui.add_space(8.0);
                            shell::theme_swatch(ui, *id, *c1, *c2);
                            ui.add_space(8.0);
                            if current == *id {
                                t::pill(ui, "активна", t::success());
                            } else {
                                let apply = match *id {
                                    t::ThemeId::Classic => "Включить Классику".to_owned(),
                                    other => format!("Включить {}", t::display_name(other)),
                                };
                                if ui.button(apply).clicked() {
                                    theme_choice = Some(*id);
                                }
                            }
                        });
                    }
                });
                ui.add_space(10.0);
            }
        });

        ui.add_space(10.0);

        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Gear,
                "Автозапуск",
                "Запускать TuneForge вместе с Windows",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Автозагрузка").size(13.0).color(t::text()));
                    ui.label(
                        RichText::new(
                            "Добавляет TuneForge в HKCU\\...\\Run — без прав администратора",
                        )
                        .size(10.8)
                        .color(t::faint()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.autostart {
                        if t::button(ui, Icon::X, "Выключить", t::BtnKind::Ghost).clicked()
                        {
                            autostart_toggle = Some(false);
                        }
                        t::pill(ui, "включён", t::success());
                    } else {
                        if t::button(ui, Icon::Bolt, "Включить", t::BtnKind::Primary).clicked()
                        {
                            autostart_toggle = Some(true);
                        }
                        t::pill(ui, "выключен", t::muted());
                    }
                });
            });
        });

        ui.add_space(10.0);

        let mut report_click = false;
        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Info,
                "Диагностика",
                "Текстовый отчёт о железе, памяти, дисках и процессах",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Отчёт о системе").size(13.0).color(t::text()));
                    match &self.last_report {
                        Some(path) => ui.label(
                            RichText::new(format!("Сохранён: {path}"))
                                .size(10.5)
                                .color(t::success()),
                        ),
                        None => ui.label(
                            RichText::new("Без телеметрии — файл остаётся на этом компьютере")
                                .size(10.8)
                                .color(t::faint()),
                        ),
                    };
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.report_rx.is_some() {
                        ui.spinner();
                    } else if t::button(ui, Icon::Download, "Сохранить", t::BtnKind::Ghost)
                        .clicked()
                    {
                        report_click = true;
                    }
                });
            });
        });
        if report_click && self.report_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.report_rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(report::save_report());
            });
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Выбор оформления сохраняется и после перезапуска.")
                .size(10.5)
                .color(t::faint()),
        );

        if let Some(id) = theme_choice {
            self.apply_design(id, ui.ctx());
        }
        if let Some(on) = autostart_toggle {
            self.update_autostart(on);
        }
    }
    fn poll_report(&mut self) {
        let Some(rx) = &self.report_rx else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Сохранение отчёта прервано".into()),
        };
        self.report_rx = None;
        match result {
            Ok(path) => {
                let shown = path.display().to_string();
                self.last_report = Some(shown.clone());
                self.notify(format!("Отчёт сохранён: {shown}"), true);
            }
            Err(e) => self.notify(e, false),
        }
    }

    fn apply_design(&mut self, id: t::ThemeId, ctx: &egui::Context) {
        let mut next = self.settings.clone();
        next.theme = id;
        if let Err(err) = settings::save(&next) {
            self.notify(format!("Не удалось сохранить оформление: {err}"), false);
            return;
        }
        self.settings = next;
        t::set_theme(id);
        t::apply_style(ctx);
        self.notify(format!("Тема: {}", t::display_name(id)), true);
    }
    fn update_autostart(&mut self, on: bool) {
        match settings::set_autostart(on) {
            Ok(()) => {
                self.autostart = on;
                self.notify(
                    if on {
                        "Автозапуск включён"
                    } else {
                        "Автозапуск выключен"
                    },
                    true,
                );
            }
            Err(e) => self.notify(e, false),
        }
    }

    // ---------------- about ----------------

    fn check_self_update(&mut self) {
        if self.self_upd.rx.is_some() {
            return;
        }
        self.self_upd.busy_check = true;
        self.self_upd.error = None;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(SelfUpdMsg::Checked(selfupdate::check_latest()));
        });
        self.self_upd.rx = Some(rx);
    }

    fn download_self_update(&mut self) {
        if self.self_upd.rx.is_some() {
            return;
        }
        let Some(info) = self.self_upd.info.clone() else {
            return;
        };
        self.self_upd.downloading = true;
        self.self_upd.progress = Arc::new(AtomicU64::new(0));
        self.self_upd.total = Arc::new(AtomicU64::new(0));
        let progress = self.self_upd.progress.clone();
        let total = self.self_upd.total.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = selfupdate::download_installer(&info, progress, total);
            let _ = tx.send(SelfUpdMsg::Downloaded(res));
        });
        self.self_upd.rx = Some(rx);
    }

    fn run_self_installer(&mut self) {
        let Some(path) = self.self_upd.installer.clone() else {
            return;
        };
        match selfupdate::launch_installer(&path) {
            Ok(()) => self.notify(
                "Установщик запущен — заверши установку и перезапусти TuneForge",
                true,
            ),
            Err(e) => self.notify(e, false),
        }
    }

    fn about_page(&mut self, ui: &mut egui::Ui) {
        if !self.self_upd.checked
            && !self.self_upd.busy_check
            && self.self_upd.rx.is_none()
            && self.self_upd.error.is_none()
        {
            self.check_self_update();
        }
        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::hover());
                ui.painter().rect_filled(rect, Rounding::same(14.0), t::accent());
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "TF",
                    t::bold(22.0),
                    Color32::from_rgb(0x16, 0x0D, 0x05),
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("TuneForge").font(t::bold(22.0)).color(t::text()));
                    ui.label(
                        RichText::new(concat!("v",env!("CARGO_PKG_VERSION")," · открытый проект · MIT License"))
                            .size(11.5)
                            .color(t::muted()),
                    );
                });
            });
            ui.add_space(12.0);
            ui.label(
                RichText::new(
                    "TuneForge оценивает состояние системы, очищает диск от безопасного мусора, показывает, какие папки \
                     занимают место, находит крупные файлы и дубликаты, управляет установленными программами и \
                     автозагрузкой, освобождает оперативную память. Всё удаляется в Корзину — \
                     вы можете восстановить любой файл.",
                )
                .size(12.5)
                .color(t::muted()),
            );
            ui.add_space(10.0);
            t::divider(ui);
            ui.add_space(8.0);
            ui.label(
                RichText::new("Сделано на Rust + egui · один бинарник · без телеметрии")
                    .size(12.0)
                    .color(t::text()),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if t::button(ui, Icon::Link, "Открыть GitHub", t::BtnKind::Primary).clicked() {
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
                .color(t::warning()),
            );
        });

        ui.add_space(10.0);
        let mut do_check = false;
        let mut do_download = false;
        let mut do_install = false;
        let mut do_open = false;
        t::card().show(ui, |ui| {
            t::heading_icon(
                ui,
                Icon::Download,
                "Обновление TuneForge",
                "Новые версии загружаются напрямую с GitHub Releases",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Установлена v{}", selfupdate::current_version()))
                        .size(12.5)
                        .color(t::text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.self_upd.busy_check {
                        ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                        ui.label(
                            RichText::new("Проверка GitHub…")
                                .size(11.0)
                                .color(t::muted()),
                        );
                    }
                    ui.add_enabled_ui(
                        !self.self_upd.busy_check && !self.self_upd.downloading,
                        |ui| {
                            if t::button(ui, Icon::Refresh, "Проверить", t::BtnKind::Ghost)
                                .clicked()
                            {
                                do_check = true;
                            }
                        },
                    );
                });
            });

            if let Some(err) = &self.self_upd.error {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Не удалось проверить: {err}"))
                        .size(11.0)
                        .color(t::danger()),
                );
            }

            if let Some(info) = &self.self_upd.info {
                ui.add_space(6.0);
                if selfupdate::is_newer(&info.tag, selfupdate::current_version()) {
                    ui.label(
                        RichText::new(format!("Доступна {} · {}", info.tag, info.name))
                            .size(13.0)
                            .font(t::bold(13.0))
                            .color(t::success()),
                    );
                    if !info.notes.is_empty() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(truncate(
                                &info.notes.lines().collect::<Vec<_>>().join(" "),
                                260,
                            ))
                            .size(10.8)
                            .color(t::muted()),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if info.installer_url.is_some()
                            && t::button(
                                ui,
                                Icon::Download,
                                "Скачать установщик",
                                t::BtnKind::Primary,
                            )
                            .clicked()
                        {
                            do_download = true;
                        }
                        if t::button(ui, Icon::Link, "Открыть на GitHub", t::BtnKind::Ghost)
                            .clicked()
                        {
                            do_open = true;
                        }
                    });
                } else {
                    t::pill(ui, "актуально", t::success());
                    ui.label(
                        RichText::new(
                            "Установлена последняя версия — можно спокойно пользоваться.",
                        )
                        .size(11.0)
                        .color(t::muted()),
                    );
                }
            }

            if self.self_upd.downloading {
                let done = self.self_upd.progress.load(Ordering::Relaxed);
                let total = self.self_upd.total.load(Ordering::Relaxed);
                let frac = if total > 0 {
                    (done as f32 / total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                ui.add_space(8.0);
                ui.add(
                    egui::ProgressBar::new(frac)
                        .fill(t::accent())
                        .desired_height(14.0)
                        .text(if total > 0 {
                            format!("{} / {}", t::fmt_bytes(done), t::fmt_bytes(total))
                        } else {
                            format!("Скачано {}", t::fmt_bytes(done))
                        }),
                );
            }

            if let Some(path) = &self.self_upd.installer {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("Установщик: {}", path.display()))
                        .size(10.5)
                        .color(t::faint()),
                );
                ui.add_space(4.0);
                if t::button(
                    ui,
                    Icon::Download,
                    "Запустить установку",
                    t::BtnKind::Primary,
                )
                .clicked()
                {
                    do_install = true;
                }
            }
        });

        if do_check {
            self.check_self_update();
        }
        if do_download {
            self.download_self_update();
        }
        if do_install {
            self.run_self_installer();
        }
        if do_open {
            if let Some(info) = &self.self_upd.info {
                open_url(&info.page_url);
            }
        }
    }

    // ---------------- disk / programs ----------------

    fn autoclean_card(&mut self, ui: &mut egui::Ui) {
        if self.autoclean_on.is_none() {
            self.autoclean_on = Some(autoclean::is_enabled());
        }
        let on = self.autoclean_on.unwrap_or(false);
        let last = autoclean::last_run();
        let running = self.autoclean_rx.is_some();

        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                t::heading_icon(
                    ui,
                    Icon::Refresh,
                    "Автоочистка",
                    &format!("{} — даже при закрытом окне", autoclean::SCHEDULE_LABEL),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut toggle = false;
                    let label = if on {
                        "Выключить"
                    } else {
                        "Включить"
                    };
                    let icon = if on { Icon::X } else { Icon::Refresh };
                    if t::button(ui, icon, label, t::BtnKind::Ghost).clicked() {
                        toggle = true;
                    }
                    t::pill(
                        ui,
                        if on {
                            "включена"
                        } else {
                            "выключена"
                        },
                        if on { t::success() } else { t::muted() },
                    );
                    if toggle {
                        let res = if on {
                            autoclean::disable()
                        } else {
                            autoclean::enable()
                        };
                        match res {
                            Ok(_) => {
                                self.autoclean_on = Some(!on);
                                self.notify(
                                    if on {
                                        "Автоочистка выключена".to_string()
                                    } else {
                                        format!(
                                            "Автоочистка включена: {}",
                                            autoclean::SCHEDULE_LABEL
                                        )
                                    },
                                    true,
                                );
                            }
                            Err(e) => self.notify(format!("Не удалось: {e}"), false),
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let line = match last {
                    Some(l) => format!(
                        "Последний запуск: {} · освобождено {} · {} файлов{}",
                        autoclean::relative_age(l.secs),
                        autoclean::human(l.bytes),
                        l.files,
                        if l.errors > 0 {
                            format!(" · {} ошибок", l.errors)
                        } else {
                            String::new()
                        }
                    ),
                    None => "Ещё не запускалась.".to_string(),
                };
                ui.label(RichText::new(line).size(11.0).color(t::muted()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut run = false;
                    ui.add_enabled_ui(!running, |ui| {
                        if t::button(
                            ui,
                            Icon::Sparkles,
                            if running {
                                "Очищаю…"
                            } else {
                                "Запустить сейчас"
                            },
                            t::BtnKind::Primary,
                        )
                        .clicked()
                        {
                            run = true;
                        }
                    });
                    if running {
                        ui.spinner();
                    }
                    if run {
                        self.start_autoclean_now();
                    }
                });
            });
        });
    }

    fn start_autoclean_now(&mut self) {
        if self.autoclean_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let rep = autoclean::clean_now();
            let _ = tx.send(rep);
        });
        self.autoclean_rx = Some(rx);
    }

    fn health_card(&mut self, ui: &mut egui::Ui) {
        let disk = self.monitor.disk_pct();
        let mem = self.monitor.mem_pct();
        let junk: u64 = self.clean.results.values().map(|r| r.bytes).sum();
        let startup_n = self.startup.entries.as_ref().map(|v| v.len()).unwrap_or(0);
        let gb: u64 = 1024 * 1024 * 1024;

        let mut score = 100i32;
        let mut tips: Vec<(Icon, String, Option<Page>)> = Vec::new();
        if disk > 85.0 {
            score -= 20;
            tips.push((
                Icon::Disk,
                format!("Диск заполнен на {disk:.0}%"),
                Some(Page::Disk),
            ));
        } else if disk > 70.0 {
            score -= 8;
            tips.push((
                Icon::Disk,
                format!("Диск заполнен на {disk:.0}%"),
                Some(Page::Disk),
            ));
        }
        if mem > 85.0 {
            score -= 12;
            tips.push((Icon::Bolt, format!("Память загружена на {mem:.0}%"), None));
        } else if mem > 70.0 {
            score -= 4;
        }
        if junk > 3 * gb {
            score -= 12;
            tips.push((
                Icon::Sparkles,
                format!("Мусора: {}", t::fmt_bytes(junk)),
                Some(Page::Cleanup),
            ));
        } else if junk > 512 * 1024 * 1024 {
            score -= 4;
            tips.push((
                Icon::Sparkles,
                format!("Мусора: {}", t::fmt_bytes(junk)),
                Some(Page::Cleanup),
            ));
        }
        if startup_n > 20 {
            score -= 8;
            tips.push((
                Icon::Bolt,
                format!("В автозагрузке {startup_n} программ"),
                Some(Page::Startup),
            ));
        }
        let score = score.clamp(35, 100);
        let color = if score >= 85 {
            t::success()
        } else if score >= 65 {
            t::warning()
        } else {
            t::danger()
        };
        let rating = if score >= 85 {
            "Отлично"
        } else if score >= 65 {
            "Хорошо"
        } else {
            "Требует внимания"
        };
        tips.truncate(3);

        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                t::ring(
                    ui,
                    78.0,
                    score as f32 / 100.0,
                    color,
                    "",
                    &score.to_string(),
                );
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Состояние системы")
                            .font(t::bold(16.0))
                            .color(t::text()),
                    );
                    ui.label(RichText::new(rating).size(11.5).color(color));
                    ui.add_space(3.0);
                    if tips.is_empty() {
                        ui.label(
                            RichText::new("Проблем не найдено — система в хорошей форме.")
                                .size(11.5)
                                .color(t::muted()),
                        );
                    } else {
                        for (icon, text, page) in tips.iter() {
                            if t::button(ui, *icon, text, t::BtnKind::Link).clicked() {
                                if let Some(p) = page {
                                    self.page = *p;
                                }
                            }
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    t::pill(ui, &self.monitor.os_name(), t::muted());
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(truncate(&self.monitor.cpu_brand(), 26))
                                .size(10.5)
                                .color(t::faint()),
                        );
                        ui.label(
                            RichText::new(format!(
                                "диск {} из {}",
                                t::fmt_bytes(self.monitor.disk_total - self.monitor.disk_free),
                                t::fmt_bytes(self.monitor.disk_total)
                            ))
                            .size(10.5)
                            .color(t::faint()),
                        );
                    });
                });
            });
        });
    }

    fn start_disk_scan(&mut self) {
        if self.disk.busy {
            return;
        }
        self.disk.busy = true;
        self.disk.progress.store(0, Ordering::SeqCst);
        self.disk.cancel.store(false, Ordering::SeqCst);
        let (total, free) = diskusage::disk_space();
        self.disk.total = total;
        self.disk.used = total.saturating_sub(free);

        let roots: Vec<(String, PathBuf)> = vec![
            ("Windows".into(), PathBuf::from("C:/Windows")),
            ("Program Files".into(), PathBuf::from("C:/Program Files")),
            (
                "Program Files (x86)".into(),
                PathBuf::from("C:/Program Files (x86)"),
            ),
            ("ProgramData".into(), PathBuf::from("C:/ProgramData")),
            ("Пользователи".into(), PathBuf::from("C:/Users")),
        ];
        let p2 = self.disk.progress.clone();
        let cancel = self.disk.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.disk.rx = Some(rx);
        std::thread::spawn(move || {
            let prog = |b: u64| {
                p2.store(b, Ordering::Relaxed);
            };
            let slices = diskusage::scan(&roots, &cancel, &prog);
            let _ = tx.send(slices);
        });
    }

    fn disk_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.disk.busy;
        let used = self.disk.used;
        let total = self.disk.total;
        let scanned_now = self.disk.progress.load(Ordering::Relaxed);

        t::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                t::heading_icon(
                    ui,
                    Icon::Disk,
                    "Использование диска C:",
                    "Считает размеры системных папок",
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut start = false;
                    let mut cancel = false;
                    ui.add_enabled_ui(!busy, |ui| {
                        if t::button(
                            ui,
                            Icon::Search,
                            if busy {
                                "Сканирую…"
                            } else {
                                "Анализировать"
                            },
                            t::BtnKind::Primary,
                        )
                        .clicked()
                        {
                            start = true;
                        }
                    });
                    if busy {
                        if t::button_colored(ui, Icon::X, "Отмена", t::BtnKind::Link, t::muted())
                            .clicked()
                        {
                            cancel = true;
                        }
                        ui.spinner();
                    }
                    if start {
                        self.start_disk_scan();
                    }
                    if cancel {
                        self.disk.cancel.store(true, Ordering::SeqCst);
                    }
                });
            });
            if busy {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Сканирую… {} просмотрено",
                        t::fmt_bytes(scanned_now)
                    ))
                    .size(11.5)
                    .color(t::muted()),
                );
            }
            ui.add_space(8.0);
            let frac = if total > 0 {
                used as f32 / total as f32
            } else {
                0.0
            };
            let bar_w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 14.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, Rounding::same(7.0), t::stroke());
            let mut fill = rect;
            fill.set_width(rect.width() * frac.clamp(0.0, 1.0));
            p.rect_filled(fill, Rounding::same(7.0), t::accent());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Занято {} из {}",
                        t::fmt_bytes(used),
                        t::fmt_bytes(total)
                    ))
                    .size(11.5)
                    .color(t::text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Свободно {}",
                            t::fmt_bytes(total.saturating_sub(used))
                        ))
                        .size(11.5)
                        .color(t::success()),
                    );
                });
            });
        });

        ui.add_space(6.0);
        if let Some(slices) = self.disk.slices.clone() {
            let colors = [
                t::accent(),
                t::info(),
                t::success(),
                t::PURPLE,
                t::warning(),
                t::danger(),
            ];
            let sum: u64 = slices.iter().map(|s| s.bytes).sum();
            t::card().show(ui, |ui| {
                t::heading_icon(
                    ui,
                    Icon::Bars,
                    "Крупнейшие папки",
                    &format!("Просканировано {}", t::fmt_bytes(sum)),
                );
                ui.add_space(6.0);
                // stacked composition bar
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, Rounding::same(8.0), t::stroke());
                let denom = used.max(1) as f32;
                let mut x = rect.left();
                for (i, s) in slices.iter().enumerate() {
                    let w = rect.width() * (s.bytes as f32 / denom);
                    if w > 0.5 {
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(x, rect.top()),
                                Vec2::new(w, rect.height()),
                            ),
                            Rounding::same(2.0),
                            colors[i % colors.len()],
                        );
                    }
                    x += w;
                }
                ui.add_space(8.0);
                let max = slices.iter().map(|s| s.bytes).max().unwrap_or(1).max(1);
                let mut reveal: Option<PathBuf> = None;
                for (i, s) in slices.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().rect_filled(
                            dot.shrink(2.0),
                            Rounding::same(3.0),
                            colors[i % colors.len()],
                        );
                        ui.label(RichText::new(&s.label).size(12.5).color(t::text()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if t::button_colored(
                                ui,
                                Icon::Folder,
                                "Открыть",
                                t::BtnKind::Link,
                                t::muted(),
                            )
                            .clicked()
                            {
                                reveal = Some(s.path.clone());
                            }
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("{:.0}%", s.bytes as f32 / denom * 100.0))
                                    .size(11.0)
                                    .color(t::muted()),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(t::fmt_bytes(s.bytes))
                                    .size(12.0)
                                    .color(t::text()),
                            );
                        });
                    });
                    let w = ui.available_width() * (s.bytes as f32 / max as f32);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 4.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, Rounding::same(2.0), colors[i % colors.len()]);
                    ui.add_space(4.0);
                }
                if used > sum {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().rect_filled(
                            dot.shrink(2.0),
                            Rounding::same(3.0),
                            t::stroke_hi(),
                        );
                        ui.label(
                            RichText::new("Прочее (pagefile, системные файлы, скрытые папки)")
                                .size(11.5)
                                .color(t::muted()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(t::fmt_bytes(used - sum))
                                    .size(12.0)
                                    .color(t::muted()),
                            );
                        });
                    });
                }
                if let Some(p) = reveal {
                    let _ = std::process::Command::new("explorer").arg(p).spawn();
                }
            });
        } else if !busy {
            t::card().show(ui, |ui| {
                t::empty_state(
                    ui,
                    Icon::Disk,
                    "Пока не анализировали",
                    "Нажмите «Анализировать» — покажем, какие папки занимают место",
                );
            });
        }
    }

    // ---------------- shredder ----------------

    fn add_shred_paths(&mut self, paths: Vec<PathBuf>) {
        if self.shred.busy {
            return;
        }
        let (files, skipped) = shredder::collect_files(&paths);
        self.shred.skipped += skipped;
        for f in files {
            if !self.shred.files.contains(&f) {
                self.shred.files.push(f);
            }
        }
    }

    fn start_shred(&mut self) {
        if self.shred.busy || self.shred.files.is_empty() {
            return;
        }
        let total = self
            .shred
            .files
            .iter()
            .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
            .sum();
        let files = self.shred.files.clone();
        let control = shredder::ShredControl::new();
        let done = control.done.clone();
        let cancel = control.cancel.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let report = shredder::shred(&files, &control);
            let _ = tx.send(report);
        });
        self.shred.busy = true;
        self.shred.total = total;
        self.shred.done = done;
        self.shred.cancel = cancel;
        self.shred.rx = Some(rx);
        self.shred.confirm = false;
    }

    fn shredder_page(&mut self, ui: &mut egui::Ui) {
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_shred_paths(dropped);
        }
        let busy = self.shred.busy;
        let count = self.shred.files.len();
        let total: u64 = self
            .shred
            .files
            .iter()
            .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
            .sum();

        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if t::button(ui, Icon::Folder, "Выбрать файлы", t::BtnKind::Ghost).clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new()
                        .set_title("Файлы для безвозвратного удаления")
                        .pick_files()
                    {
                        self.add_shred_paths(paths);
                    }
                }
                if count > 0
                    && t::button_colored(
                        ui,
                        Icon::Trash,
                        "Уничтожить",
                        t::BtnKind::Ghost,
                        t::danger(),
                    )
                    .clicked()
                {
                    self.shred.confirm = true;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if busy {
                    ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                    ui.label(RichText::new("Уничтожение…").size(11.5).color(t::muted()));
                } else if count > 0 {
                    ui.label(
                        RichText::new(format!("{count} файлов · {}", t::fmt_bytes(total)))
                            .size(11.0)
                            .color(t::muted()),
                    );
                }
            });
        });
        ui.add_space(12.0);

        if busy {
            let done = self.shred.done.load(Ordering::Relaxed);
            let frac = if self.shred.total == 0 {
                0.0
            } else {
                (done as f32 / self.shred.total as f32).clamp(0.0, 1.0)
            };
            t::card().show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Перезаписано {} из {}",
                        t::fmt_bytes(done),
                        t::fmt_bytes(self.shred.total)
                    ))
                    .size(12.0)
                    .color(t::text()),
                );
                ui.add_space(8.0);
                ui.add(
                    egui::ProgressBar::new(frac)
                        .fill(t::accent())
                        .desired_height(14.0),
                );
                ui.add_space(8.0);
                if t::button(ui, Icon::X, "Отмена", t::BtnKind::Ghost).clicked() {
                    self.shred.cancel.store(true, Ordering::SeqCst);
                }
            });
        } else if count == 0 {
            t::card().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    ui.label(
                        RichText::new("Перетащи файлы сюда")
                            .font(t::bold(18.0))
                            .color(t::text()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Или нажми «Выбрать файлы». Содержимое будет перезаписано случайными данными и удалено.",
                        )
                        .size(11.5)
                        .color(t::muted()),
                    );
                    ui.add_space(28.0);
                });
            });
        } else {
            let mut remove = None;
            t::card().show(ui, |ui| {
                t::heading_icon(
                    ui,
                    Icon::Trash,
                    "Файлы к уничтожению",
                    "Будут перезаписаны один раз, переименованы и удалены",
                );
                ui.add_space(6.0);
                for (i, path) in self.shred.files.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(truncate(&name, 64))
                                .size(12.0)
                                .color(t::text()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if t::button(ui, Icon::X, "", t::BtnKind::Link).clicked() {
                                remove = Some(i);
                            }
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(t::fmt_bytes(size))
                                    .size(10.5)
                                    .color(t::muted()),
                            );
                        });
                    });
                    if i + 1 < count {
                        t::divider(ui);
                    }
                }
            });
            if let Some(i) = remove {
                self.shred.files.remove(i);
            }
        }

        if self.shred.skipped > 0 {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Папки и ссылки пропущены: {}", self.shred.skipped))
                    .size(10.5)
                    .color(t::faint()),
            );
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Важно: на SSD и дисках с копированием при записи гарантировать физическую перезапись нельзя — используй полное шифрование диска для чувствительных данных.",
            )
            .size(10.5)
            .color(t::faint()),
        );

        if self.shred.confirm {
            let mut cancel = false;
            let mut confirm = false;
            egui::Window::new("Безвозвратное удаление")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    ui.set_width(420.0);
                    ui.label(
                        RichText::new(format!("Уничтожить файлов: {count}?"))
                            .font(t::bold(16.0))
                            .color(t::text()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Будет перезаписано {} случайными данными. Восстановление невозможно.",
                            t::fmt_bytes(total)
                        ))
                        .size(11.5)
                        .color(t::muted()),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if t::button(ui, Icon::X, "Отмена", t::BtnKind::Ghost).clicked() {
                            cancel = true;
                        }
                        if t::button_colored(
                            ui,
                            Icon::Trash,
                            "Уничтожить",
                            t::BtnKind::Ghost,
                            t::danger(),
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                    });
                });
            if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                cancel = true;
            }
            if confirm {
                self.start_shred();
            } else if cancel {
                self.shred.confirm = false;
            }
        }
    }

    // ---------------- programs ----------------

    fn start_programs_load(&mut self) {
        if self.programs.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(uninstaller::list_apps());
        });
        self.programs.rx = Some(rx);
        self.programs.loading = true;
    }

    fn programs_page(&mut self, ui: &mut egui::Ui) {
        if self.programs.apps.is_none() && self.programs.rx.is_none() {
            self.start_programs_load();
        }
        let loading = self.programs.loading;
        let apps = self.programs.apps.take().unwrap_or_default();
        let total = apps.len();
        let q = self.programs.filter.trim().to_lowercase();
        let filtered: Vec<&InstalledApp> = apps
            .iter()
            .filter(|a| {
                q.is_empty()
                    || a.name.to_lowercase().contains(&q)
                    || a.publisher.to_lowercase().contains(&q)
            })
            .collect();
        let mut refresh = false;
        let mut request: Option<InstalledApp> = None;

        t::card().show(ui, |ui| {
            let subtitle = if loading && total == 0 {
                "Загрузка списка из реестра…".to_string()
            } else {
                format!("{total} шт · штатный деинсталлятор Windows")
            };
            ui.horizontal(|ui| {
                t::heading_icon(ui, Icon::Package, "Установленные программы", &subtitle);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if loading {
                        ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                        ui.label(RichText::new("Загрузка…").size(11.0).color(t::muted()));
                    }
                    if let Some(name) = &self.uninstalling {
                        ui.add(egui::Spinner::new().size(14.0).color(t::accent()));
                        ui.label(
                            RichText::new(format!("Удаление «{}»…", truncate(name, 28)))
                                .size(11.0)
                                .color(t::muted()),
                        );
                    }
                    if t::button(ui, Icon::Refresh, "Обновить", t::BtnKind::Ghost).clicked()
                    {
                        refresh = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.programs.filter)
                        .hint_text("Поиск по названию или издателю…")
                        .desired_width(300.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    t::pill(ui, &format!("{} найдено", filtered.len()), t::info());
                });
            });
            ui.add_space(4.0);
            t::divider(ui);

            if apps.is_empty() {
                t::empty_state(
                    ui,
                    Icon::Package,
                    "Список пуст",
                    "Не удалось прочитать реестр установленных программ",
                );
            }

            ScrollArea::vertical()
                .max_height(520.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for a in filtered.iter().copied() {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&a.name).size(13.0).color(t::text()));
                                let mut meta: Vec<String> = Vec::new();
                                if !a.version.is_empty() {
                                    meta.push(a.version.clone());
                                }
                                if !a.publisher.is_empty() {
                                    meta.push(a.publisher.clone());
                                }
                                if let Some(d) = &a.install_date {
                                    if d.len() == 8 {
                                        meta.push(format!(
                                            "{}.{}.{}",
                                            &d[0..4],
                                            &d[4..6],
                                            &d[6..8]
                                        ));
                                    }
                                }
                                ui.label(
                                    RichText::new(truncate(&meta.join(" · "), 70))
                                        .size(10.5)
                                        .color(t::faint()),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if a.uninstall_string.is_some() {
                                    if t::button_colored(
                                        ui,
                                        Icon::Trash,
                                        "Удалить",
                                        t::BtnKind::Link,
                                        t::danger(),
                                    )
                                    .clicked()
                                    {
                                        request = Some((*a).clone());
                                    }
                                }
                                if a.install_location.is_some()
                                    && t::button_colored(
                                        ui,
                                        Icon::Folder,
                                        "Папка",
                                        t::BtnKind::Link,
                                        t::muted(),
                                    )
                                    .clicked()
                                {
                                    uninstaller::open_location(a);
                                }
                                if let Some(sz) = a.size_bytes {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(t::fmt_bytes(sz))
                                            .size(11.0)
                                            .color(t::muted()),
                                    );
                                }
                                ui.add_space(6.0);
                                let color = if a.scope == "HKCU" {
                                    t::info()
                                } else {
                                    t::muted()
                                };
                                t::pill(ui, &a.scope, color);
                            });
                        });
                        t::divider(ui);
                    }
                });
        });

        if refresh {
            self.start_programs_load();
        }
        self.programs.apps = Some(apps);
        if let Some(app) = request {
            self.pending_uninstall = Some(app);
        }
        self.uninstall_modal(ui.ctx());
    }

    fn uninstall_modal(&mut self, ctx: &egui::Context) {
        let Some(app) = self.pending_uninstall.clone() else {
            return;
        };
        let mut cancel = false;
        let mut confirm = false;
        egui::Window::new("Удаление программы")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(390.0);
                ui.label(
                    RichText::new(format!("Удалить «{}»?", app.name))
                        .font(t::bold(16.0))
                        .color(t::text()),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if uninstaller::is_silent(&app) {
                        "Будет выполнен тихий деинсталлятор — программа удалится без мастера."
                    } else {
                        "Откроется штатный деинсталлятор. Следуй шагам мастера, чтобы завершить удаление."
                    })
                    .size(11.5)
                    .color(t::muted()),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Если приложение запущено, закрой его — иначе деинсталлятор может отменить удаление.",
                    )
                    .size(10.5)
                    .color(t::warning()),
                );
                if !app.publisher.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Издатель: {}", app.publisher))
                            .size(10.5)
                            .color(t::faint()),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if t::button(ui, Icon::X, "Отмена", t::BtnKind::Ghost).clicked() {
                        cancel = true;
                    }
                    if t::button_colored(ui, Icon::Trash, "Удалить", t::BtnKind::Ghost, t::danger())
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }

        if confirm {
            let app2 = app.clone();
            match uninstaller::spawn_uninstall(app2.clone()) {
                Ok(rx) => {
                    self.uninstall_rx = Some(rx);
                    self.uninstalling = Some(app2.name.clone());
                    self.pending_uninstall = None;
                    self.notify(format!("Запущено удаление «{}»", app2.name), true);
                }
                Err(e) => {
                    self.notify(e, false);
                    self.pending_uninstall = None;
                }
            }
        } else if cancel {
            self.pending_uninstall = None;
        }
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
        // privacy scan / clean channels
        let mut pscan = None;
        if let Some(rx) = &self.privacy.scan_rx {
            if let Ok(v) = rx.try_recv() {
                pscan = Some(v);
            }
        }
        if let Some(v) = pscan {
            self.privacy.scan = Some(v);
            self.privacy.scan_rx = None;
        }
        let mut pclean = None;
        if let Some(rx) = &self.privacy.clean_rx {
            if let Ok(v) = rx.try_recv() {
                pclean = Some(v);
            }
        }
        if let Some(rep) = pclean {
            let mut msg = format!(
                "Приватность: удалено {} файлов · {}",
                rep.deleted_files,
                t::fmt_bytes(rep.freed_bytes)
            );
            if !rep.notes.is_empty() {
                msg.push_str(" · ");
                msg.push_str(&rep.notes.join(" · "));
            }
            if rep.errors > 0 {
                msg.push_str(&format!(" · ошибок: {}", rep.errors));
            }
            let ok = rep.errors == 0;
            self.privacy.last_report = Some(rep);
            self.privacy.clean_rx = None;
            self.notify(msg, ok);
            self.start_privacy_scan();
        }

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

        // disk channel
        let mut dres = None;
        if let Some(rx) = &self.disk.rx {
            if let Ok(v) = rx.try_recv() {
                dres = Some(v);
            }
        }
        if let Some(v) = dres {
            self.disk.slices = Some(v);
            self.disk.busy = false;
            self.disk.rx = None;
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

        let mut ac = None;
        if let Some(rx) = &self.autoclean_rx {
            if let Ok(r) = rx.try_recv() {
                ac = Some(r);
            }
        }
        if let Some(r) = ac {
            self.autoclean_rx = None;
            self.notify(
                format!(
                    "Автоочистка: освобождено {} · {} файлов",
                    t::fmt_bytes(r.freed_bytes),
                    r.deleted_files
                ),
                true,
            );
        }

        // updates channel
        let mut umsgs = Vec::new();
        if let Some(rx) = &self.updates.rx {
            while let Ok(m) = rx.try_recv() {
                umsgs.push(m);
            }
        }
        for m in umsgs {
            self.updates.rx = None;
            match m {
                UpdMsg::Listed(Ok(v)) => {
                    self.updates.items = Some(v);
                    self.updates.error = None;
                    self.updates.job = None;
                    self.updates.checked = Some(Instant::now());
                }
                UpdMsg::Listed(Err(e)) => {
                    self.updates.error = Some(e);
                    self.updates.job = None;
                }
                UpdMsg::Installed(Ok(()), label) => {
                    self.notify(format!("Обновлено: {label}"), true);
                    self.updates.items = None;
                    self.updates.job = None;
                    self.start_update_check();
                }
                UpdMsg::Installed(Err(e), label) => {
                    self.notify(format!("Не удалось обновить {label}: {e}"), false);
                    self.updates.job = None;
                }
            }
        }

        // programs list channel (background registry scan)
        let mut papps = None;
        if let Some(rx) = &self.programs.rx {
            if let Ok(list) = rx.try_recv() {
                papps = Some(list);
            }
        }
        if let Some(list) = papps {
            self.programs.apps = Some(list);
            self.programs.rx = None;
            self.programs.loading = false;
        }

        // optimize channel
        let mut omsg = None;
        if let Some(rx) = &self.optimize.rx {
            if let Ok(m) = rx.try_recv() {
                omsg = Some(m);
            }
        }
        if let Some((label, res)) = omsg {
            self.optimize.rx = None;
            self.optimize.busy = None;
            match res {
                Ok(msg) => self.notify(format!("{label}: {msg}"), true),
                Err(e) => self.notify(format!("{label}: {e}"), false),
            }
            self.refresh_optimize();
        }

        // uninstaller channel
        let mut ures = None;
        if let Some(rx) = &self.uninstall_rx {
            if let Ok(m) = rx.try_recv() {
                ures = Some(m);
            }
        }
        if let Some(res) = ures {
            self.uninstall_rx = None;
            let name = self
                .uninstalling
                .take()
                .unwrap_or_else(|| "программа".to_string());
            match res {
                Ok(()) => {
                    self.notify(format!("«{name}» удалена"), true);
                    self.programs.apps = None;
                }
                Err(e) => self.notify(format!("Удаление «{name}»: {e}"), false),
            }
        }

        // shredder channel
        let mut sres = None;
        if let Some(rx) = &self.shred.rx {
            if let Ok(r) = rx.try_recv() {
                sres = Some(r);
            }
        }
        if let Some(rep) = sres {
            self.shred.rx = None;
            self.shred.busy = false;
            let ok = rep.errors.is_empty();
            let mut msg = format!(
                "Уничтожено файлов: {} · {}",
                rep.files,
                t::fmt_bytes(rep.bytes)
            );
            if let Some(first) = rep.errors.first() {
                msg.push_str(&format!(" · ошибок: {} ({first})", rep.errors.len()));
            }
            self.notify(msg, ok);
            self.shred.files.clear();
            self.shred.total = 0;
            self.shred.done = Arc::new(AtomicU64::new(0));
            self.shred.cancel = Arc::new(AtomicBool::new(false));
            self.shred.skipped = 0;
        }

        // self-update channel
        let mut smsg = None;
        if let Some(rx) = &self.self_upd.rx {
            if let Ok(m) = rx.try_recv() {
                smsg = Some(m);
            }
        }
        if let Some(m) = smsg {
            self.self_upd.rx = None;
            match m {
                SelfUpdMsg::Checked(Ok(info)) => {
                    self.self_upd.busy_check = false;
                    self.self_upd.checked = true;
                    self.self_upd.info = Some(info);
                }
                SelfUpdMsg::Checked(Err(e)) => {
                    self.self_upd.busy_check = false;
                    self.self_upd.error = Some(e);
                }
                SelfUpdMsg::Downloaded(Ok(path)) => {
                    self.self_upd.downloading = false;
                    self.self_upd.installer = Some(path);
                    self.notify("Установщик скачан — можно запускать", true);
                }
                SelfUpdMsg::Downloaded(Err(e)) => {
                    self.self_upd.downloading = false;
                    self.notify(format!("Скачивание обновления: {e}"), false);
                }
            }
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
        self.poll_report();

        let design = t::is_design();
        egui::SidePanel::left("sidebar")
            .exact_width(if design { 224.0 } else { 222.0 })
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(t::sidebar())
                    .inner_margin(if design {
                        egui::Margin::ZERO
                    } else {
                        egui::Margin::symmetric(14.0, 16.0)
                    }),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(t::bg()).inner_margin(if design {
                egui::Margin {
                    left: 31.0,
                    right: 35.0,
                    top: 18.0,
                    bottom: 20.0,
                }
            } else {
                egui::Margin::symmetric(26.0, 18.0)
            }))
            .show(ctx, |ui| self.central(ui));

        if let Some((msg, at, ok)) = &self.toast {
            if at.elapsed() < Duration::from_secs(5) {
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-26.0, -22.0))
                    .show(ctx, |ui| {
                        egui::Frame::none()
                            .fill(t::card_fill_hi())
                            .stroke(Stroke::new(
                                1.0_f32,
                                if *ok {
                                    t::success().gamma_multiply(0.5)
                                } else {
                                    t::danger().gamma_multiply(0.5)
                                },
                            ))
                            .rounding(Rounding::same(12.0))
                            .inner_margin(egui::Margin::symmetric(16.0, 11.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).size(12.0).color(if *ok {
                                    t::text()
                                } else {
                                    t::danger()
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

fn ago(d: Duration) -> String {
    let s = d.as_secs();
    if s < 5 {
        "только что".to_string()
    } else if s < 60 {
        format!("{s} с назад")
    } else if s < 3_600 {
        format!("{} мин назад", s / 60)
    } else {
        format!("{} ч назад", s / 3_600)
    }
}

fn opt_row(ui: &mut egui::Ui, title: &str, desc: &str, on: Option<bool>, action: &str) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(13.0).color(t::text()));
            ui.label(
                RichText::new(truncate(desc, 92))
                    .size(10.8)
                    .color(t::faint()),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if t::button(ui, Icon::Gear, action, t::BtnKind::Ghost).clicked() {
                clicked = true;
            }
            ui.add_space(6.0);
            match on {
                Some(true) => t::pill(ui, "включено", t::success()),
                Some(false) => t::pill(ui, "выключено", t::muted()),
                None => t::pill(ui, "неизвестно", t::faint()),
            }
        });
    });
    ui.add_space(2.0);
    clicked
}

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
            ui.label(RichText::new(title).size(12.0).color(t::muted()));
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
            t::ring(ui, 100.0, pct / 100.0, color, "", &format!("{pct:.0}%"));
        });
        ui.add_space(2.0);
        if !history.is_empty() {
            t::sparkline(ui, Vec2::new(ui.available_width(), 26.0), history, color);
        } else {
            ui.add_space(26.0);
        }
        ui.add_space(2.0);
        ui.label(RichText::new(value).size(11.5).color(t::muted()));
    });
}

fn load_color(v: f32) -> Color32 {
    if v < 50.0 {
        t::success()
    } else if v < 80.0 {
        t::warning()
    } else {
        t::danger()
    }
}

/// Icon for a cleanup category card.
fn cat_icon(id: &str) -> Icon {
    match id {
        "user_temp" => Icon::Folder,
        "windows_temp" => Icon::Gear,
        "thumb_cache" => Icon::Image,
        "d3d_cache" => Icon::Chip,
        "chrome_cache" | "edge_cache" => Icon::Globe,
        "crash_dumps" => Icon::Warning,
        "windows_update" => Icon::Download,
        "old_installers" => Icon::Package,
        _ => Icon::Trash,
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
