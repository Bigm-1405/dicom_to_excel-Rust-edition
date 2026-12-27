//! The summary table, with frozen panes like the workbook: the header row and
//! the label and total columns stay put while the rest scrolls.
//!
//! By month, exam types are rows and months are columns. By day it is turned on
//! its side, as the daily sheet is: there are far too many days to read across.
//!
//! Only visible cells are laid out. An archive can hold hundreds of exam types
//! and years of days, far too many to lay out on every frame.

use eframe::egui::{
    Align, Color32, Id, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, TextStyle, Ui,
    UiBuilder, pos2, vec2,
};

use super::theme;
use crate::i18n::UiLang;
use crate::summary::{Period, SummaryTable};

const ROW: f32 = 22.0;
const NUMBER: f32 = 72.0;
const MAX_NAME: f32 = 320.0;
/// Widest exam type column of the daily table; longer names are cut off.
const MAX_COLUMN: f32 = 200.0;
const VISIBLE_ROWS: usize = 14;

/// `what` tells apart two tables on the same page.
pub fn show(ui: &mut Ui, t: UiLang, table: &SummaryTable, period: Period, what: &str) {
    let card = theme::palette(ui.ctx().theme()).card;
    // Both tables have the same cells: their widgets need ids of their own.
    let ids = ui.scope_id().with(("summary_cells", what));
    let stripe = ui.visuals().faint_bg_color;
    let line = Stroke::new(1.0, theme::palette(ui.ctx().theme()).border);

    let by_day = period == Period::Day;
    let pick = |days: usize, months: usize| if by_day { days } else { months };
    // Data rows and columns, without the totals.
    let data_rows = pick(table.periods.len(), table.rows.len());
    let data_columns = pick(table.rows.len(), table.periods.len());
    let row_name = |j: usize| -> &str {
        if by_day {
            &table.periods[j]
        } else {
            &table.rows[j].exam_type
        }
    };
    let column_name = |i: usize| -> &str {
        if by_day {
            &table.rows[i].exam_type
        } else {
            &table.periods[i]
        }
    };
    let count = |j: usize, i: usize| {
        if by_day {
            table.rows[i].counts[j]
        } else {
            table.rows[j].counts[i]
        }
    };
    let row_total = |j: usize| {
        if by_day {
            table.period_totals[j]
        } else {
            table.rows[j].total
        }
    };
    let column_total = |i: usize| {
        if by_day {
            table.rows[i].total
        } else {
            table.period_totals[i]
        }
    };
    let corner_name = if by_day {
        t.col_exam_date()
    } else {
        t.col_exam_type()
    };

    let text_width = |text: &str, style: TextStyle| {
        let font = style.resolve(ui.style());
        ui.painter()
            .layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER)
            .size()
            .x
    };
    let longest = (0..data_rows)
        .map(row_name)
        .max_by_key(|name| name.chars().count())
        .unwrap_or_default();
    let row_style = if by_day {
        TextStyle::Monospace
    } else {
        TextStyle::Body
    };
    let name_width = text_width(longest, row_style).max(text_width(corner_name, TextStyle::Body));
    let name_width = (name_width + 24.0).min(MAX_NAME);
    let frozen = name_width + NUMBER;

    // Where each data column starts, and where the last one ends.
    let letter = text_width("0", TextStyle::Monospace);
    let mut starts = Vec::with_capacity(data_columns + 1);
    starts.push(0.0_f32);
    for i in 0..data_columns {
        let width = if by_day {
            let letters = column_name(i).chars().count() as f32;
            (letters * letter + 16.0).clamp(NUMBER, MAX_COLUMN)
        } else {
            NUMBER
        };
        starts.push(starts[i] + width);
    }

    // Data rows plus the totals row.
    let rows = data_rows + 1;
    let content = vec2(frozen + starts[data_columns], ROW * (rows + 1) as f32);
    let height = ROW * (rows.min(VISIBLE_ROWS) + 1) as f32 + ui.spacing().scroll.bar_width + 4.0;

    ScrollArea::both()
        .id_salt(("summary_table", by_day, what))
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
            // Columns behind the frozen ones or past the right edge are skipped.
            let first_column = starts[1..].partition_point(|end| *end <= viewport.min.x);
            let last_column =
                starts[..data_columns].partition_point(|start| *start < viewport.max.x - frozen);

            let column_x = |i: usize| origin.x + frozen + starts[i];
            let column_width = |i: usize| starts[i + 1] - starts[i];
            let row_y = |j: usize| origin.y + ROW * (j + 1) as f32;
            let left = origin.x + viewport.min.x;
            let top = origin.y + viewport.min.y;
            let right = origin.x + viewport.max.x.min(content.x);
            let background = |j: usize| if j.is_multiple_of(2) { stripe } else { card };
            let is_total = |j: usize| j == data_rows;
            let number = |n: usize, total: bool| {
                let text = RichText::new(n.to_string()).monospace();
                if total { text.strong() } else { text }
            };

            // Data cells.
            for j in first_row..last_row {
                let band = Rect::from_min_max(pos2(left, row_y(j)), pos2(right, row_y(j) + ROW));
                ui.painter().rect_filled(band, 0.0, background(j));
                for i in first_column..last_column {
                    let value = if is_total(j) {
                        column_total(i)
                    } else {
                        count(j, i)
                    };
                    let text = number(value, is_total(j));
                    let key = (j + 1, i + 2);
                    cell(ui, ids, key, column_x(i), row_y(j), column_width(i), text);
                }
            }

            // Frozen label and total columns, over the scrolled ones.
            for j in first_row..last_row {
                let band = Rect::from_min_size(pos2(left, row_y(j)), vec2(frozen, ROW));
                ui.painter().rect_filled(band, 0.0, background(j));
                let (name, total) = if is_total(j) {
                    (RichText::new(t.col_total()).strong(), table.grand_total)
                } else {
                    let name = RichText::new(row_name(j));
                    let name = if by_day { name.monospace() } else { name };
                    (name, row_total(j))
                };
                cell(ui, ids, (j + 1, 0), left, row_y(j), name_width, name);
                let total = number(total, true);
                cell(
                    ui,
                    ids,
                    (j + 1, 1),
                    left + name_width,
                    row_y(j),
                    NUMBER,
                    total,
                );
            }

            // Frozen header.
            let header = Rect::from_min_max(pos2(left, top), pos2(right, top + ROW));
            ui.painter().rect_filled(header, 0.0, card);
            for i in first_column..last_column {
                let text = RichText::new(column_name(i)).monospace().strong();
                cell(ui, ids, (0, i + 2), column_x(i), top, column_width(i), text);
            }
            let corner = Rect::from_min_size(pos2(left, top), vec2(frozen, ROW));
            ui.painter().rect_filled(corner, 0.0, card);
            let title = RichText::new(corner_name).strong();
            cell(ui, ids, (0, 0), left, top, name_width, title);
            let title = RichText::new(t.col_total()).strong();
            cell(ui, ids, (0, 1), left + name_width, top, NUMBER, title);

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
/// Names (column 0) are aligned left, numbers and column headers right.
fn cell(ui: &mut Ui, ids: Id, key: (usize, usize), x: f32, y: f32, width: f32, text: RichText) {
    let rect = Rect::from_min_size(pos2(x + 4.0, y), vec2(width - 8.0, ROW));
    let id = ids.with(("cell", key));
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
