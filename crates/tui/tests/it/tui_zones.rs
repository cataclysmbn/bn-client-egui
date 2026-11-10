//! The zone manager's key rows and the target screens (look around, a zone's area step, the map editor's square).
use crate::common::{connected, fixture, session};
use bn_client_core::transport::ScriptHandle;
use bn_client_core::{EngineModel, GameModel};
use bn_client_tui::TuiApp;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::{Value, json};

fn engine() -> (TuiApp<EngineModel>, ScriptHandle) {
    let (t, h) = session();
    let t = t.on("bn.command.submit", vec![fixture("submit_result")]);
    (TuiApp::new(connected(t)), h)
}

fn text(app: &mut TuiApp<EngineModel>) -> String {
    let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
    t.draw(|f| app.draw(f)).unwrap();
    let b = t.backend().buffer();
    b.content()
        .chunks(b.area.width as usize)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn native_look_shows_the_engines_parts_and_its_keys_move_the_engines_cursor() {
    let (mut app, h) = engine();
    text(&mut app);
    for name in ["events_41_walk", "events_42_message"] {
        h.push(fixture(name));
    }
    let mut menu = fixture("events_43_menu");
    let change = &mut menu["params"]["events"][0]["changes"]["interaction"];
    change["actions"] = json!([{"id":"RIGHT","name":"Move right","keys":["RIGHT"]}]);
    change["interaction"] = Value::Null;
    change["stack"] = json!([
        {"screen_id":"screen:map","role":"map","root":null,"affordances":[]},
        {"screen_id":"screen:7","role":"dialog","title":"Look Around",
         "root":{"id":"target","kind":"panel","title":"Look Around","child":{"id":"target:map",
             "kind":"map","affordances":["target:move"],"mode":"world",
             "target":{"source":{"dim":"","x":2,"y":4,"z":0},"current":{"dim":"","x":3,"y":4,"z":0},
                 "range":8,"distance_metric":"square","status":"look","candidates":[],
                 "parts":[{"kind":"terrain","text":"Grass; Lighting: bright"},
                     {"kind":"furniture","text":"There is a tree here."}]}}},
         "affordances":[{"id":"target:move","label":"Select","keys":[],"enabled":true,
             "args":{"pos":{"unit":"square"}},"expect":"boundary"},
             {"id":"RIGHT","label":"Move right","keys":["RIGHT"],"enabled":true,
              "args":{},"expect":"screen"}]}]);
    h.push(menu);
    app.model.poll();
    let shown = text(&mut app);
    assert!(
        shown.contains("Grass; Lighting: bright") && shown.contains("There is a tree here."),
        "the engine's look parts beside the cursor\n{shown}"
    );
    app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    let sent = h.sent();
    let operation = sent
        .iter()
        .rev()
        .find(|m| m["method"] == "bn.command.submit")
        .map(|m| m["params"]["operation"].clone())
        .unwrap();
    assert_eq!(operation["affordance_id"], "RIGHT", "{operation}");
}

#[test]
fn native_editmap_shows_the_engines_parts_and_its_edit_key_runs_the_engines_affordance() {
    let (mut app, h) = engine();
    text(&mut app);
    for name in ["events_41_walk", "events_42_message"] {
        h.push(fixture(name));
    }
    let mut menu = fixture("events_43_menu");
    let change = &mut menu["params"]["events"][0]["changes"]["interaction"];
    change["actions"] = json!([]);
    change["interaction"] = Value::Null;
    change["stack"] = json!([
        {"screen_id":"screen:map","role":"map","root":null,"affordances":[]},
        {"screen_id":"screen:7","role":"dialog","title":"Edit map",
         "root":{"id":"editmap","kind":"panel","title":"Edit map","child":{"id":"editmap:map",
             "kind":"map","affordances":["target:move"],"mode":"world",
             "target":{"source":{"dim":"","x":2,"y":4,"z":0},"current":{"dim":"","x":3,"y":4,"z":0},
                 "range":20,"distance_metric":"square","status":"edit","candidates":[],
                 "parts":[{"kind":"terrain","text":"Grass","id":"t_grass"}]}}},
         "affordances":[{"id":"EDIT_TERRAIN","label":"Edit terrain","keys":["e"],"enabled":true,
              "args":{},"expect":"screen"}]}]);
    h.push(menu);
    app.model.poll();
    let shown = text(&mut app);
    assert!(
        shown.contains("Grass"),
        "the engine's editmap parts\n{shown}"
    );
    app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    let operation = h
        .sent()
        .iter()
        .rev()
        .find(|m| m["method"] == "bn.command.submit")
        .map(|m| m["params"]["operation"].clone())
        .unwrap();
    assert_eq!(operation["affordance_id"], "EDIT_TERRAIN", "{operation}");
}

/// The map editor with its cursor at world (3, 4) and `marks`, under the screens `over`; docked right so the map
/// beside it shows.
fn show_editor(app: &mut TuiApp<EngineModel>, h: &ScriptHandle, marks: Value, over: &[Value]) {
    for name in ["events_41_walk", "events_42_message"] {
        h.push(fixture(name));
    }
    let mut menu = fixture("events_43_menu");
    let change = &mut menu["params"]["events"][0]["changes"]["interaction"];
    change["actions"] = json!([]);
    change["interaction"] = Value::Null;
    let editor = json!({"screen_id":"screen:7","role":"dialog","kind":"editmap","dock":"right","title":"Map editor",
        "root":{"id":"target","kind":"panel","title":"Map editor","child":{"id":"target:map",
            "kind":"map","mode":"world",
            "target":{"source":{"dim":"","x":2,"y":4,"z":0},"current":{"dim":"","x":3,"y":4,"z":0},
                "range":20,"distance_metric":"square","status":"editmap","candidates":[],
                "marks":marks}}},
        "affordances":[]});
    let map = json!({"screen_id":"screen:map","role":"map","root":null,"affordances":[]});
    change["stack"] = [map, editor]
        .into_iter()
        .chain(over.iter().cloned())
        .collect();
    h.push(menu);
    app.model.poll();
}

/// The background of the map square `dx`, `dy` from the avatar, which stands at world (4, 4); the terminal is wide
/// enough that the avatar is left of a screen docked right.
fn square_bg(app: &mut TuiApp<EngineModel>, dx: i32, dy: i32) -> ratatui::style::Color {
    let mut t = Terminal::new(TestBackend::new(240, 40)).unwrap();
    t.draw(|f| app.draw(f)).unwrap();
    let buf = t.backend().buffer();
    let avatar = (0..buf.area.height)
        .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
        .find(|&pos| buf[pos].symbol() == "@")
        .expect("the avatar");
    let at = (
        (i32::from(avatar.0) + dx) as u16,
        (i32::from(avatar.1) + dy) as u16,
    );
    buf[at].bg
}

fn world(x: i32, y: i32) -> Value {
    json!({"dim":"","x":x,"y":y,"z":0})
}

#[test]
fn the_map_editors_selection_lights_each_selected_square_and_no_other() {
    let (mut app, h) = engine();
    text(&mut app);
    show_editor(
        &mut app,
        &h,
        json!([{"role":"selection","squares":[world(6, 4), world(6, 5), world(4, 6)]}]),
        &[],
    );
    let lit = square_bg(&mut app, 2, 0);
    assert_eq!(square_bg(&mut app, 2, 1), lit);
    assert_eq!(square_bg(&mut app, 0, 2), lit);
    assert_ne!(square_bg(&mut app, 1, 0), lit, "a square between is not");
    assert_ne!(square_bg(&mut app, 2, 2), lit);
}

#[test]
fn the_mapgen_border_and_stamp_corners_stay_lit_under_the_mapgen_list() {
    let (mut app, h) = engine();
    text(&mut app);
    let marks = json!([
        {"role":"omt_border","rect":{"min":world(2, 2),"max":world(7, 6)}},
        {"role":"stamp","rect":{"min":world(1, 1),"max":world(8, 7)}}]);
    let mapgen = json!({"screen_id":"screen:11","role":"dialog","title":"Mapgen","dock":"right",
        "root":{"id":"menu","kind":"list","columns":[],"rows":[],"total":0,"selection":"single"},
        "affordances":[]});
    show_editor(&mut app, &h, marks, &[mapgen]);
    // Squares from the avatar at world (4, 4).
    let border = square_bg(&mut app, -2, -2);
    let stamp = square_bg(&mut app, -3, -3);
    let inside = square_bg(&mut app, -1, -1);
    assert_ne!(border, inside, "the border is lit");
    assert_ne!(stamp, inside, "the stamp's corner is lit");
    assert_ne!(stamp, border, "the stamp is not the border");
    for (dx, dy) in [(3, -2), (3, 2), (-2, 2), (0, -2), (3, 0)] {
        assert_eq!(square_bg(&mut app, dx, dy), border, "border at {dx}, {dy}");
    }
    for (dx, dy) in [(4, -3), (4, 3), (-3, 3)] {
        assert_eq!(
            square_bg(&mut app, dx, dy),
            stamp,
            "stamp corner at {dx}, {dy}"
        );
    }
    assert_eq!(
        square_bg(&mut app, 0, -3),
        inside,
        "the stamp marks only its corners"
    );
}
