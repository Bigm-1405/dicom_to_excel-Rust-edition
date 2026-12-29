//! Neutral light and dark palettes and the shared widget metrics.

use eframe::egui::{
    Color32, Context, CornerRadius, FontDefinitions, FontFamily, FontId, Frame, Margin, Stroke,
    TextStyle, Theme, ThemePreference, Visuals,
};
use serde::{Deserialize, Serialize};

/// What the user picked; `System` follows the desktop until the toggle is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub fn preference(self) -> ThemePreference {
        match self {
            ThemeChoice::System => ThemePreference::System,
            ThemeChoice::Light => ThemePreference::Light,
            ThemeChoice::Dark => ThemePreference::Dark,
        }
    }
}

/// Colours that egui's `Visuals` has no slot for.
pub struct Palette {
    pub card: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub success: (Color32, Color32),
    pub warning: (Color32, Color32),
    pub error: (Color32, Color32),
}

const LIGHT: Palette = Palette {
    card: Color32::WHITE,
    border: Color32::from_rgb(0xD8, 0xDD, 0xE4),
    accent: Color32::from_rgb(0x1F, 0x5F, 0xAD),
    on_accent: Color32::WHITE,
    success: (
        Color32::from_rgb(0x10, 0x5C, 0x38),
        Color32::from_rgb(0xDF, 0xF3, 0xE8),
    ),
    warning: (
        Color32::from_rgb(0x6F, 0x4A, 0x00),
        Color32::from_rgb(0xFF, 0xF1, 0xC7),
    ),
    error: (
        Color32::from_rgb(0x99, 0x1B, 0x14),
        Color32::from_rgb(0xFD, 0xE5, 0xE3),
    ),
};

const DARK: Palette = Palette {
    card: Color32::from_rgb(0x1D, 0x21, 0x28),
    border: Color32::from_rgb(0x32, 0x39, 0x44),
    accent: Color32::from_rgb(0x3D, 0x7F, 0xCF),
    on_accent: Color32::WHITE,
    success: (
        Color32::from_rgb(0x8C, 0xE0, 0xB4),
        Color32::from_rgb(0x12, 0x33, 0x25),
    ),
    warning: (
        Color32::from_rgb(0xF5, 0xD0, 0x6F),
        Color32::from_rgb(0x38, 0x2D, 0x0C),
    ),
    error: (
        Color32::from_rgb(0xFF, 0xA8, 0xA0),
        Color32::from_rgb(0x42, 0x1D, 0x1A),
    ),
};

pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    }
}

fn visuals(theme: Theme) -> Visuals {
    let p = palette(theme);
    let (mut v, background, field, text) = match theme {
        Theme::Light => (
            Visuals::light(),
            Color32::from_rgb(0xF3, 0xF5, 0xF8),
            Color32::WHITE,
            Color32::from_rgb(0x1C, 0x23, 0x30),
        ),
        Theme::Dark => (
            Visuals::dark(),
            Color32::from_rgb(0x13, 0x16, 0x1B),
            Color32::from_rgb(0x12, 0x15, 0x1A),
            Color32::from_rgb(0xE4, 0xE8, 0xEE),
        ),
    };
    v.panel_fill = background;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = field;
    v.faint_bg_color = match theme {
        Theme::Light => Color32::from_rgb(0xF3, 0xF6, 0xFA),
        Theme::Dark => Color32::from_rgb(0x24, 0x29, 0x31),
    };
    v.widgets.noninteractive.fg_stroke.color = text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, p.on_accent);
    v.hyperlink_color = p.accent;
    for widget in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
        &mut v.widgets.noninteractive,
    ] {
        widget.corner_radius = CornerRadius::same(6);
    }
    v
}

