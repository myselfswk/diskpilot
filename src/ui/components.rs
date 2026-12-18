use eframe::egui;

use crate::ui::theme::Palette;

/// Standard DiskPilot surface card with restrained border and consistent padding.
pub fn card(ui: &mut egui::Ui, palette: &Palette, add_contents: impl FnOnce(&mut egui::Ui)) {
    card_with_border(ui, palette, palette.card_border, add_contents);
}

/// Surface card with a semantic border accent (e.g., warning/error/selected).
pub fn card_with_border(
    ui: &mut egui::Ui,
    palette: &Palette,
    border_color: egui::Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, border_color))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
}

/// Prominent KPI metric card for dashboards and summary strips.
pub fn metric_card(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    value: &str,
    sublabel: &str,
    accent: egui::Color32,
) {
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(dot_rect.center(), 4.0, accent);
            ui.label(egui::RichText::new(label).small().color(palette.muted_text));
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(value)
                .size(21.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(sublabel)
                .small()
                .color(palette.text_secondary),
        );
    });
}

/// Custom painted horizontal storage usage bar (zero overlapping text).
pub fn storage_bar(ui: &mut egui::Ui, palette: &Palette, fraction: f32, fill_color: egui::Color32) {
    let desired = egui::vec2(ui.available_width().max(60.0), 8.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, palette.bg_elevated);
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(0.5, palette.card_border),
        egui::StrokeKind::Inside,
    );
    let clamped = fraction.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let fill_w = (rect.width() * clamped).max(4.0).min(rect.width());
        let fill_rect = egui::Rect::from_min_size(rect.min, egui::vec2(fill_w, rect.height()));
        painter.rect_filled(fill_rect, 4.0, fill_color);
    }
}

/// Primary accent button for main actions (Scan, Confirm, Save).
pub fn primary_button(ui: &mut egui::Ui, palette: &Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .strong()
            .color(palette.accent_text),
    )
    .fill(palette.accent)
    .stroke(egui::Stroke::new(1.0, palette.accent_hover))
    .corner_radius(egui::CornerRadius::same(6));
    ui.add(btn)
}

/// Clean section header with optional right-aligned subtitle.
pub fn section_header(ui: &mut egui::Ui, palette: &Palette, title: &str, note: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .size(15.0)
                .strong()
                .color(palette.text_primary),
        );
        if let Some(n) = note {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(n).small().color(palette.muted_text));
            });
        }
    });
}

/// Empty-state card with clear guidance and optional primary CTA.
pub fn empty_state(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    description: &str,
    cta_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    card(ui, palette, |ui| {
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(16.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(egui::RichText::new(description).color(palette.muted_text)).wrap(),
            );
            if let Some(cta) = cta_label {
                ui.add_space(10.0);
                if primary_button(ui, palette, cta).clicked() {
                    clicked = true;
                }
            }
        });
        ui.add_space(10.0);
    });
    clicked
}
