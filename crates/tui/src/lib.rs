//! Terminal client over the same `GameModel` as the egui client.

mod component;

use bn_client_core::colors::ColorMap;
use bn_client_core::localise::{Value as Arg, tr, tr_format};
use bn_client_core::protocol::{ItemListId, SidebarSide};
use bn_client_core::sidebar::{self as native, Body};
use bn_client_core::{
    ActionEntry, Failure, GameModel, Loading, MapMark, MarkRole, Pos, Rgb, interaction, keys,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Gauge, Paragraph, Wrap};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const LOG_LINES: usize = 6;
const SIDE_WIDTH: u16 = 36;
const PAGE: usize = 10;

pub struct TuiApp<M: GameModel> {
    pub model: M,
    quit: bool,
    /// Where the map cells were last drawn, for mouse clicks.
    map_cells: Rect,
    /// View coordinates of the first drawn cell.
    map_first: Pos,
    /// The view origin the last frame was drawn with; the model's own moves on the next poll.
    map_origin: Pos,
    /// The action list popup is open, with its highlighted row.
    actions_open: Option<usize>,
    /// Message log lines scrolled back from the newest.
    log_back: usize,
    /// The log's lines when last drawn.
    log_len: usize,
    /// The map square the mouse last hovered, in absolute coordinates.
    hovered: Option<Pos>,
    /// The state of the engine's 0.2 screens, which the components draw.
    components: component::View,
}

/// The sidebar's width in columns and whether it sits on the left: the game's panel options, else a default.
pub(crate) fn side_of(layout: Option<&native::Layout>) -> (u16, bool) {
    layout.map_or((SIDE_WIDTH, false), |l| {
        (
            l.width.min(u16::MAX as u32) as u16,
            l.side == SidebarSide::Left,
        )
    })
}

/// The rows a panel's contents take.
fn panel_lines(panel: &native::Panel) -> usize {
    match &panel.body {
        Body::Status(rows) => rows.len(),
        Body::Compass(directions) => directions.iter().map(|d| 1 + d.creatures.len()).sum(),
        Body::Log => 0,
        Body::Drawn(drawing) => drawing.rows.len(),
    }
}

fn color(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// The background the marks of a screen give view square `at`: a selected square, the edge of a mapgen border, a
/// corner of a mapgen stamp; the last mark over the square wins.
fn mark_bg(marks: &[MapMark], at: Pos) -> Option<Color> {
    marks.iter().rev().find_map(|m| {
        let inside = (m.min.x..=m.max.x).contains(&at.x) && (m.min.y..=m.max.y).contains(&at.y);
        let (side, end) = (
            [m.min.x, m.max.x].contains(&at.x),
            [m.min.y, m.max.y].contains(&at.y),
        );
        match m.role {
            MarkRole::Selection => inside.then_some(Color::Blue),
            MarkRole::OmtBorder => (inside && (side || end)).then_some(Color::DarkGray),
            MarkRole::Stamp => (side && end).then_some(Color::Magenta),
        }
    })
}

/// The game's key token for a terminal key, or `None` for keys the game has no name for.
pub(crate) fn token(key: KeyEvent) -> Option<String> {
    use keys::Key;
    let base = match key.code {
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Enter => Key::Enter,
        KeyCode::Tab | KeyCode::BackTab => Key::Tab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Esc => Key::Escape,
        KeyCode::F(n) => Key::F(n),
        _ => return None,
    };
    let mods = keys::Mods {
        ctrl: key.modifiers.contains(KeyModifiers::CONTROL),
        shift: key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT),
    };
    keys::name(base, mods)
}

impl<M: GameModel> TuiApp<M> {
    pub fn new(model: M) -> Self {
        Self {
            model,
            quit: false,
            map_cells: Rect::default(),
            map_first: Pos { x: 0, y: 0 },
            map_origin: Pos { x: 0, y: 0 },
            actions_open: None,
            log_back: 0,
            log_len: 0,
            hovered: None,
            components: Default::default(),
        }
    }

