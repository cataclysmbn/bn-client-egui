use crate::common::{connected, fixture, session};
use bn_client_core::transport::ScriptHandle;
use bn_client_core::{EngineModel, FakeModel, GameModel, Pos, Rgb};
use bn_client_tui::TuiApp;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;
use serde_json::{Value, json};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ch(c: char) -> KeyEvent {
    key(KeyCode::Char(c))
}

fn render<M: GameModel>(app: &mut TuiApp<M>) -> Terminal<TestBackend> {
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| app.draw(f)).unwrap();
    t
}

fn text(t: &Terminal<TestBackend>) -> String {
    let b = t.backend().buffer();
    b.content()
        .chunks(b.area.width as usize)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn submits(h: &ScriptHandle) -> Vec<Value> {
    h.sent()
        .into_iter()
        .filter(|m| m["method"] == "bn.command.submit")
        .collect()
}

fn engine() -> (TuiApp<EngineModel>, ScriptHandle) {
    let (t, h) = session();
    let t = t
        .on("bn.command.submit", vec![fixture("submit_result")])
        .on("bn.command.submit", vec![fixture("submit_result")]);
    (TuiApp::new(connected(t)), h)
}

/// The engine's look and diagonal movement actions with their keys, as `bn.events` sends them.
fn engine_with_look() -> (TuiApp<EngineModel>, ScriptHandle) {
    let (mut app, h) = engine();
    let actions: Vec<_> = [
        ("look", &[";", "x"][..]),
        ("RIGHT", &["RIGHT", "l"]),
        ("LEFT", &["LEFT", "h"]),
        ("UP", &["UP", "k"]),
        ("DOWN", &["DOWN", "j"]),
        ("LEFTUP", &["HOME", "y"]),
        ("RIGHTUP", &["PPAGE", "u"]),
        ("LEFTDOWN", &["END", "b"]),
        ("RIGHTDOWN", &["NPAGE", "n"]),
    ]
    .iter()
    .map(|(id, keys)| json!({"id": id, "name": id, "keys": keys}))
    .collect();
    h.push(
        json!({"jsonrpc":"2.0","method":"bn.events","params":{"epoch":"e7f3","events":[{
        "sequence":"41","revision":"32","type":"interaction.changed",
        "changes":{"interaction":{"boundary_id":"b:13",
            "readiness":{"phase":"playing","game_ready":true,
                "accepts_interaction_commands":true,"accepts_registered_actions":true},
            "actions": actions, "stack": crate::common::map_stack()}}}]}}),
    );
    app.model.poll();
    (app, h)
}

/// The actions of a menu's input context with their keys, as the engine sends them.
fn menu_actions() -> Value {
    json!([
        {"id":"UP","name":"Up","keys":["UP"]},
        {"id":"DOWN","name":"Down","keys":["DOWN"]},
        {"id":"PAGE_UP","name":"Page up","keys":["PPAGE"]},
        {"id":"PAGE_DOWN","name":"Page down","keys":["NPAGE"]},
        {"id":"NEXT_TAB","name":"Next tab","keys":["RIGHT"]},
        {"id":"PREV_TAB","name":"Previous tab","keys":["LEFT"]},
        {"id":"CONFIRM","name":"Confirm","keys":["RETURN","x"]},
        {"id":"QUIT","name":"Cancel","keys":["ESC"]}
    ])
}

fn sent_actions(h: &ScriptHandle) -> Vec<Value> {
    submits(h)
        .iter()
        .map(|s| s["params"]["operation"]["action_id"].clone())
        .collect()
}

/// The menu `fixture` event with the menu actions.
fn menu_event(mut menu: Value) -> Value {
    menu["params"]["events"][0]["changes"]["interaction"]["actions"] = menu_actions();
    menu
}

fn open_menu(app: &mut TuiApp<EngineModel>, h: &ScriptHandle) {
    for name in ["events_41_walk", "events_42_message"] {
        h.push(fixture(name));
    }
    h.push(menu_event(fixture("events_43_menu")));
    app.model.poll();
}

#[test]
fn fake_model_renders_map_player_items_and_log() {
    let mut app = TuiApp::new(FakeModel::default());
    let t = render(&mut app);
    let s = text(&t);
    assert!(s.contains('@') && s.contains("Rusty knife") && s.contains("Flashlight"));
    assert!(s.contains("Welcome to the prototype."));
}

#[test]
fn engine_map_uses_glyphs_and_game_colors_and_lists_actions_with_keys() {
    let (mut app, _h) = engine();
    let t = render(&mut app);
    let s = text(&t);
    assert!(s.contains('Z') && s.contains('#'));
    assert!(s.contains("Move right [RIGHT, l]"), "{s}");
    let zombie = t
        .backend()
        .buffer()
        .content()
        .iter()
        .find(|c| c.symbol() == "Z")
        .unwrap();
    assert_eq!(
        zombie.fg,
        Color::Rgb(110, 240, 110),
        "light_green from the default palette"
    );
}

#[test]
fn game_keys_run_actions_but_a_menu_has_its_own_keys() {
    let (mut app, h) = engine();
    app.handle_key(ch('k'));
    assert_eq!(
        submits(&h)[0]["params"]["operation"],
        json!({"kind":"action","action_id":"UP"})
    );
    let (mut app, h) = engine();
    open_menu(&mut app, &h);
    app.handle_key(ch('k'));
    assert!(submits(&h).is_empty(), "k is bound to nothing in the menu");
}

#[test]
fn arrow_keys_are_the_game_direction_keys() {
    let (mut app, h) = engine();
    app.handle_key(key(KeyCode::Right));
    assert_eq!(
        submits(&h)[0]["params"]["operation"],
        json!({"kind":"action","action_id":"RIGHT"})
    );
}

#[test]
fn ctrl_c_quits_and_plain_keys_do_not() {
    let mut app = TuiApp::new(FakeModel::default());
    app.handle_key(ch('c'));
    assert!(!app.quit());
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(app.quit());
}

#[test]
fn cells_without_a_background_use_the_default_one() {
    let _ = Rgb(0, 0, 0);
    let (mut app, _h) = engine();
    let t = render(&mut app);
    let wall = t
        .backend()
        .buffer()
        .content()
        .iter()
        .find(|c| c.symbol() == "#")
        .unwrap();
    assert_eq!(wall.bg, Color::Reset);
}

fn loading(index: u32) -> Value {
    json!({"jsonrpc":"2.0","method":"bn.loading","params":{"epoch":"e7f3","title":"Loading world",
      "entries":["Loading items","Loading monsters","Finalizing"],"index":index,"image":{"path":"gfx/a.png"}}})
}

#[test]
fn loading_screen_shows_title_progress_bar_and_steps_instead_of_the_map() {
    let (mut app, h) = engine();
    h.push(loading(1));
    app.model.poll();
    let s = text(&render(&mut app));
    for want in [
        "Loading world",
        "2/3",
        "Loading items",
        "> Loading monsters",
        "Finalizing",
    ] {
        assert!(s.contains(want), "{want} in:\n{s}");
    }
    assert!(!s.contains("Actions"), "game UI hidden:\n{s}");
}

#[test]
fn loading_screen_goes_away_when_the_engine_is_done() {
    let (mut app, h) = engine();
    h.push(loading(0));
    h.push(json!({"jsonrpc":"2.0","method":"bn.loading","params":{"epoch":"e7f3","done":true}}));
    app.model.poll();
    let s = text(&render(&mut app));
    assert!(s.contains("Actions") && !s.contains("Loading world"));
}

#[test]
fn keys_do_not_reach_the_game_while_loading() {
    let (mut app, h) = engine();
    h.push(loading(0));
    app.model.poll();
    app.handle_key(ch('k'));
    assert!(submits(&h).is_empty());
}

#[test]
fn map_viewport_is_declared_from_the_terminal_size_and_redeclared_on_resize() {
    let (t, h) = session();
    let t = t.on(
        "bn.viewport",
        vec![json!({"jsonrpc":"2.0","id":null,"result":{}})],
    );
    let mut app = TuiApp::new(connected(t));
    let viewports = |h: &ScriptHandle| {
        h.sent()
            .into_iter()
            .filter(|s| s["method"] == "bn.viewport")
            .map(|s| s["params"].clone())
            .collect::<Vec<_>>()
    };
    let draw = |app: &mut TuiApp<EngineModel>, w, hgt| {
        let mut t = Terminal::new(TestBackend::new(w, hgt)).unwrap();
        t.draw(|f| app.draw(f)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        app.model.poll();
    };
    // Map pane = width - 36 side panel - 2 borders; height - 1 status - 8 log - 2 borders.
    draw(&mut app, 120, 40);
    assert_eq!(viewports(&h), [json!({"cols": 82, "rows": 29})]);
    draw(&mut app, 100, 30);
    assert_eq!(viewports(&h).last(), Some(&json!({"cols": 62, "rows": 19})));
}

#[test]
fn a_view_larger_than_the_terminal_scrolls_to_keep_the_player_in_the_middle() {
    let mut app = TuiApp::new(FakeModel::default());
    for _ in 0..10 {
        app.handle_key(key(KeyCode::Down));
    }
    let mut t = Terminal::new(TestBackend::new(60, 22)).unwrap();
    t.draw(|f| app.draw(f)).unwrap();
    let buf = t.backend().buffer();
    let at = (0..buf.area.height)
        .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buf[(x, y)].symbol() == "@")
        .unwrap();
    // 11 map rows inside the border: the player is on the middle one.
    assert_eq!(at.1, 1 + 11 / 2);
}

#[test]
fn status_line_shows_ready_then_the_command_and_its_stage() {
    let (mut app, _h) = engine();
    let ready = text(&render(&mut app));
    assert!(ready.contains("Ready"), "{ready}");
    app.handle_key(ch('k'));
    let s = text(&render(&mut app));
    assert!(!s.contains("Ready") && s.contains("Move up"), "{s}");
}

#[test]
fn the_look_key_runs_the_engines_own_look_action() {
    let (mut app, h) = engine_with_look();
    app.handle_key(ch('x'));
    assert_eq!(sent_actions(&h), [json!("look")]);
    assert!(
        !text(&render(&mut app)).contains("Look ("),
        "no client look note"
    );
}

#[test]
fn clicking_a_map_cell_travels_there() {
    let (mut app, h) = engine();
    let t = render(&mut app);
    let me = app.model.player();
    let buf = t.backend().buffer();
    let (px, py) = (0..buf.area.height)
        .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buf[(x, y)].symbol() == "@")
        .unwrap();
    assert_eq!(me.x, me.x);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: px + 2,
        row: py,
        modifiers: KeyModifiers::NONE,
    });
    let sent = submits(&h);
    assert_eq!(sent[0]["params"]["operation"]["kind"], "travel");
    let want = app.model.origin().x + me.x + 2;
    assert_eq!(sent[0]["params"]["operation"]["pos"]["x"], want);
}