/// Install both palettes so that switching themes is instant.
pub fn install(ctx: &Context) {
    // Used when the desktop does not say which theme it is using.
    ctx.options_mut(|options| options.fallback_theme = Theme::Light);
    // The default proportional font has no arrows; the monospace one does.
    let mut fonts = FontDefinitions::default();
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.push("Hack".to_owned());
    }
    ctx.set_fonts(fonts);
    for theme in [Theme::Light, Theme::Dark] {
        ctx.set_visuals_of(theme, visuals(theme));
        ctx.style_mut_of(theme, |style| {
            style.spacing.item_spacing = [8.0, 8.0].into();
            style.spacing.button_padding = [12.0, 5.0].into();
            style.spacing.interact_size.y = 28.0;
            let proportional = |size| FontId::new(size, FontFamily::Proportional);
            style.text_styles = [
                (TextStyle::Heading, proportional(18.0)),
                (TextStyle::Body, proportional(14.5)),
                (TextStyle::Button, proportional(14.5)),
                (TextStyle::Small, proportional(12.0)),
                (
                    TextStyle::Monospace,
                    FontId::new(13.5, FontFamily::Monospace),
                ),
            ]
            .into();
        });
    }
}

/// The bordered container every main section sits in.
pub fn card(theme: Theme) -> Frame {
    let p = palette(theme);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, FontFamily, FontId, RawInput};

    use crate::domain::{DapChoice, DapUnit};
    use crate::i18n::{ExcelLang, Lang, UiLang, all_fixed_ui_strings};
    use crate::scan::AutoUnits;

    /// A missing glyph renders as an empty box.
    #[test]
    fn every_interface_string_has_glyphs() {
        let ctx = Context::default();
        super::install(&ctx);
        // Fonts are loaded on the first frame.
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();

        let mut texts: Vec<String> = all_fixed_ui_strings()
            .into_iter()
            .map(str::to_string)
            .collect();
        texts.push("✔ ⚠ ✖ àèéìòù".to_string());
        let units = AutoUnits {
            dgycm2: 2,
            gym2: 1,
            by_report: 1,
            by_device: 1,
            by_size: 1,
            by_standard: 0,
        };
        for lang in [Lang::It, Lang::En] {
            let ui = UiLang(lang);
            texts.extend([
                ui.saved("/a", 2),
                ui.saved_alternate("/a", 2),
                ui.locked("/a", "cause"),
                ui.scan_done(3, 2, 1, 0.5),
                ui.progress(1, 2, 3, 4),
                ui.warn_more_values(2, 1),
                ui.warn_more_values(2, 3),
                ui.warn_entrance_only(2),
                ui.warn_suspicious_dose(2, DapUnit::DGyCm2),
                ui.warn_suspicious_dose(2, DapUnit::GyM2),
                ui.warn_suspicious_dose(2, DapChoice::Auto),
                ui.cli_dap_unit(DapUnit::GyM2, &AutoUnits::default()),
                ui.cli_dap_unit(DapChoice::Auto, &units),
                ui.cli_dap_unit(DapChoice::Auto, &AutoUnits::default()),
                ui.window_auto_units(&units),
                ui.warn_size_guess(2),
                ui.warn_report_disagrees(2),
                ui.warn_shared_shots(2),
                ui.warn_no_dose(2),
                ui.warn_nested_dose(2),
                ui.warn_other_with_dose(2),
                // Not an interface string, but easy to check here.
                ExcelLang(lang).note_unit_auto(&units),
                ui.warn_no_type(2),
                ui.refuse_dicom_overwrite("/a"),
                ui.output_is_folder("/a"),
                ui.output_not_a_file("/a"),
                ui.not_a_folder("/a"),
            ]);
        }

        let mut missing = Vec::new();
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let font = FontId::new(14.0, family);
            for text in &texts {
                for c in text.chars().filter(|c| !c.is_control()) {
                    if !ctx.fonts_mut(|fonts| fonts.has_glyph(&font, c)) {
                        missing.push(format!("{c:?} in {:?}", font.family));
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