    pub fn quit(&self) -> bool {
        self.quit
    }

    /// Takes the effects and cues a terminal does not play; call between frames.
    pub fn tick(&mut self) {
        self.model.take_effects();
        self.model.take_cues();
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.model.failure().is_some() {
            if matches!(key.code, KeyCode::Char('r' | 'R')) {
                self.model.restart();
            }
            return;
        }
        if self.model.loading().is_some() {
            return;
        }
        if key.code == KeyCode::Esc {
            // Esc stops a running activity, whichever screen holds the input.
            let stopped = self.model.interrupt();
            if stopped {
                return;
            }
        }
        if interaction::holding(self.model.screens()).is_some() {
            return self.components.key(&mut self.model, key);
        }
        if let Some(row) = self.actions_open {
            return self.actions_key(row, key.code);
        }
        // F2 always opens the client's action list, which Tab does only where the engine leaves Tab unbound.
        if key.code == KeyCode::F(2) && !self.model.key_bound("F2") {
            self.actions_open = Some(0);
            return;
        }
        let token = token(key);
        if token.as_ref().is_some_and(|t| self.model.press(t)) {
            return;
        }
        match key.code {
            // Tab is the engine's when it binds it, even while a command keeps it from running now.
            KeyCode::Tab if !token.is_some_and(|t| self.model.key_bound(&t)) => {
                self.actions_open = Some(0)
            }
            // Paging stops at the oldest line, so the way back down is as long as the way up.
            KeyCode::PageUp => {
                self.log_back =
                    (self.log_back + LOG_LINES).min(self.log_len.saturating_sub(LOG_LINES))
            }
            KeyCode::PageDown => self.log_back = self.log_back.saturating_sub(LOG_LINES),
            _ => {}
        }
    }

    fn absolute(&self, view: Pos) -> Pos {
        let origin = self.model.origin();
        Pos {
            x: view.x + origin.x,
            y: view.y + origin.y,
        }
    }

    fn view(&self, absolute: Pos) -> Pos {
        let origin = self.model.origin();
        Pos {
            x: absolute.x - origin.x,
            y: absolute.y - origin.y,
        }
    }

    fn actions_key(&mut self, row: usize, code: KeyCode) {
        let actions = self.model.actions();
        let last = actions.len().saturating_sub(1);
        match code {
            KeyCode::Up => self.actions_open = Some(row.saturating_sub(1)),
            KeyCode::Down => self.actions_open = Some((row + 1).min(last)),
            KeyCode::PageUp => self.actions_open = Some(row.saturating_sub(PAGE)),
            KeyCode::PageDown => self.actions_open = Some((row + PAGE).min(last)),
            KeyCode::Enter => {
                self.actions_open = None;
                if let Some(a) = actions.get(row) {
                    self.model.invoke_action(&a.id);
                }
            }
            KeyCode::Esc | KeyCode::Tab => self.actions_open = None,
            _ => {}
        }
    }