#[test]
fn clicks_outside_the_map_or_under_a_menu_do_nothing() {
    let (mut app, h) = engine();
    render(&mut app);
    let click = |column, row| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    app.handle_mouse(click(99, 29));
    open_menu(&mut app, &h);
    render(&mut app);
    app.handle_mouse(click(20, 10));
    assert!(submits(&h).is_empty());
}

#[test]
fn a_click_hands_the_square_to_the_models_travel() {
    let mut app = TuiApp::new(FakeModel::default());
    let start = app.model.player();
    let t = render(&mut app);
    let buf = t.backend().buffer();
    let (px, py) = (0..buf.area.height)
        .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buf[(x, y)].symbol() == "@")
        .unwrap();
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: px + 3,
        row: py,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.model.player().x, start.x + 3);
}

#[test]
fn tab_opens_the_action_list_and_enter_runs_the_highlighted_action() {
    let (mut app, h) = engine();
    app.handle_key(key(KeyCode::Tab));
    let s = text(&render(&mut app));
    assert!(s.contains("> Move right"), "{s}");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(submits(&h).len(), 1);
    assert!(!text(&render(&mut app)).contains("> "), "list closed");
}

#[test]
fn page_up_scrolls_the_message_log_back_and_page_down_returns() {
    let mut app = TuiApp::new(FakeModel::default());
    for i in 0..20 {
        app.model.say(format!("line {i}"));
    }
    assert!(text(&render(&mut app)).contains("line 19"));
    app.handle_key(key(KeyCode::PageUp));
    let s = text(&render(&mut app));
    assert!(!s.contains("line 19") && s.contains("line 13"), "{s}");
    app.handle_key(key(KeyCode::PageDown));
    assert!(text(&render(&mut app)).contains("line 19"));
}

