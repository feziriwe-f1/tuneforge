use super::*;

// Render each actual page body, not a mock screenshot. Keep user data, Windows
// writes and the network out of this layout test; backend suites cover I/O.
// All six designs share the process-global theme, so hold the crate-wide lock.
#[test]
fn every_page_draws_its_title_and_body_in_each_design_at_both_sizes() {
    let _g = crate::theme::test_lock();
    let pages = [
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
    let themes = [
        t::ThemeId::Alloy,
        t::ThemeId::Pulse,
        t::ThemeId::Ember,
        t::ThemeId::Atelier,
        t::ThemeId::Aurora,
        t::ThemeId::Classic,
    ];
    for theme in themes {
        let ctx = egui::Context::default();
        let mut app = TuneForgeApp::with_settings(&ctx, Settings { theme });
        app.clean.phase = CleanPhase::Ready;
        app.programs.apps = Some(vec![]);
        app.startup.entries = Some(vec![]);
        app.self_upd.checked = true;
        app.updates.items = Some(vec![]);
        app.updates.available = Some(true);
        app.optimize.loaded = true;
        app.privacy.scan = Some(Default::default());
        app.autoclean_on = Some(false);
        for size in [Vec2::new(1040., 700.), Vec2::new(1440., 900.)] {
            for page in pages {
                app.page = page;
                let frame = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::SidePanel::left("nav")
                            .exact_width(if t::is_design() { 224. } else { 222. })
                            .show(ctx, |ui| app.sidebar(ui));
                        egui::CentralPanel::default().show(ctx, |ui| app.central(ui));
                    },
                );
                let texts: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t)
                            if t.pos.x > 218.
                                && t.pos.y < size.y
                                && s.clip_rect.contains(t.pos) =>
                        {
                            Some(t.galley.job.text.as_str())
                        }
                        _ => None,
                    })
                    .collect();
                let expected = if page == Page::Dashboard {
                    t::dashboard_title().unwrap_or(page.label())
                } else {
                    page.label()
                };
                assert!(
                    texts.contains(&expected) && texts.len() >= 4,
                    "{theme:?} {} {size:?} missing title/body: {texts:?}",
                    page.label()
                );
                assert!(!ctx
                    .tessellate(frame.shapes, frame.pixels_per_point)
                    .is_empty());
            }
        }
    }
}

// The custom dashboards paint their own geometry, so verify that every live
// label stays inside the compact content column and that the signature panels
// still appear. This renders the real page body for all three SVG designs.
#[test]
fn svg_dashboards_fit_and_keep_their_panels_at_compact_widths() {
    let _g = crate::theme::test_lock();
    let cases = [
        (
            t::ThemeId::Alloy,
            "Что происходит с ПК",
            ["ПРОЦЕССОР", "Обслуживание"],
        ),
        (t::ThemeId::Pulse, "Мониторинг", ["CPU", "Процессы"]),
        (
            t::ThemeId::Ember,
            "Порядок в системе",
            ["ОЧИСТКА", "Ресурсы компьютера"],
        ),
    ];
    for (theme, hero, panels) in cases {
        let ctx = egui::Context::default();
        let mut app = TuneForgeApp::with_settings(&ctx, Settings { theme });
        app.page = Page::Dashboard;
        for width in [760.0_f32, 880.0, 1080.0] {
            let size = Vec2::new(width, 900.0);
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.central(ui));
                },
            );
            let texts: Vec<&str> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(
                texts.contains(&hero),
                "{theme:?} {width}: missing hero: {texts:?}"
            );
            for panel in panels {
                assert!(texts.contains(&panel), "{theme:?} {width}: missing {panel}");
            }
            let clipped: Vec<String> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text)
                        if !clipped.clip_rect.expand(1.0).contains_rect(
                            egui::Rect::from_min_size(text.pos, text.galley.size()),
                        ) =>
                    {
                        Some(text.galley.job.text.clone())
                    }
                    _ => None,
                })
                .collect();
            assert!(
                clipped.is_empty(),
                "{theme:?} {width}: text outside canvas: {clipped:?}"
            );
        }
    }
}