    /// The mouse as the game reads it: hovering a map cell asks for its
    /// native description (or moves the engine's own cursor), the left click travels there (the first
    /// click shows the route), the right click is the engine's context click.
    pub fn handle_mouse(&mut self, ev: MouseEvent) {
        if component::placement(self.model.screens()).is_some() {
            if ev.kind == MouseEventKind::Down(MouseButton::Left) {
                self.components.click(&mut self.model, ev.column, ev.row);
            }
            return;
        }
        if self.model.loading().is_some() {
            return;
        }
        let area = self.map_cells;
        let inside = (area.x..area.x + area.width).contains(&ev.column)
            && (area.y..area.y + area.height).contains(&ev.row);
        if !inside {
            // Off the map, the pointer is on no square.
            self.hovered = None;
            return;
        }
        // The square drawn under the pointer, in the view the model has now.
        let drawn = Pos {
            x: self.map_first.x + i32::from(ev.column - area.x) + self.map_origin.x,
            y: self.map_first.y + i32::from(ev.row - area.y) + self.map_origin.y,
        };
        let view = self.view(drawn);
        match ev.kind {
            MouseEventKind::Moved => {
                self.hovered = Some(self.absolute(view));
                if !self.model.aim(view, false) {
                    self.model.hover(view);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if !self.model.aim(view, true) {
                    // The engine plans the route; a repeat click walks it.
                    self.model.travel(view);
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.model.context_click(view);
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, f: &mut Frame) {
        if let Some(failure) = self.model.failure() {
            return Self::draw_failure(f, &failure);
        }
        let placement = component::placement(self.model.screens());
        if placement == Some(component::Placement::Full) {
            return self
                .components
                .draw(f, &mut self.model, component::Placement::Full);
        }
        if let Some(loading) = self.model.loading() {
            return Self::draw_loading(f, &loading);
        }
        let layout = self.model.sidebar_layout();
        let log_shown = layout.as_ref().is_none_or(native::Layout::has_log);
        let [main, status, log] = Layout::vertical([
            Constraint::Min(5),
            Constraint::Length(1),
            Constraint::Length(if log_shown { LOG_LINES as u16 + 2 } else { 0 }),
        ])
        .areas(f.area());
        let (width, left) = side_of(layout.as_ref());
        let width = width.min(main.width / 2);
        let [map, side] = match left {
            true => {
                let [side, map] =
                    Layout::horizontal([Constraint::Length(width), Constraint::Min(10)])
                        .areas(main);
                [map, side]
            }
            false => {
                Layout::horizontal([Constraint::Min(10), Constraint::Length(width)]).areas(main)
            }
        };
        self.components.set_sidebar(side, left);
        // The game's panels, else the status rows alone under no heading.
        let panels = match &layout {
            Some(l) => l.panels.clone(),
            None => vec![native::Panel {
                id: String::new(),
                label: String::new(),
                height: None,
                body: Body::Status(self.model.sidebar()),
            }],
        };
        let panels = panels
            .into_iter()
            .filter(|p| p.body != Body::Log && p.body != Body::Status(vec![]))
            .collect::<Vec<_>>();
        let heights = panels
            .iter()
            .map(|p| Constraint::Max(panel_lines(p) as u16 + 2));
        let areas = Layout::vertical(heights.chain([Constraint::Min(3), Constraint::Length(12)]))
            .split(side);
        let (actions, items) = (areas[panels.len()], areas[panels.len() + 1]);
        self.draw_map(f, map);
        for (panel, area) in panels.iter().zip(areas.iter()) {
            Self::draw_panel(f, *area, panel, self.model.colors());
        }
        self.draw_actions(f, actions);
        self.draw_items(f, items);
        f.render_widget(Paragraph::new(self.status_line(log_shown)), status);
        // The game's own lines in their colours with repeat counts, then the client's command results.
        let native = self.model.native_log().iter().map(|l| {
            let style = l.color.map_or(Style::new(), |c| Style::new().fg(color(c)));
            Line::styled(l.shown(), style)
        });
        let commands = self
            .model
            .messages()
            .iter()
            .map(|m| Line::styled(m.as_str(), Style::new().fg(Color::DarkGray)));
        // Sounds the game did not log fade from light to dark gray as they age.
        let sounds = self.model.sounds().into_iter().map(|s| {
            let shade = (190.0 * s.alpha) as u8;
            Line::styled(s.text, Style::new().fg(Color::Rgb(shade, shade, shade)))
        });
        let all = native.chain(commands).chain(sounds).collect::<Vec<_>>();
        self.log_len = all.len();
        let end = all.len().saturating_sub(self.log_back.min(all.len()));
        let lines = all[end.saturating_sub(LOG_LINES)..end].to_vec();
        if log_shown {
            f.render_widget(
                Paragraph::new(lines).block(
                    self.model
                        .log_label()
                        .map_or_else(Block::bordered, |l| Block::bordered().title(l)),
                ),
                log,
            );
        }
        if let Some(row) = self.actions_open {
            self.draw_action_list(f, row);
        }
        if placement == Some(component::Placement::Over) {
            self.components
                .draw(f, &mut self.model, component::Placement::Over);
        }
    }

    /// The pressed command and its stage, then what the engine says of the hovered square and of the
    /// square under its own cursor; with the log panel off (`log_shown` false), the client's last line too.
    fn status_line(&mut self, log_shown: bool) -> String {
        let command = self
            .model
            .command()
            .map_or_else(|| tr("Ready"), |s| s.line());
        let command = match self.model.busy() {
            true => tr_format("%s [Esc: interrupt]", &[Arg::Text(command)]),
            false => command,
        };
        // What the engine's mouse view prints for the hovered square, once it has answered.
        let hover = self
            .hovered
            .and_then(|at| self.model.hover_text(self.view(at)))
            .map(|lines| format!(" | {}", lines.join(" / ")))
            .unwrap_or_default();
        // What a target screen of the engine says: a zone's area step, the map editor's square and keys,
        // the look window's description of the square under the cursor.
        let note = self
            .model
            .aiming()
            .map(|note| format!(" | {note}"))
            .unwrap_or_default();
        // With the log panel off, the client's own results and errors are said here instead.
        let said = match log_shown {
            false => self.model.messages().last().map(|m| format!(" | {m}")),
            true => None,
        };
        format!("{command}{hover}{note}{}", said.unwrap_or_default())
    }

    /// The engine is gone or silent: its last stderr lines and how to restart.
    fn draw_failure(f: &mut Frame, failure: &Failure) {
        let mut lines = vec![Line::from(failure.message.clone()), Line::from("")];
        if let Some(engine) = &failure.engine {
            lines.push(Line::from(tr_format(
                "Engine: %s",
                &[Arg::Text(engine.display().to_string())],
            )));
            lines.push(Line::from(""));
        }
        if !failure.stderr.is_empty() {
            lines.push(Line::from(tr("Last engine output:")));
            lines.extend(failure.stderr.iter().map(|l| Line::from(l.clone())));
            lines.push(Line::from(""));
        }
        lines.push(Line::from(tr("R: restart the engine    Ctrl-C: quit")));
        f.render_widget(Paragraph::new(lines), f.area());
    }

    /// Title, a progress bar over the steps, and the step list (the splash image is skipped).
    fn draw_loading(f: &mut Frame, loading: &Loading) {
        let total = loading.entries.len();
        let step = (loading.index + 1).min(total);
        let [title, bar, list] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Min(1),
        ])
        .areas(f.area());
        f.render_widget(
            Paragraph::new(Line::styled(
                loading.title.clone(),
                Style::new().add_modifier(Modifier::BOLD),
            )),
            title,
        );
        let ratio = if total == 0 {
            0.0
        } else {
            step as f64 / total as f64
        };
        f.render_widget(
            Gauge::default()
                .block(Block::bordered())
                .ratio(ratio)
                .label(format!("{step}/{total}")),
            bar,
        );
        let lines = loading
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| match i == loading.index {
                true => Line::styled(format!("> {e}"), Style::new().add_modifier(Modifier::BOLD)),
                false => Line::raw(format!("  {e}")),
            });
        let offset = (loading.index + 1).saturating_sub(usize::from(list.height));
        f.render_widget(Paragraph::new(lines.skip(offset).collect::<Vec<_>>()), list);
    }

    fn draw_map(&mut self, f: &mut Frame, area: Rect) {
        let block = Block::bordered().title(tr("Map"));
        let inner = block.inner(area);
        f.render_widget(block, area);
        self.model.set_viewport(Pos {
            x: i32::from(inner.width),
            y: i32::from(inner.height),
        });
        let size = self.model.size();
        if size.x <= 0 || size.y <= 0 {
            self.map_cells = Rect::default();
            f.render_widget(Paragraph::new(tr("No map loaded")), inner);
            return;
        }
        let player = self.model.player();
        // The part of the view that fits, centred on the player when the view is larger than the room.
        let window = |centre: i32, len: i32, avail: u16| {
            let avail = i32::from(avail).min(len);
            let start = (centre - avail / 2).clamp(0, len - avail);
            (start, avail)
        };
        let (x0, w) = window(player.x, size.x, inner.width);
        let (y0, h) = window(player.y, size.y, inner.height);
        // A view smaller than the room sits in the middle of it.
        let cells = Rect::new(
            inner.x + (inner.width - w as u16) / 2,
            inner.y + (inner.height - h as u16) / 2,
            w as u16,
            h as u16,
        );
        self.map_cells = cells;
        self.map_first = Pos { x: x0, y: y0 };
        self.map_origin = self.model.origin();
        let route = self.model.route();
        // The engine's own cursor (look, aiming, a zone's area) when it owns one.
        let cursor = self.model.focus();
        let marks = self.model.marks();
        let lines = (y0..y0 + h)
            .map(|y| {
                let mut spans = vec![];
                let mut skip = 0;
                for x in x0..x0 + w {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let at = Pos { x, y };
                    let cell = self.model.cell(at);
                    let (mut glyph, mut style) = (cell.glyph, Style::new().fg(color(cell.color)));
                    if let Some(bg) = cell.bg {
                        style = style.bg(color(bg));
                    }
                    if at != player && route.contains(&at) {
                        (glyph, style) = ('*', Style::new().fg(Color::Yellow));
                    }
                    if let Some(bg) = mark_bg(&marks, at) {
                        style = style.bg(bg);
                    }
                    if cursor == Some(at) {
                        style = style.add_modifier(Modifier::REVERSED);
                    }
                    // A wide glyph covers the next cell; one with no width would shift the row.
                    match glyph.width() {
                        Some(2) => skip = 1,
                        Some(1) => {}
                        _ => glyph = ' ',
                    }
                    spans.push(Span::styled(glyph.to_string(), style));
                }
                Line::from(spans)
            })
            .collect::<Vec<_>>();
        f.render_widget(Paragraph::new(lines), cells);
    }

    /// One panel of the sidebar under the engine's label.
    fn draw_panel(f: &mut Frame, area: Rect, panel: &native::Panel, colors: &ColorMap) {
        match &panel.body {
            Body::Status(rows) => Self::draw_status(f, area, &panel.label, rows),
            Body::Compass(directions) => {
                let lines = directions.iter().flat_map(|d| {
                    let creatures = d.creatures.iter().map(|c| {
                        let glyph = Span::styled(
                            c.cell.glyph.to_string(),
                            Style::new().fg(color(c.cell.color)),
                        );
                        Line::from(vec![
                            glyph,
                            Span::raw(format!(" {} {}", c.name, c.distance)),
                        ])
                    });
                    std::iter::once(Line::raw(d.label.as_str())).chain(creatures)
                });
                f.render_widget(
                    Paragraph::new(lines.collect::<Vec<_>>())
                        .block(Block::bordered().title(panel.label.as_str())),
                    area,
                );
            }
            Body::Log => {}
            Body::Drawn(drawing) => {
                f.render_widget(
                    Paragraph::new(component::drawn_lines(&drawing.rows, colors)),
                    area,
                );
            }
        }
    }

    /// The engine's sidebar rows, each span in its native colour.
    fn draw_status(f: &mut Frame, area: Rect, title: &str, rows: &[bn_client_core::sidebar::Line]) {
        let lines = rows.iter().map(|row| {
            let spans = row.iter().filter(|s| !s.text.is_empty());
            let spans = spans.flat_map(|s| {
                let runs = s.runs().into_iter();
                let runs = runs.map(|r| Span::styled(r.text, Style::new().fg(color(r.color))));
                std::iter::once(Span::raw(" "))
                    .chain(runs)
                    .collect::<Vec<_>>()
            });
            Line::from(spans.skip(1).collect::<Vec<_>>())
        });
        f.render_widget(
            Paragraph::new(lines.collect::<Vec<_>>()).block(Block::bordered().title(title)),
            area,
        );
    }

    fn draw_actions(&mut self, f: &mut Frame, area: Rect) {
        let lines = self
            .model
            .actions()
            .iter()
            .map(|a| Line::raw(action_label(a)))
            .collect::<Vec<_>>();
        f.render_widget(
            Paragraph::new(lines).block(Block::bordered().title(tr("Actions"))),
            area,
        );
    }

    fn draw_items(&mut self, f: &mut Frame, area: Rect) {
        let section = |title: &str, items: &[String]| {
            let head = Line::styled(title.to_string(), Style::new().add_modifier(Modifier::BOLD));
            let row = |item: &String| {
                let runs = self.model.styled(item).into_iter();
                Line::from(
                    runs.map(|run| match run.color {
                        Some(c) => Span::styled(run.text, Style::new().fg(color(c))),
                        None => Span::raw(run.text),
                    })
                    .collect::<Vec<_>>(),
                )
            };
            std::iter::once(head)
                .chain(items.iter().map(row))
                .collect::<Vec<_>>()
        };
        let lines = self
            .model
            .item_lists()
            .iter()
            .flat_map(|list| {
                let items = match list.id {
                    ItemListId::Ground => self.model.ground(),
                    ItemListId::Inventory => self.model.inventory(),
                };
                section(&list.label.shown(), items)
            })
            .collect::<Vec<_>>();
        f.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(Block::bordered()),
            area,
        );
    }