#[test]
fn page_down_after_paging_past_the_oldest_line_moves_at_once() {
    let mut app = TuiApp::new(FakeModel::default());
    for i in 0..20 {
        app.model.say(format!("line {i}"));
    }
    render(&mut app);
    for _ in 0..10 {
        app.handle_key(key(KeyCode::PageUp));
    }
    let oldest = text(&render(&mut app));
    assert!(oldest.contains("line 0"), "{oldest}");
    app.handle_key(key(KeyCode::PageDown));
    let s = text(&render(&mut app));
    assert!(
        !s.contains("line 0 ") && s.contains("line 6 ") && s.contains("line 10 "),
        "{s}"
    );
}

#[test]
fn wide_map_glyphs_do_not_shift_the_rest_of_the_row() {
    struct Wide(FakeModel);
    impl GameModel for Wide {
        fn size(&self) -> Pos {
            self.0.size()
        }
        fn cell(&self, at: Pos) -> bn_client_core::Cell {
            let mut c = self.0.cell(at);
            if at.x == 3 {
                c.glyph = '木';
            }
            c
        }
        fn player(&self) -> Pos {
            self.0.player()
        }
        fn ground(&self) -> &[String] {
            self.0.ground()
        }
        fn inventory(&self) -> &[String] {
            self.0.inventory()
        }
        fn ground_ids(&self) -> Vec<String> {
            vec![]
        }
        fn inventory_ids(&self) -> Vec<String> {
            vec![]
        }
        fn pick_up(&mut self, _: &str) {}
        fn drop_item(&mut self, _: &str) {}
        fn messages(&self) -> &[String] {
            self.0.messages()
        }
        fn say(&mut self, t: String) {
            self.0.say(t)
        }
    }
    let mut app = TuiApp::new(Wide(FakeModel::default()));
    let t = render(&mut app);
    let buf = t.backend().buffer();
    let y = (0..buf.area.height)
        .find(|&y| (0..buf.area.width).any(|x| buf[(x, y)].symbol() == "木"))
        .unwrap();
    let x = (0..buf.area.width)
        .find(|&x| buf[(x, y)].symbol() == "木")
        .unwrap();
    // The glyph owns two columns: the cell after it is the wide glyph's continuation, not the next map cell.
    let row = (0..buf.area.width)
        .map(|c| buf[(c, y)].symbol())
        .collect::<String>();
    assert!(row.contains("木"), "{row}");
    assert_eq!(buf[(x + 1, y)].symbol().trim(), "");
}

