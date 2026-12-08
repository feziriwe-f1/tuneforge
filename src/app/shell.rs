//! Atelier shell. Legacy shells are deliberately not routed through these widgets.
use super::*;

const GROUPS: &[(&str, &[Page])] = &[
    (
        "РАБОЧИЙ СТОЛ",
        &[Page::Dashboard, Page::Optimize, Page::Processes],
    ),
    (
        "ОБСЛУЖИВАНИЕ",
        &[
            Page::Cleanup,
            Page::Privacy,
            Page::Disk,
            Page::Files,
            Page::Shredder,
        ],
    ),
    ("ПРОГРАММЫ", &[Page::Programs, Page::Updates, Page::Startup]),
    ("ПРИЛОЖЕНИЕ", &[Page::Settings, Page::About]),
];

impl TuneForgeApp {
    pub(super) fn atelier_nav(&mut self, ui: &mut egui::Ui) {
        let gold = t::accent();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(39.), Sense::hover());
            let p = ui.painter();
            let at = |x: f32, y: f32| r.min + Vec2::new(x, y);
            for (a, b) in [
                ((2., 29.), (16., 6.)),
                ((10., 32.), (25., 7.)),
                ((20., 32.), (35., 7.)),
                ((10., 20.), (27., 20.)),
            ] {
                p.line_segment([at(a.0, a.1), at(b.0, b.1)], Stroke::new(2.0_f32, gold));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                ui.label(
                    RichText::new("TuneForge")
                        .font(t::bold(22.))
                        .color(Color32::from_rgb(245, 239, 223)),
                );
                ui.label(RichText::new("A T E L I E R").size(10.).color(gold));
            });
        });
        ui.add_space(12.);
        t::divider(ui);
        let h = (ui.available_height() - 67.).max(80.);
        ScrollArea::vertical()
            .id_salt("atelier-navigation")
            .max_height(h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for &(name, pages) in GROUPS {
                    ui.add_space(11.);
                    ui.label(
                        RichText::new(name)
                            .size(10.)
                            .extra_letter_spacing(1.0)
                            .color(Color32::from_rgb(180, 173, 157)),
                    );
                    ui.add_space(3.);
                    for &page in pages {
                        if t::nav_item(ui, page.icon(), page.label(), self.page == page).clicked() {
                            self.page = page;
                        }
                    }
                }
            });
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                RichText::new(concat!("TUNEFORGE   /   ", env!("CARGO_PKG_VERSION")))
                    .size(10.)
                    .extra_letter_spacing(0.8)
                    .color(t::MUTED),
            );
            ui.add_enabled_ui(self.ram_rx.is_none(), |ui| {
                if t::button_wide(ui, Icon::Bolt, "Ускорить RAM", t::BtnKind::Ghost).clicked()
                {
                    self.boost_ram();
                }
            });
        });
    }

    pub(super) fn atelier_header(&self, ui: &mut egui::Ui) {
        let section = GROUPS
            .iter()
            .find(|(_, pages)| pages.contains(&self.page))
            .map_or("", |g| g.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("ATELIER    /    {section}"))
                    .size(10.5)
                    .extra_letter_spacing(1.1)
                    .color(t::accent()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let seconds = self.monitor.uptime();
                ui.label(
                    RichText::new(format!(
                        "{}   ·   В работе {} ч {} мин",
                        self.monitor.host_name(),
                        seconds / 3600,
                        seconds % 3600 / 60
                    ))
                    .size(11.)
                    .color(t::MUTED),
                );
            });
        });
        ui.add_space(3.);
        ui.label(
            RichText::new(self.page.label())
                .size(34.)
                .color(Color32::from_rgb(244, 239, 226)),
        );
        ui.label(
            RichText::new(self.page.subtitle())
                .size(13.)
                .color(t::MUTED),
        );
        ui.add_space(5.);
        t::divider(ui);
    }
}

/// Scaled miniature of the navigation, instrument and content surfaces.
/// The whole preview is vector geometry; it stays sharp at Windows DPI scales.
pub(super) fn theme_swatch(
    ui: &mut egui::Ui,
    id: t::ThemeId,
    primary: Color32,
    secondary: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 55.), Sense::hover());
    let bg = t::palette_of(id).bg;
    let dim = t::palette_of(id).muted;
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6., bg);
    p.rect_stroke(rect, 6., Stroke::new(1.0_f32, primary.gamma_multiply(0.45)));
    let pt = |x: f32, y: f32| rect.min + Vec2::new(x * rect.width(), y * rect.height());
    p.line_segment(
        [pt(0.22, 0.12), pt(0.22, 0.88)],
        Stroke::new(1.0_f32, primary.gamma_multiply(0.5)),
    );
    for (y, c) in [(0.25, primary), (0.46, dim), (0.65, dim)] {
        p.line_segment([pt(0.055, y), pt(0.15, y)], Stroke::new(2.0_f32, c));
    }
    p.circle_stroke(pt(0.43, 0.5), 13., Stroke::new(2.5_f32, primary));
    p.circle_filled(pt(0.43, 0.5), 3., secondary);
    for (y, w, c) in [
        (0.32, 0.88, primary),
        (0.53, 0.80, secondary),
        (0.71, 0.91, dim),
    ] {
        p.line_segment([pt(0.61, y), pt(w, y)], Stroke::new(2.0_f32, c));
    }
}

#[test]
fn atelier_navigation_exposes_each_tool_once() {
    let all = [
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
        Page::Settings,
        Page::About,
    ];
    let routes: Vec<_> = GROUPS.iter().flat_map(|g| g.1.iter().copied()).collect();
    assert_eq!(routes.len(), all.len());
    for p in all {
        assert_eq!(
            routes.iter().filter(|&&v| v == p).count(),
            1,
            "{}",
            p.label()
        );
    }
}
