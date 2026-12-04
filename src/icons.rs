//! Hand-drawn vector icons (no icon font, no external assets).
//! Every icon is painted inside the given rect in normalized 0..1 coordinates.
use egui::{Color32, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon {
    Gauge,
    Sparkles,
    Folder,
    Bolt,
    Bars,
    Info,
    Refresh,
    Search,
    Copy,
    X,
    Trash,
    Link,
    Image,
    Chip,
    Globe,
    Warning,
    Download,
    Package,
    Gear,
    Shield,
    Disk,
}

fn pt(r: Rect, x: f32, y: f32) -> Pos2 {
    r.min + Vec2::new(r.width() * x, r.height() * y)
}

fn line(p: &Painter, a: Pos2, b: Pos2, s: Stroke) {
    p.line_segment([a, b], s);
}

fn poly(p: &Painter, r: Rect, pts: &[(f32, f32)], s: Stroke, closed: bool) {
    let mut v: Vec<Pos2> = pts.iter().map(|(x, y)| pt(r, *x, *y)).collect();
    if closed {
        if let Some(first) = v.first().copied() {
            v.push(first);
        }
    }
    if v.len() >= 2 {
        p.add(Shape::line(v, s));
    }
}

fn fill(p: &Painter, r: Rect, pts: &[(f32, f32)], color: Color32) {
    let v: Vec<Pos2> = pts.iter().map(|(x, y)| pt(r, *x, *y)).collect();
    p.add(Shape::convex_polygon(v, color, Stroke::NONE));
}

fn ellipse(p: &Painter, r: Rect, cx: f32, cy: f32, rx: f32, ry: f32, s: Stroke) {
    let c = pt(r, cx, cy);
    let pts: Vec<Pos2> = (0..=32)
        .map(|i| {
            let a = i as f32 / 32.0 * std::f32::consts::TAU;
            c + Vec2::new(a.cos() * rx * r.width(), a.sin() * ry * r.height())
        })
        .collect();
    p.add(Shape::line(pts, s));
}

fn arrow_head(p: &Painter, tip: Pos2, dir: Vec2, color: Color32, len: f32) {
    let d = if dir.length() > 0.0001 {
        dir.normalized()
    } else {
        Vec2::new(1.0, 0.0)
    };
    let n = Vec2::new(-d.y, d.x);
    let base = tip - d * len;
    p.add(Shape::convex_polygon(
        vec![tip, base + n * len * 0.55, base - n * len * 0.55],
        color,
        Stroke::NONE,
    ));
}

/// Paint `icon` centered in `rect`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let w = (rect.width() * 0.085).clamp(1.2, 2.0);
    let s = Stroke::new(w, color);
    let r = rect.shrink(rect.width() * 0.06);

    match icon {
        Icon::Gauge => {
            for (x, y) in [(0.10, 0.10), (0.54, 0.10), (0.10, 0.54), (0.54, 0.54)] {
                painter.rect_stroke(
                    Rect::from_min_max(pt(r, x, y), pt(r, x + 0.36, y + 0.36)),
                    Rounding::same(2.0),
                    s,
                );
            }
        }
        Icon::Sparkles => {
            poly(
                painter,
                r,
                &[
                    (0.42, 0.06),
                    (0.53, 0.34),
                    (0.81, 0.45),
                    (0.53, 0.56),
                    (0.42, 0.84),
                    (0.31, 0.56),
                    (0.03, 0.45),
                    (0.31, 0.34),
                ],
                s,
                true,
            );
            fill(
                painter,
                r,
                &[(0.81, 0.62), (0.87, 0.72), (0.81, 0.82), (0.75, 0.72)],
                color,
            );
        }
        Icon::Folder => poly(
            painter,
            r,
            &[
                (0.06, 0.30),
                (0.06, 0.82),
                (0.94, 0.82),
                (0.94, 0.36),
                (0.46, 0.36),
                (0.38, 0.24),
                (0.06, 0.24),
            ],
            s,
            true,
        ),
        Icon::Bolt => fill(
            painter,
            r,
            &[
                (0.58, 0.04),
                (0.16, 0.56),
                (0.42, 0.56),
                (0.34, 0.96),
                (0.82, 0.40),
                (0.52, 0.40),
            ],
            color,
        ),
        Icon::Bars => {
            for (x, h) in [(0.14f32, 0.42f32), (0.42, 0.68), (0.70, 0.52)] {
                let rr = Rect::from_min_max(pt(r, x, 0.88 - h), pt(r, x + 0.16, 0.88));
                painter.rect_filled(rr, Rounding::same(r.width() * 0.05), color);
            }
        }
        Icon::Info => {
            painter.circle_stroke(pt(r, 0.5, 0.5), r.width() * 0.42, s);
            line(painter, pt(r, 0.5, 0.44), pt(r, 0.5, 0.70), s);
            painter.circle_filled(pt(r, 0.5, 0.30), w * 0.9, color);
        }
        Icon::Refresh => {
            let c = pt(r, 0.5, 0.52);
            let rad = r.width() * 0.32;
            let pts: Vec<Pos2> = (0..=28)
                .map(|i| {
                    let a = -0.6f32 + 5.6f32 * (i as f32 / 28.0);
                    c + Vec2::new(a.cos(), a.sin()) * rad
                })
                .collect();
            painter.add(Shape::line(pts, s));
            let a = -0.6f32;
            let tip = c + Vec2::new(a.cos(), a.sin()) * rad;
            let tang = Vec2::new(-a.sin(), a.cos());
            arrow_head(painter, tip, tang, color, r.width() * 0.18);
        }
        Icon::Search => {
            painter.circle_stroke(pt(r, 0.42, 0.42), r.width() * 0.27, s);
            line(
                painter,
                pt(r, 0.62, 0.62),
                pt(r, 0.88, 0.88),
                Stroke::new(w * 1.4, color),
            );
        }
        Icon::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(pt(r, 0.10, 0.10), pt(r, 0.62, 0.62)),
                Rounding::same(2.0),
                s,
            );
            painter.rect_stroke(
                Rect::from_min_max(pt(r, 0.34, 0.34), pt(r, 0.90, 0.90)),
                Rounding::same(2.0),
                s,
            );
        }
        Icon::X => {
            line(painter, pt(r, 0.18, 0.18), pt(r, 0.82, 0.82), s);
            line(painter, pt(r, 0.82, 0.18), pt(r, 0.18, 0.82), s);
        }
        Icon::Trash => {
            line(painter, pt(r, 0.14, 0.24), pt(r, 0.86, 0.24), s);
            line(painter, pt(r, 0.36, 0.24), pt(r, 0.36, 0.12), s);
            line(painter, pt(r, 0.64, 0.24), pt(r, 0.64, 0.12), s);
            poly(
                painter,
                r,
                &[(0.24, 0.30), (0.28, 0.88), (0.72, 0.88), (0.76, 0.30)],
                s,
                false,
            );
            line(painter, pt(r, 0.42, 0.40), pt(r, 0.42, 0.76), s);
            line(painter, pt(r, 0.58, 0.40), pt(r, 0.58, 0.76), s);
        }
        Icon::Link => {
            poly(
                painter,
                r,
                &[(0.10, 0.34), (0.10, 0.90), (0.66, 0.90), (0.66, 0.62)],
                s,
                false,
            );
            line(painter, pt(r, 0.42, 0.58), pt(r, 0.86, 0.14), s);
            poly(
                painter,
                r,
                &[(0.60, 0.14), (0.86, 0.14), (0.86, 0.40)],
                s,
                false,
            );
        }
        Icon::Image => {
            painter.rect_stroke(
                Rect::from_min_max(pt(r, 0.08, 0.22), pt(r, 0.92, 0.78)),
                Rounding::same(2.0),
                s,
            );
            painter.circle_filled(pt(r, 0.32, 0.38), w * 1.1, color);
            poly(
                painter,
                r,
                &[
                    (0.20, 0.72),
                    (0.45, 0.45),
                    (0.62, 0.62),
                    (0.72, 0.52),
                    (0.86, 0.72),
                ],
                s,
                false,
            );
        }
        Icon::Chip => {
            painter.rect_stroke(
                Rect::from_min_max(pt(r, 0.22, 0.28), pt(r, 0.78, 0.72)),
                Rounding::same(2.0),
                s,
            );
            for y in [0.38f32, 0.5, 0.62] {
                line(painter, pt(r, 0.06, y), pt(r, 0.22, y), s);
                line(painter, pt(r, 0.78, y), pt(r, 0.94, y), s);
            }
        }
        Icon::Globe => {
            painter.circle_stroke(pt(r, 0.5, 0.5), r.width() * 0.42, s);
            line(painter, pt(r, 0.08, 0.5), pt(r, 0.92, 0.5), s);
            ellipse(painter, r, 0.5, 0.5, 0.20, 0.42, s);
        }
        Icon::Warning => {
            poly(
                painter,
                r,
                &[(0.5, 0.06), (0.95, 0.88), (0.05, 0.88)],
                s,
                true,
            );
            line(painter, pt(r, 0.5, 0.36), pt(r, 0.5, 0.62), s);
            painter.circle_filled(pt(r, 0.5, 0.74), w * 0.9, color);
        }
        Icon::Download => {
            line(painter, pt(r, 0.5, 0.08), pt(r, 0.5, 0.62), s);
            poly(
                painter,
                r,
                &[(0.32, 0.46), (0.5, 0.66), (0.68, 0.46)],
                s,
                false,
            );
            line(painter, pt(r, 0.14, 0.9), pt(r, 0.86, 0.9), s);
        }
        Icon::Package => {
            poly(
                painter,
                r,
                &[
                    (0.5, 0.05),
                    (0.92, 0.28),
                    (0.92, 0.72),
                    (0.5, 0.95),
                    (0.08, 0.72),
                    (0.08, 0.28),
                ],
                s,
                true,
            );
            poly(
                painter,
                r,
                &[(0.08, 0.28), (0.5, 0.52), (0.92, 0.28)],
                s,
                false,
            );
            line(painter, pt(r, 0.5, 0.52), pt(r, 0.5, 0.95), s);
        }
        Icon::Gear => {
            painter.circle_stroke(pt(r, 0.5, 0.5), r.width() * 0.18, s);
            painter.circle_stroke(pt(r, 0.5, 0.5), r.width() * 0.34, s);
            let c = pt(r, 0.5, 0.5);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = Vec2::new(a.cos(), a.sin());
                line(
                    painter,
                    c + d * r.width() * 0.34,
                    c + d * r.width() * 0.46,
                    s,
                );
            }
        }
        Icon::Shield => poly(
            painter,
            r,
            &[
                (0.5, 0.05),
                (0.88, 0.18),
                (0.88, 0.50),
                (0.5, 0.94),
                (0.12, 0.50),
                (0.12, 0.18),
            ],
            s,
            true,
        ),
        Icon::Disk => {
            let top = pt(r, 0.5, 0.22);
            painter.add(Shape::line(
                (0..=32)
                    .map(|i| {
                        let a = i as f32 / 32.0 * std::f32::consts::TAU;
                        top + Vec2::new(a.cos() * 0.34 * r.width(), a.sin() * 0.11 * r.height())
                    })
                    .collect::<Vec<Pos2>>(),
                s,
            ));
            line(painter, pt(r, 0.16, 0.22), pt(r, 0.16, 0.74), s);
            line(painter, pt(r, 0.84, 0.22), pt(r, 0.84, 0.74), s);
            let bottom = pt(r, 0.5, 0.74);
            painter.add(Shape::line(
                (0..=16)
                    .map(|i| {
                        let a = i as f32 / 16.0 * std::f32::consts::PI;
                        bottom + Vec2::new(a.cos() * 0.34 * r.width(), a.sin() * 0.11 * r.height())
                    })
                    .collect::<Vec<Pos2>>(),
                s,
            ));
        }
    }
}