#[test]
fn loading_step_list_scrolls_to_keep_the_current_step_visible() {
    let (mut app, h) = engine();
    let entries = (0..100).map(|i| format!("Step {i}")).collect::<Vec<_>>();
    h.push(json!({"jsonrpc":"2.0","method":"bn.loading","params":{"epoch":"e7f3","title":"Loading world",
      "entries":entries,"index":80}}));
    app.model.poll();
    let s = text(&render(&mut app));
    assert!(s.contains("> Step 80") && !s.contains("Step 3 "), "{s}");
}

fn interrupts(h: &ScriptHandle) -> usize {
    h.sent_methods()
        .iter()
        .filter(|m| *m == "bn.interrupt")
        .count()
}

#[test]
fn esc_interrupts_the_running_command_and_the_status_line_says_so() {
    let (mut app, h) = engine();
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(interrupts(&h), 0, "nothing is running");
    assert!(!text(&render(&mut app)).contains("Esc: interrupt"));
    app.handle_key(ch('l'));
    assert!(app.model.busy());
    assert!(text(&render(&mut app)).contains("Esc: interrupt"));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(interrupts(&h), 1);
}

/// Esc interrupts a running command first, as at the map, even while a screen without a description holds the input.
#[test]
fn esc_interrupts_the_running_command_under_a_screen_without_a_description() {
    let (mut app, h) = engine();
    app.handle_key(ch('l'));
    assert!(app.model.busy());
    h.push(crate::common::undescribed_screen_event());
    app.model.poll();
    assert!(app.model.busy());
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(interrupts(&h), 1);
}