    fn draw_action_list(&mut self, f: &mut Frame, row: usize) {
        let rows = self
            .model
            .actions()
            .iter()
            .map(|a| {
                (
                    String::new(),
                    vec![Span::raw(action_label(a))],
                    Style::new(),
                )
            })
            .collect();
        let title = tr("Actions");
        let popup = Popup {
            title: &title,
            rows,
            selected: row,
        };
        Self::draw_popup(f, &popup);
    }

    /// A centred box of rows, scrolled to keep the highlighted one visible.
    fn draw_popup(f: &mut Frame, popup: &Popup) {
        let area = f.area();
        let width = popup_width(popup).clamp(30, 100).min(area.width);
        let height = (popup.rows.len() as u16 + 2).min(area.height);
        let rect = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        f.render_widget(Clear, rect);
        let block = Block::bordered().title(popup.title.to_string());
        let list = block.inner(rect);
        f.render_widget(block, rect);
        let offset = (popup.selected + 1).saturating_sub(usize::from(list.height));
        f.render_widget(Paragraph::new(row_lines(popup, offset)), list);
    }
}

/// The columns a popup's widest row takes, with its border.
fn popup_width(popup: &Popup) -> u16 {
    let rows = popup
        .rows
        .iter()
        .map(|(k, l, _)| k.width() + Line::from(l.clone()).width() + 2);
    rows.max().unwrap_or(0) as u16 + 2
}

