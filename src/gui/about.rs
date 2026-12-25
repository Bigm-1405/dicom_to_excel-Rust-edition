//! The About / Disclaimer window.

use std::sync::LazyLock;

use eframe::egui::{
    Align, CollapsingHeader, Context, FontId, Id, Label, Layout, Modal, RichText, ScrollArea, Ui,
};

use crate::i18n::UiLang;
use crate::licenses;

const ORIGINAL_PROJECT: &str = "https://github.com/Bigm-1405/dicom_to_excel";

/// Draw the modal; returns true once it should be closed.
pub fn show(ctx: &Context, ui_lang: UiLang) -> bool {
    let screen = ctx.content_rect();
    Modal::new(Id::unique("about"))
        .show(ctx, |ui| {
            ui.set_width((screen.width() - 80.0).min(580.0));
            ui.heading(ui_lang.about_title());
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    ui_lang.app_title(),
                    ui_lang.version_line(env!("CARGO_PKG_VERSION"))
                ))
                .weak(),
            );
            ui.separator();
            ScrollArea::vertical()
                .max_height((screen.height() - 190.0).max(120.0))
                .show(ui, |ui| {
                    ui.label(ui_lang.about_description());
                    ui.label(ui_lang.about_based_on());
                    ui.hyperlink_to(ORIGINAL_PROJECT, ORIGINAL_PROJECT);
                    ui.label(ui_lang.about_privacy());
                    ui.add_space(8.0);
                    ui.heading(ui_lang.disclaimer_heading());
                    for (title, body) in [
                        (ui_lang.disclaimer_1_title(), ui_lang.disclaimer_1_body()),
                        (ui_lang.disclaimer_2_title(), ui_lang.disclaimer_2_body()),
                        (ui_lang.disclaimer_3_title(), ui_lang.disclaimer_3_body()),
                    ] {
                        ui.add_space(4.0);
                        ui.label(RichText::new(title).strong());
                        ui.label(body);
                    }
                    if !ui_lang.about_translation_note().is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(ui_lang.about_translation_note())
                                .small()
                                .weak(),
                        );
                    }
                    ui.add_space(8.0);
                    CollapsingHeader::new(ui_lang.about_licenses()).show(ui, licence_text);
                });
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(ui_lang.close()).clicked() {
                    ui.close();
                }
            });
        })
        .should_close()
}

/// Thousands of lines: only the visible ones are laid out.
fn licence_text(ui: &mut Ui) {
    static LINES: LazyLock<Vec<String>> = LazyLock::new(|| licenses::lines(80));
    const HEIGHT: f32 = 220.0;
    let font = FontId::monospace(11.0);
    let row = ui.ctx().fonts_mut(|fonts| fonts.row_height(&font));
    ScrollArea::both()
        .id_salt("licences")
        .max_height(HEIGHT)
        // As tall as that even inside the scrolling dialog.
        .min_scrolled_height(HEIGHT)
        .show_rows(ui, row, LINES.len(), |ui, visible| {
            for line in &LINES[visible] {
                let text = RichText::new(line).font(font.clone());
                ui.add(Label::new(text).extend());
            }
        });
}