#[test]
fn control_function_navigation_and_numpad_keys_reach_the_engines_actions() {
    let (t, h) = session();
    let t = (0..6).fold(t, |t, _| {
        t.on("bn.command.submit", vec![fixture("submit_result")])
    });
    let mut app = TuiApp::new(connected(t));
    h.push(
        json!({"jsonrpc":"2.0","method":"bn.events","params":{"epoch":"e7f3","events":[{
        "sequence":"41","revision":"32","type":"interaction.changed",
        "changes":{"interaction":{"boundary_id":"b:13",
            "readiness":{"phase":"playing","game_ready":true,
                "accepts_interaction_commands":true,"accepts_registered_actions":true},
            "actions":[{"id":"save","name":"Save","keys":["CTRL+S"]},
                       {"id":"help","name":"Help","keys":["F1"]},
                       {"id":"back","name":"Back","keys":["BACKTAB"]},
                       {"id":"pause","name":"Pause","keys":[".","NUMPAD_5"]},
                       {"id":"up","name":"Page","keys":["PPAGE"]},
                       {"id":"del","name":"Del","keys":["DELETE"]}],
            "stack": crate::common::map_stack()}}}]}}),
    );
    app.model.poll();
    let sent = |app: &mut TuiApp<EngineModel>, e: KeyEvent| {
        app.handle_key(e);
        let id = submits(&h)
            .last()
            .map(|s| s["params"]["operation"]["action_id"].clone());
        h.push(json!({"jsonrpc":"2.0","method":"bn.command","params":{
            "epoch":"e7f3","command_id":"c:5","stage":"completed"}}));
        app.model.poll();
        id
    };
    let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert_eq!(sent(&mut app, ctrl_s), Some(json!("save")));
    assert_eq!(sent(&mut app, key(KeyCode::F(1))), Some(json!("help")));
    assert_eq!(sent(&mut app, key(KeyCode::BackTab)), Some(json!("back")));
    assert_eq!(
        sent(&mut app, ch('5')),
        Some(json!("pause")),
        "numpad 5 arrives as a digit"
    );
    assert_eq!(sent(&mut app, key(KeyCode::PageUp)), Some(json!("up")));
    assert_eq!(sent(&mut app, key(KeyCode::Delete)), Some(json!("del")));
}

#[test]
fn a_dead_engine_shows_stderr_and_r_restarts_it() {
    let (t, first) = session();
    let (next, second) = session();
    let mut spare = Some(next);
    let model = bn_client_core::EngineModel::new(Box::new(t)).with_respawn(Box::new(move || {
        Ok(Box::new(spare.take().expect("one restart"))
            as Box<dyn bn_client_core::transport::Transport>)
    }));
    let mut app = TuiApp::new(model);
    app.model.poll();
    first.close(&["Segmentation fault"]);
    app.model.poll();
    let screen = text(&render(&mut app));
    assert!(screen.contains("The engine stopped."), "{screen}");
    assert!(screen.contains("Segmentation fault"));
    assert!(screen.contains("R: restart"));
    app.handle_key(ch('x'));
    assert!(app.model.failure().is_some(), "other keys do nothing");
    app.handle_key(ch('r'));
    app.model.poll();
    assert!(app.model.failure().is_none());
    assert_eq!(second.sent_methods()[..2], ["bn.hello", "bn.subscribe"]);
    assert!(!text(&render(&mut app)).contains("The engine stopped."));
}

