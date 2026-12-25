//! The monthly table, with frozen panes like the workbook: the month header and
//! the exam type and total columns stay put while the rest scrolls.
//!
//! Only visible cells are laid out. An archive can hold hundreds of exam types
//! and years of months, far too many to lay out on every frame.

use eframe::egui::{
    Align, Color32, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, TextStyle, Ui,
    UiBuilder, pos2, vec2,
};

use super::theme;
use crate::i18n::UiLang;
use crate::summary::MonthlyTable;

const ROW: f32 = 22.0;
const NUMBER: f32 = 72.0;
const MAX_NAME: f32 = 320.0;
const VISIBLE_ROWS: usize = 14;

pub fn show(ui: &mut Ui, t: UiLang, table: &MonthlyTable) {
    let card = theme::palette(ui.ctx().theme()).card;
    let stripe = ui.visuals().faint_bg_color;
    let line = Stroke::new(1.0, theme::palette(ui.ctx().theme()).border);

    let longest = table
        .rows
        .iter()
        .map(|r| r.exam_type.as_str())
        .chain([t.col_exam_type()])
        .max_by_key(|name| name.chars().count())
        .unwrap_or_default();
    let font = TextStyle::Body.resolve(ui.style());
    let name_width = ui
        .painter()
        .layout_no_wrap(longest.to_string(), font, Color32::PLACEHOLDER)
        .size()
        .x;
    let name_width = (name_width + 24.0).min(MAX_NAME);
    let frozen = name_width + NUMBER;

    // Data rows plus the totals row.
    let rows = table.rows.len() + 1;
    let months = table.months.len();
    let content = vec2(frozen + NUMBER * months as f32, ROW * (rows + 1) as f32);
    let height = ROW * (rows.min(VISIBLE_ROWS) + 1) as f32 + ui.spacing().scroll.bar_width + 4.0;

    ScrollArea::both()
        .id_salt("monthly_table")
        .max_height(height)
        // Without this the table shrinks to two rows whenever it starts near
        // the bottom of the window, because the page around it also scrolls.
        .min_scrolled_height(height)
        .auto_shrink([false, true])
        .show_viewport(ui, |ui, viewport| {
            let (area, _) = ui.allocate_exact_size(content, Sense::hover());
            let origin = area.min;
            let first_row = (viewport.min.y / ROW).floor().max(0.0) as usize;
            let last_row = ((viewport.max.y / ROW).ceil().max(0.0) as usize).min(rows);
            let first_month = (viewport.min.x / NUMBER).floor().max(0.0) as usize;
            let last_month =
                (((viewport.max.x - frozen) / NUMBER).ceil().max(0.0) as usize).min(months);

            let month_x = |i: usize| origin.x + frozen + NUMBER * i as f32;
            let row_y = |j: usize| origin.y + ROW * (j + 1) as f32;
            let left = origin.x + viewport.min.x;
            let top = origin.y + viewport.min.y;
            let right = origin.x + viewport.max.x.min(content.x);
            let background = |j: usize| if j.is_multiple_of(2) { stripe } else { card };
            let is_total = |j: usize| j == table.rows.len();
            let number = |n: usize, total: bool| {
                let text = RichText::new(n.to_string()).monospace();
                if total { text.strong() } else { text }
            };

            // Month cells.
            for j in first_row..last_row {
                let band = Rect::from_min_max(pos2(left, row_y(j)), pos2(right, row_y(j) + ROW));
                ui.painter().rect_filled(band, 0.0, background(j));
                for i in first_month..last_month {
                    let count = if is_total(j) {
                        table.month_totals[i]
                    } else {
                        table.rows[j].counts[i]
                    };
                    let text = number(count, is_total(j));
                    cell(ui, (j + 1, i + 2), month_x(i), row_y(j), NUMBER, text);
                }
            }

            // Frozen type and total columns, over the scrolled months.
            for j in first_row..last_row {
                let band = Rect::from_min_size(pos2(left, row_y(j)), vec2(frozen, ROW));
                ui.painter().rect_filled(band, 0.0, background(j));
                let (name, total) = if is_total(j) {
                    (RichText::new(t.col_total()).strong(), table.grand_total)
                } else {
                    let row = &table.rows[j];
                    (RichText::new(&row.exam_type), row.total)
                };
                cell(ui, (j + 1, 0), left, row_y(j), name_width, name);
                let total = number(total, true);
                cell(ui, (j + 1, 1), left + name_width, row_y(j), NUMBER, total);
            }

            // Frozen header.
            let header = Rect::from_min_max(pos2(left, top), pos2(right, top + ROW));
            ui.painter().rect_filled(header, 0.0, card);
            let visible = table.months.iter().enumerate().take(last_month);
            for (i, month) in visible.skip(first_month) {
                let text = RichText::new(month).monospace().strong();
                cell(ui, (0, i + 2), month_x(i), top, NUMBER, text);
            }
            let corner = Rect::from_min_size(pos2(left, top), vec2(frozen, ROW));
            ui.painter().rect_filled(corner, 0.0, card);
            let title = RichText::new(t.col_exam_type()).strong();
            cell(ui, (0, 0), left, top, name_width, title);
            let title = RichText::new(t.col_total()).strong();
            cell(ui, (0, 1), left + name_width, top, NUMBER, title);

            ui.painter().hline(left..=right, top + ROW, line);
            ui.painter().vline(
                left + frozen,
                top..=origin.y + viewport.max.y.min(content.y),
                line,
            );
        });
}

/// One label at a fixed position; long names are cut off with a tooltip.
///
/// `key` is the cell's (row, column) in the table. Widgets come and go while
/// scrolling, so their ids must not depend on the order they are built in.
/// Names (column 0) are aligned left, numbers and month headers right.
fn cell(ui: &mut Ui, key: (usize, usize), x: f32, y: f32, width: f32, text: RichText) {
    let rect = Rect::from_min_size(pos2(x + 4.0, y), vec2(width - 8.0, ROW));
    let id = ui.scope_id().with(("cell", key));
    let layout = if key.1 == 0 {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::right_to_left(Align::Center)
    };
    let builder = UiBuilder::new().max_rect(rect).layout(layout).scope_id(id);
    ui.scope_builder(builder, |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ui.add(Label::new(text).truncate());
    });
}