/// The rows from `offset` on: the native key column in light green, the cursor row reversed whole.
fn row_lines(popup: &Popup, offset: usize) -> Vec<Line<'static>> {
    popup
        .rows
        .iter()
        .enumerate()
        .skip(offset)
        .map(|(i, (key, label, style))| {
            let on = i == popup.selected;
            let green = match on {
                true => Style::new(),
                false => Style::new().fg(Color::LightGreen),
            };
            let line = Line::from(
                [
                    Span::raw(if on { "> " } else { "  " }),
                    Span::styled(key.clone(), green),
                ]
                .into_iter()
                .chain(label.clone())
                .collect::<Vec<_>>(),
            );
            match on {
                true => line.style(style.add_modifier(Modifier::REVERSED)),
                false => line.style(*style),
            }
        })
        .collect()
}

/// A popup row: its native key (empty or padded), label and style.
type PopupRow = (String, Vec<Span<'static>>, Style);

/// What `draw_popup` shows.
struct Popup<'a> {
    title: &'a str,
    /// Each row's native key (empty or padded), label and style.
    rows: Vec<PopupRow>,
    selected: usize,
}

fn action_label(a: &ActionEntry) -> String {
    match a.keys.is_empty() {
        true => a.name.clone(),
        false => format!("{} [{}]", a.name, a.keys.join(", ")),
    }
}