mod overmap {
    use super::*;

    fn open_overmap() -> (TuiApp<EngineModel>, ScriptHandle) {
        let (mut app, h) = engine();
        h.push(crate::common::overmap_event(100));
        app.model.poll();
        (app, h)
    }

    fn last_operation(h: &ScriptHandle) -> Value {
        submits(h).last().unwrap()["params"]["operation"].clone()
    }

    /// Where the player marker of the first row of squares is drawn, which is cell (2, 0).
    fn player_cell(app: &mut TuiApp<EngineModel>) -> (u16, u16) {
        let screen = text(&render(app));
        let (row, line) = screen
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains('@'))
            .expect("the player marker is part of the cells");
        let col = line.chars().position(|c| c == '@').unwrap();
        (col as u16, row as u16)
    }

    #[test]
    fn the_overmap_is_drawn_with_the_squares_the_legend_and_the_cursor_description() {
        let (mut app, _h) = open_overmap();
        let screen = text(&render(&mut app));
        assert!(screen.contains("Overmap forest"), "{screen}");
        assert!(screen.contains("LEVEL 0, 100, 200"), "{screen}");
        assert!(
            screen.contains('@'),
            "the player marker is part of the cells"
        );
    }

    #[test]
    fn a_click_moves_the_cursor_a_click_on_the_cursor_travels_and_esc_closes() {
        let (mut app, h) = open_overmap();
        let (col, row) = player_cell(&mut app);
        let click = |col: u16, row: u16| MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row,
            modifiers: KeyModifiers::NONE,
        };
        // Cell (3, 0) is square (101, 199).
        app.handle_mouse(click(col + 1, row));
        assert_eq!(
            last_operation(&h),
            json!({"kind":"invoke","affordance_id":"overmap:cursor",
                "args":{"pos":{"dim":"","x":101,"y":199,"z":0}}})
        );
        h.push(json!({"jsonrpc":"2.0","method":"bn.command","params":{
            "epoch":"e7f3","command_id":"c:5","stage":"completed"}}));
        app.model.poll();
        // Cell (2, 1) is the cursor.
        app.handle_mouse(click(col, row + 1));
        assert_eq!(
            last_operation(&h),
            json!({"kind":"invoke","affordance_id":"CHOOSE_DESTINATION","args":{}})
        );
        h.push(json!({"jsonrpc":"2.0","method":"bn.command","params":{
            "epoch":"e7f3","command_id":"c:5","stage":"completed"}}));
        app.model.poll();
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(
            last_operation(&h),
            json!({"kind":"invoke","affordance_id":"QUIT","args":{}})
        );
    }

    #[test]
    fn labels_are_written_over_the_squares_they_name_and_a_far_target_is_marked_at_the_edge() {
        let (mut app, h) = engine();
        let mut event = crate::common::overmap_event(100);
        let om = crate::common::squares_mut(&mut event);
        om["labels"] = json!([{"pos": {"dim":"","x":99,"y":201,"z":0}, "text": "Mi",
            "foreground": 14, "background": 0}]);
        om["mission_target"] = json!({"dim":"","x":500,"y":200,"z":0});
        h.push(event);
        app.model.poll();
        let screen = text(&render(&mut app));
        let grid = screen
            .lines()
            .filter(|l| l.contains("@"))
            .collect::<Vec<_>>();
        assert!(
            grid.iter().any(|l| l.contains("Mi")),
            "the name replaces the cells it covers\n{screen}"
        );
        assert!(
            grid.iter().any(|l| l.contains('>')),
            "the target lies east\n{screen}"
        );
    }

    #[test]
    fn the_screen_shows_the_engines_lines_for_the_cursor_square_its_route_and_its_notes() {
        let (mut app, h) = engine();
        let mut event = crate::common::overmap_event(100);
        let om = crate::common::squares_mut(&mut event);
        om["cursor_here"] = "You are here.".into();
        om["cursor_note"] = "Note: cache".into();
        h.push(event);
        app.model.poll();
        let screen = text(&render(&mut app));
        for line in [
            "You are here.",
            "Note: cache",
            "Route of 2 squares.",
            "List Notes",
            "(99, 200, 0) cache",
        ] {
            assert!(screen.contains(line), "{line} in\n{screen}");
        }
    }
}

