//! The text components: a block of the engine's text, and the engine's own window drawn as rows of coloured
//! cells (`canvas`).

use super::*;
use unicode_width::UnicodeWidthChar;

/// Where `drawing` leaves the height of its rows, for a panel that scrolls it by whole rows: one per drawing.
pub(in crate::app) fn drawing_row_id(drawing: &str) -> egui::Id {
    egui::Id::new(("drawing_row", drawing))
}

impl<M: GameModel> App<M> {
    pub(super) fn text_block(&self, ui: &mut egui::Ui, block: &TextBlock) {
        let (font, wrap) = match block.role {
            Some(TextRole::TerminalOutput | TextRole::Banner) => (
                egui::TextStyle::Monospace.resolve(ui.style()),
                egui::TextWrapMode::Extend,
            ),
            Some(TextRole::Prompt) | None => (
                egui::TextStyle::Body.resolve(ui.style()),
                egui::TextWrapMode::Wrap,
            ),
        };
        let ground = tokens::ground(ui);
        let job = self.styled_job(&block.markup.shown(), &font, ground);
        let show = |ui: &mut egui::Ui| {
            ui.scope(|ui| {
                if let Some(tone) = block.tone {
                    ui.visuals_mut().override_text_color = Some(tone_color(tone));
                }
                ui.add(egui::Label::new(job).wrap_mode(wrap));
            });
        };
        // A banner is the screen's heading and keeps its height; any other text scrolls past a window's.
        if block.role == Some(TextRole::Banner) {
            ui.vertical_centered(show);
        } else {
            // The viewport is a whole number of lines tall, so none is cut across.
            let line = ui.fonts_mut(|f| f.row_height(&font));
            let lines = (ui.available_height() / line).floor().max(1.0);
            egui::ScrollArea::vertical()
                .max_height(lines * line)
                .auto_shrink(true)
                .show(ui, show);
        }
    }

    /// The engine's own window, a row of colored cells at a time, in a fixed-width font as large as
    /// lets the whole grid fit the window, so every cell keeps its column and row at any size.
    pub(super) fn canvas(&self, ui: &mut egui::Ui, canvas: &CanvasComponent) {
        // The room is what the dialog offers its list; it does not depend on the dialog's own size,
        // which follows the canvas.
        // A row's height rounds up to a whole pixel, which a row of slack each pays for.
        let room = egui::vec2(
            ui.available_width(),
            ui.available_height() - canvas.rows.len() as f32,
        );
        self.drawing(ui, (canvas.cols, &canvas.rows), room, "canvas");
    }

    /// `rows` of colored cells, `cols` wide, in a fixed-width font as large as lets them all fit `room`.
    pub(in crate::app) fn drawing(
        &self,
        ui: &mut egui::Ui,
        (cols, rows): (usize, &[crate::protocol::CanvasRow]),
        room: egui::Vec2,
        name: &str,
    ) {
        let unit = 100.0;
        let cell = ui
            .painter()
            .layout_no_wrap(
                "0".into(),
                egui::FontId::monospace(unit),
                egui::Color32::WHITE,
            )
            .size()
            / unit;
        let wide = room.x / (cols.max(1) as f32 * cell.x);
        let tall = room.y / (rows.len().max(1) as f32 * cell.y);
        // Only the width shrinks the font past the least readable size: columns past it would spill out of the window.
        let font = egui::FontId::monospace(tall.clamp(10.0, 40.0).min(wide).max(1.0));
        let colors = self.model.colors();
        let paint = |index: u8| {
            let c = colors.index(index);
            egui::Color32::from_rgb(c.0, c.1, c.2)
        };
        let window = tokens::ground(ui);
        let ink = |fg: u8, bg: u8| {
            let ground = if bg == 0 { window } else { paint(bg) };
            tokens::readable(colors.index(fg), ground)
        };
        // The rows touch; what follows the canvas keeps the theme's spacing.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let cell = ui
                .painter()
                .layout_no_wrap("0".into(), font.clone(), egui::Color32::WHITE)
                .size();
            ui.data_mut(|d| d.insert_temp(drawing_row_id(name), cell.y));
            for row in rows {
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(cols as f32 * cell.x, cell.y),
                    egui::Sense::hover(),
                );
                response.widget_info(|| {
                    let text: String = row.iter().map(|(text, ..)| text.as_str()).collect();
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text)
                });
                // Every glyph sits in its own cells, whatever width its font draws it: a column stays a column.
                let painter = ui.painter();
                let mut column = 0;
                for (text, fg, bg) in row {
                    let start = column;
                    let mut cells = Vec::new();
                    for glyph in text.chars() {
                        let width = glyph.width().unwrap_or(1);
                        cells.push((glyph, column, width));
                        column += width;
                    }
                    let at = |column: usize| rect.min.x + column as f32 * cell.x;
                    if *bg != 0 {
                        let fill =
                            egui::Rect::from_x_y_ranges(at(start)..=at(column), rect.y_range());
                        painter.rect_filled(fill, 0.0, paint(*bg));
                    }
                    for (glyph, column, width) in cells.into_iter().filter(|c| c.0 != ' ') {
                        let galley =
                            painter.layout_no_wrap(glyph.to_string(), font.clone(), ink(*fg, *bg));
                        let room = width as f32 * cell.x;
                        let place = egui::Rect::from_min_size(
                            egui::pos2(at(column), rect.min.y),
                            egui::vec2(room, cell.y),
                        );
                        painter.galley(place.min, galley, egui::Color32::WHITE);
                    }
                }
            }
        });
    }
}
