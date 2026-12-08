//! Native shell for the three SVG-authored designs.
//!
//! The artwork in `assets/themes/TuneForge-{Alloy,Pulse,Ember}.svg` defines a
//! command bar over a 224 px rail and one content board. The system title bar
//! replaces the artwork's drawn bar, so this module renders the wordmark,
//! grouped navigation, live page heading and breadcrumb as real widgets. Every
//! page, metric and action stays interactive, and the app never paints a
//! second title bar.
use super::*;

/// Shared inner rail gutter. The rail background still reaches the window
/// edge; only its content is inset, identically in Alloy, Pulse and Ember.
pub(super) const RAIL_PAD: f32 = 16.0;

struct NavItem(&'static str, Page, Icon);
struct NavGroup(&'static str, &'static [NavItem]);

const GROUPS: &[NavGroup] = &[
    NavGroup(
        "МОНИТОРИНГ",
        &[
            NavItem("Обзор", Page::Dashboard, Icon::Gauge),
            NavItem("Процессы", Page::Processes, Icon::Bars),
        ],
    ),
    NavGroup(
        "ОБСЛУЖИВАНИЕ",
        &[
            NavItem("Очистка", Page::Cleanup, Icon::Sparkles),
            NavItem("Оптимизация", Page::Optimize, Icon::Chip),
            NavItem("Диск и файлы", Page::Disk, Icon::Disk),
            NavItem("Крупные файлы", Page::Files, Icon::Folder),
            NavItem("Автозагрузка", Page::Startup, Icon::Bolt),
            NavItem("Приватность", Page::Privacy, Icon::Shield),
            NavItem("Шредер", Page::Shredder, Icon::Trash),
        ],
    ),
    NavGroup(
        "ПРОГРАММЫ",
        &[
            NavItem("Программы", Page::Programs, Icon::Package),
            NavItem("Обновления", Page::Updates, Icon::Download),
        ],
    ),
    NavGroup(
        "ПРИЛОЖЕНИЕ",
        &[
            NavItem("Настройки", Page::Settings, Icon::Gear),
            NavItem("О программе", Page::About, Icon::Info),
        ],
    ),
];

/// One nav row, drawn with the SVG's 3 px signal bar and exact 38 px pitch.
fn nav_row(ui: &mut egui::Ui, item: &NavItem, selected: bool) -> Response {
    let h = if ui.available_height() < 620.0 {
        34.0
    } else {
        38.0
    };
    let (slot, slot_resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    // The SVG rail insets every 196 px pill by 14 px inside the 224 px rail.
    let rect = Rect::from_min_size(
        pos2(slot.left() + RAIL_PAD, slot.top()),
        Vec2::new((slot.width() - RAIL_PAD * 2.0).max(40.0), h),
    );
    let resp = ui.interact(rect, slot_resp.id.with("nav-row"), Sense::click());
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, Rounding::same(8.0), t::accent_soft());
        p.rect_filled(
            Rect::from_min_size(
                pos2(rect.left(), rect.center().y - 12.0),
                Vec2::new(3.0, 24.0),
            ),
            Rounding::same(1.5),
            t::accent(),
        );
    } else if hover > 0.0 {
        let wash = if t::is_light() {
            Color32::from_black_alpha((9.0 * hover) as u8)
        } else {
            Color32::from_white_alpha((9.0 * hover) as u8)
        };
        p.rect_filled(rect, Rounding::same(8.0), wash);
    }
    let fg = if selected {
        t::accent()
    } else if resp.hovered() {
        t::text()
    } else {
        t::muted()
    };
    icons::paint(
        p,
        Rect::from_center_size(pos2(rect.left() + 19.0, rect.center().y), Vec2::splat(17.0)),
        item.2,
        fg,
    );
    let galley = p.layout_no_wrap(item.0.to_owned(), FontId::proportional(13.5), fg);
    p.galley(
        pos2(rect.left() + 39.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl TuneForgeApp {
    /// Rail used by Alloy/Pulse/Ember: brand block, grouped live navigation,
    /// then the shared RAM action and local-diagnostics footer.
    pub(super) fn design_nav(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.add_space(RAIL_PAD);
            let (tile, _) = ui.allocate_exact_size(Vec2::splat(39.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(tile, Rounding::same(10.0), t::accent());
            p.text(
                tile.center(),
                Align2::CENTER_CENTER,
                "TF",
                t::bold(15.0),
                t::on_accent(),
            );
            ui.add_space(11.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("TuneForge")
                        .font(t::bold(20.0))
                        .color(t::text()),
                );
                ui.label(
                    RichText::new(t::design_name())
                        .size(11.0)
                        .extra_letter_spacing(0.9)
                        .color(t::muted()),
                );
            });
        });
        ui.add_space(14.0);

        let footer_h = 132.0;
        let nav_h = (ui.available_height() - footer_h).max(120.0);
        ScrollArea::vertical()
            .id_salt("design-navigation")
            .max_height(nav_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
                ui.add_space(2.0);
                for group in GROUPS {
                    ui.add_space(9.0);
                    ui.horizontal(|ui| {
                        ui.add_space(RAIL_PAD);
                        ui.label(
                            RichText::new(group.0)
                                .size(10.5)
                                .extra_letter_spacing(0.8)
                                .color(t::muted()),
                        );
                    });
                    ui.add_space(3.0);
                    for item in group.1 {
                        if nav_row(ui, item, self.page == item.1).clicked() {
                            self.page = item.1;
                        }
                    }
                }
            });

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(RAIL_PAD);
                ui.label(
                    RichText::new(format!(
                        "v{}  /  {}",
                        env!("CARGO_PKG_VERSION"),
                        t::design_name()
                    ))
                    .size(11.0)
                    .color(t::muted()),
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(RAIL_PAD);
                ui.label(
                    RichText::new("Локальная диагностика")
                        .size(11.0)
                        .color(t::muted()),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(RAIL_PAD);
                let (rule, _) = ui.allocate_exact_size(
                    Vec2::new((ui.available_width() - RAIL_PAD).max(10.0), 1.0),
                    Sense::hover(),
                );
                ui.painter().line_segment(
                    [rule.left_center(), rule.right_center()],
                    Stroke::new(1.0_f32, t::stroke()),
                );
            });
            ui.add_space(8.0);
            let boosting = self.ram_rx.is_some();
            ui.horizontal(|ui| {
                ui.add_space(RAIL_PAD);
                ui.add_enabled_ui(!boosting, |ui| {
                    let label = if boosting {
                        "Оптимизация…"
                    } else {
                        "Ускорить RAM"
                    };
                    if t::button_sized(
                        ui,
                        Icon::Bolt,
                        label,
                        t::BtnKind::Ghost,
                        224.0 - RAIL_PAD * 2.0,
                    )
                    .clicked()
                    {
                        self.boost_ram();
                    }
                });
            });
            ui.add_space(8.0);
        });
    }

    /// Shared page heading: rail section eyebrow, design hero or page name,
    /// subtitle and a live badge on the dashboard. Sized to the SVG's 32 px
    /// display type and 15 px deck.
    pub(super) fn design_header(&self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 104.0), Sense::hover());
        let p = ui.painter();
        let section = GROUPS
            .iter()
            .find(|g| g.1.iter().any(|i| i.1 == self.page))
            .map_or("", |g| g.0);
        let eyebrow = format!("РАБОЧИЙ СТОЛ  /  {section}");
        p.text(
            pos2(rect.left(), rect.top() + 8.0),
            Align2::LEFT_CENTER,
            eyebrow,
            FontId::proportional(12.0),
            t::muted(),
        );

        // Right-hand badge: live-data promise on the dashboard, host/uptime
        // elsewhere so the top edge never looks empty.
        if self.page == Page::Dashboard {
            let label = "В РЕАЛЬНОМ ВРЕМЕНИ";
            let galley =
                p.layout_no_wrap(label.to_owned(), FontId::proportional(12.0), t::accent());
            let pill = Rect::from_min_size(
                pos2(rect.right() - galley.size().x - 32.0, rect.top() + 3.0),
                Vec2::new(galley.size().x + 32.0, 28.0),
            );
            p.rect_filled(pill, Rounding::same(14.0), t::accent_soft());
            p.galley(pill.center() - galley.size() / 2.0, galley, t::accent());
        } else {
            let secs = self.monitor.uptime();
            let meta = format!(
                "{}   ·   В работе {} ч {} мин",
                self.monitor.host_name(),
                secs / 3600,
                secs % 3600 / 60
            );
            p.text(
                pos2(rect.right(), rect.top() + 8.0),
                Align2::RIGHT_CENTER,
                meta,
                FontId::proportional(11.0),
                t::muted(),
            );
        }

        let title = if self.page == Page::Dashboard {
            t::dashboard_title().unwrap_or(self.page.label())
        } else {
            self.page.label()
        };
        let subtitle = if self.page == Page::Dashboard {
            t::dashboard_subtitle().unwrap_or(self.page.subtitle())
        } else {
            self.page.subtitle()
        };
        p.text(
            pos2(rect.left(), rect.top() + 30.0),
            Align2::LEFT_TOP,
            title,
            t::bold(32.0),
            t::text(),
        );
        p.text(
            pos2(rect.left(), rect.top() + 74.0),
            Align2::LEFT_TOP,
            subtitle,
            FontId::proportional(15.0),
            t::muted(),
        );
        ui.add_space(4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_navigation_route_appears_exactly_once() {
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
        let routes: Vec<Page> = GROUPS
            .iter()
            .flat_map(|g| g.1.iter().map(|i| i.1))
            .collect();
        assert_eq!(routes.len(), all.len());
        for page in all {
            assert_eq!(
                routes.iter().filter(|&&p| p == page).count(),
                1,
                "{}",
                page.label()
            );
        }
    }

    #[test]
    fn every_group_is_named_and_non_empty() {
        for group in GROUPS {
            assert!(!group.0.is_empty());
            assert!(!group.1.is_empty());
        }
    }

    /// Real page geometry at the minimum and normal window sizes: the rail
    /// background reaches the edge, every piece of rail content starts at the
    /// shared 16 px gutter, the breadcrumb survives, and no second title bar is
    /// painted by the app.
    #[test]
    fn rail_gutter_is_uniform_and_native_titlebar_is_kept() {
        let _g = t::test_lock();
        for theme in [t::ThemeId::Alloy, t::ThemeId::Pulse, t::ThemeId::Ember] {
            for size in [Vec2::new(1040.0, 700.0), Vec2::new(1200.0, 820.0)] {
                let ctx = egui::Context::default();
                let mut app =
                    TuneForgeApp::with_settings(&ctx, crate::settings::Settings { theme });
                app.page = Page::Dashboard;
                let frame =
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::SidePanel::left("nav")
                                .exact_width(224.0)
                                .resizable(false)
                                .frame(
                                    egui::Frame::none()
                                        .fill(t::sidebar())
                                        .inner_margin(egui::Margin::ZERO),
                                )
                                .show(ctx, |ui| app.sidebar(ui));
                            egui::CentralPanel::default()
                                .frame(egui::Frame::none().fill(t::bg()).inner_margin(
                                    egui::Margin {
                                        left: 31.0,
                                        right: 35.0,
                                        top: 18.0,
                                        bottom: 20.0,
                                    },
                                ))
                                .show(ctx, |ui| app.central(ui));
                        },
                    );
                let mut rail_texts = Vec::new();
                let mut body_texts = Vec::new();
                for clipped in &frame.shapes {
                    if let egui::Shape::Text(text) = &clipped.shape {
                        let label = text.galley.job.text.clone();
                        if text.pos.x < 224.0 {
                            rail_texts.push((text.pos.x, label));
                        } else {
                            body_texts.push((text.pos.x, text.pos.y, label));
                        }
                    }
                }
                assert!(!rail_texts.is_empty(), "{theme:?} {size:?}: no rail text");
                let leftmost = rail_texts
                    .iter()
                    .map(|(x, _)| *x)
                    .fold(f32::INFINITY, f32::min);
                assert!(
                    (leftmost - RAIL_PAD).abs() < 0.75,
                    "{theme:?} {size:?}: rail gutter is {leftmost}, expected {RAIL_PAD}"
                );
                assert!(
                    rail_texts
                        .iter()
                        .any(|(x, s)| s == "TuneForge" && *x > RAIL_PAD),
                    "{theme:?} {size:?}: wordmark is not inset"
                );
                assert!(
                    rail_texts.iter().all(|(_, s)| !s.contains("PC Optimizer"))
                        && body_texts
                            .iter()
                            .all(|(_, _, s)| !s.contains("PC Optimizer")),
                    "{theme:?} {size:?}: app painted a second title bar"
                );
                assert!(
                    body_texts
                        .iter()
                        .any(|(x, _, s)| { s.contains("РАБОЧИЙ СТОЛ") && *x >= 224.0 }),
                    "{theme:?} {size:?}: breadcrumb disappeared"
                );
                // The content column is untouched: 224 rail + 31 px margin.
                assert!(
                    body_texts
                        .iter()
                        .any(|(x, _, s)| *x >= 250.0 && *x <= 258.0 && !s.is_empty()),
                    "{theme:?} {size:?}: content shifted"
                );
            }
        }
    }
}