#[test]
fn a_menu_in_a_one_column_terminal_does_not_panic() {
    let (mut app, h) = engine();
    open_menu(&mut app, &h);
    let mut t = Terminal::new(TestBackend::new(1, 30)).unwrap();
    t.draw(|f| app.draw(f)).unwrap();
}

#[test]
fn item_lists_beside_the_map_show_colour_tags_as_colour_not_text() {
    struct Tagged(FakeModel, Vec<String>);
    impl GameModel for Tagged {
        fn size(&self) -> Pos {
            self.0.size()
        }
        fn cell(&self, at: Pos) -> bn_client_core::Cell {
            self.0.cell(at)
        }
        fn player(&self) -> Pos {
            self.0.player()
        }
        fn ground(&self) -> &[String] {
            &self.1
        }
        fn inventory(&self) -> &[String] {
            &self.1
        }
        fn ground_ids(&self) -> Vec<String> {
            vec![]
        }
        fn inventory_ids(&self) -> Vec<String> {
            vec![]
        }
        fn pick_up(&mut self, _: &str) {}
        fn drop_item(&mut self, _: &str) {}
        fn item_lists(&self) -> Vec<bn_client_core::protocol::ItemList> {
            self.0.item_lists()
        }
        fn messages(&self) -> &[String] {
            self.0.messages()
        }
        fn say(&mut self, t: String) {
            self.0.say(t)
        }
    }
    let mut app = TuiApp::new(Tagged(
        FakeModel::default(),
        vec!["<color_c_light_green>||</color> socks".into()],
    ));
    let t = render(&mut app);
    let s = text(&t);
    assert!(s.contains("|| socks") && !s.contains("<color"), "{s}");
    let b = t.backend().buffer();
    let at = s
        .lines()
        .enumerate()
        .find_map(|(y, l)| l.find("||").map(|x| (x, y)))
        .unwrap();
    let x = s.lines().nth(at.1).unwrap()[..at.0].chars().count() as u16;
    assert_ne!(b[(x, at.1 as u16)].fg, Color::Reset, "tinted");
}

#[test]
fn the_tui_lets_go_of_the_animations_and_sounds_it_does_not_play() {
    let (mut app, h) = engine();
    h.push(json!({"jsonrpc": "2.0", "method": "bn.events", "params": {"epoch": "e7f3", "events": [
        {"sequence": "41", "revision": "32", "type": "projectile.moved", "display": {"duration_ms": 30},
         "data": {"projectile": "projectile:1", "path": [], "look": {"kind": "projectile", "glyph": "*", "color": "red"}}}
    ]}}));
    app.model.poll();
    app.tick();
    assert!(
        app.model.take_effects().is_empty(),
        "the tick dropped the animation facts"
    );
}

#[test]
fn a_korean_connection_words_the_status_line_in_korean() {
    let mut hello = fixture("hello_result");
    hello["result"]["locale"] = json!("ko");
    let (t, _h) = bn_client_core::transport::ScriptedTransport::new();
    let t = t
        .on("bn.hello", vec![hello])
        .on("bn.subscribe", crate::common::subscribe_reply());
    let mut app = TuiApp::new(connected(t));
    // A wide character fills two cells; the second holds a space.
    let s = text(&render(&mut app)).replace(' ', "");
    assert!(s.contains("준비") && !s.contains("Ready"), "{s}");
}
