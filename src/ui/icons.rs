use eframe::egui;

use crate::core::state::NavSection;

/// Minimal geometric vector icon rendered with `egui::Painter` (no emoji icons).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Brand,
    Dashboard,
    Disks,
    Scanner,
    Explorer,
    Duplicates,
    Discovery,
    Cleanup,
    Quarantine,
    Settings,
}

impl From<NavSection> for IconKind {
    fn from(section: NavSection) -> Self {
        match section {
            NavSection::Dashboard => Self::Dashboard,
            NavSection::Disks => Self::Disks,
            NavSection::DiskAnalyzer => Self::Scanner,
            NavSection::FileExplorer => Self::Explorer,
            NavSection::DuplicateFinder => Self::Duplicates,
            NavSection::FileDiscovery => Self::Discovery,
            NavSection::CleanupCenter => Self::Cleanup,
            NavSection::QuarantineHistory => Self::Quarantine,
            NavSection::Settings => Self::Settings,
        }
    }
}

/// Paint a crisp 16×16 vector icon centered in `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, kind: IconKind, color: egui::Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let stroke = egui::Stroke::new(1.5, color);

    match kind {
        IconKind::Brand => {
            painter.circle_stroke(c, r, egui::Stroke::new(1.8, color));
            painter.circle_filled(c, r * 0.35, color);
            painter.line_segment([c, c + egui::vec2(r * 0.7, -r * 0.7)], stroke);
        }
        IconKind::Dashboard => {
            let gap = r * 0.18;
            let cell = r - gap * 0.5;
            let tl = egui::Rect::from_min_max(c - egui::vec2(r, r), c - egui::vec2(gap, gap));
            let tr = egui::Rect::from_min_max(c + egui::vec2(gap, -r), c + egui::vec2(r, -gap));
            let bl = egui::Rect::from_min_max(c + egui::vec2(-r, gap), c + egui::vec2(-gap, r));
            let br = egui::Rect::from_min_max(c + egui::vec2(gap, gap), c + egui::vec2(r, r));
            let _ = cell;
            for box_r in [tl, tr, bl, br] {
                painter.rect_stroke(box_r, 1.5, stroke, egui::StrokeKind::Inside);
            }
        }
        IconKind::Disks => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 2.0, r * 1.4));
            painter.rect_stroke(box_r, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(box_r.left() + 3.0, box_r.bottom() - 3.5),
                    egui::pos2(box_r.right() - 3.0, box_r.bottom() - 3.5),
                ],
                stroke,
            );
            painter.circle_filled(
                egui::pos2(box_r.right() - 4.0, box_r.top() + 4.0),
                1.4,
                color,
            );
        }
        IconKind::Scanner => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 1.9, r * 1.7));
            painter.rect_stroke(box_r, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(c.x, box_r.top()),
                    egui::pos2(c.x, box_r.bottom()),
                ],
                stroke,
            );
            painter.line_segment(
                [egui::pos2(c.x, c.y), egui::pos2(box_r.right(), c.y)],
                stroke,
            );
        }
        IconKind::Explorer => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 2.0, r * 1.5));
            painter.rect_stroke(box_r, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(box_r.left(), box_r.top() + 3.5),
                    egui::pos2(box_r.right(), box_r.top() + 3.5),
                ],
                stroke,
            );
        }
        IconKind::Duplicates => {
            let r1 = egui::Rect::from_center_size(
                c - egui::vec2(r * 0.25, r * 0.2),
                egui::vec2(r * 1.2, r * 1.3),
            );
            let r2 = egui::Rect::from_center_size(
                c + egui::vec2(r * 0.25, r * 0.2),
                egui::vec2(r * 1.2, r * 1.3),
            );
            painter.rect_stroke(r1, 1.5, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(r2, 1.5, stroke, egui::StrokeKind::Inside);
        }
        IconKind::Discovery => {
            let lens_c = c - egui::vec2(r * 0.2, r * 0.2);
            painter.circle_stroke(lens_c, r * 0.65, stroke);
            painter.line_segment(
                [
                    lens_c + egui::vec2(r * 0.45, r * 0.45),
                    c + egui::vec2(r * 0.9, r * 0.9),
                ],
                stroke,
            );
        }
        IconKind::Cleanup => {
            let top = c - egui::vec2(0.0, r * 0.9);
            let left = c + egui::vec2(-r * 0.85, -r * 0.4);
            let right = c + egui::vec2(r * 0.85, -r * 0.4);
            let bottom = c + egui::vec2(0.0, r * 0.95);
            painter.line_segment([top, left], stroke);
            painter.line_segment([top, right], stroke);
            painter.line_segment([left, egui::pos2(left.x + 1.0, c.y + r * 0.3)], stroke);
            painter.line_segment([right, egui::pos2(right.x - 1.0, c.y + r * 0.3)], stroke);
            painter.line_segment([egui::pos2(left.x + 1.0, c.y + r * 0.3), bottom], stroke);
            painter.line_segment([egui::pos2(right.x - 1.0, c.y + r * 0.3), bottom], stroke);
        }
        IconKind::Quarantine => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 1.7, r * 1.7));
            painter.rect_stroke(box_r, 2.0, stroke, egui::StrokeKind::Inside);
            painter.circle_stroke(c, r * 0.32, stroke);
        }
        IconKind::Settings => {
            painter.circle_stroke(c, r * 0.42, stroke);
            for i in 0..6 {
                let angle = (i as f32) * std::f32::consts::TAU / 6.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment([c + dir * (r * 0.62), c + dir * (r * 0.95)], stroke);
            }
        }
    }
}

/// Paint a compact 14×14 vector icon for a directory, regular file, or symlink.
pub fn paint_entry_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    entry_type: crate::domain::file_entry::EntryType,
    color: egui::Color32,
) {
    use crate::domain::file_entry::EntryType;
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let stroke = egui::Stroke::new(1.3, color);

    match entry_type {
        EntryType::Directory => {
            let body = egui::Rect::from_min_max(
                egui::pos2(c.x - r, c.y - r * 0.45),
                egui::pos2(c.x + r, c.y + r * 0.8),
            );
            painter.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(c.x - r, c.y - r * 0.45),
                    egui::pos2(c.x - r * 0.8, c.y - r * 0.8),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x - r * 0.8, c.y - r * 0.8),
                    egui::pos2(c.x - r * 0.1, c.y - r * 0.8),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x - r * 0.1, c.y - r * 0.8),
                    egui::pos2(c.x + r * 0.1, c.y - r * 0.45),
                ],
                stroke,
            );
        }
        EntryType::SymbolicLink => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 1.5, r * 1.6));
            painter.rect_stroke(box_r, 1.5, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(c.x - r * 0.35, c.y + r * 0.35),
                    egui::pos2(c.x + r * 0.4, c.y - r * 0.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x, c.y - r * 0.4),
                    egui::pos2(c.x + r * 0.4, c.y - r * 0.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x + r * 0.4, c.y - r * 0.4),
                    egui::pos2(c.x + r * 0.4, c.y),
                ],
                stroke,
            );
        }
        EntryType::RegularFile | EntryType::Other => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 1.45, r * 1.75));
            painter.rect_stroke(box_r, 1.5, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(c.x - r * 0.35, c.y - r * 0.2),
                    egui::pos2(c.x + r * 0.35, c.y - r * 0.2),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x - r * 0.35, c.y + r * 0.25),
                    egui::pos2(c.x + r * 0.25, c.y + r * 0.25),
                ],
                stroke,
            );
        }
    }
}
