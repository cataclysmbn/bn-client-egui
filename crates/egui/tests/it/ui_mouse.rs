//! Every native mouse behavior of the game, checked in the egui client against the wire it uses.
use crate::common::{fixture, session};
use bn_client_egui::app::CELL;
use bn_client_egui::transport::ScriptHandle;
use bn_client_egui::{App, Clock, EngineModel, GameModel};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

type H<'a> = Harness<'a, App<EngineModel>>;

fn harness<'a>() -> (H<'a>, ScriptHandle) {
    let (t, h) = session();
    let t = t
        .on("bn.command.submit", vec![fixture("submit_result")])
        .on("bn.command.submit", vec![fixture("submit_result")])
        .on("bn.command.submit", vec![fixture("submit_result")])
        .on(
            "bn.world.describe",
            vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":[{"kind":"terrain","text":"Floor"}],"actions":[]}})],
        )
        .on(
            "bn.world.describe",
            vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":[{"kind":"terrain","text":"Wall"}, {"kind":"creature","text":"A zombie is here.","detail":"Slow and hungry."}],
                "actions":[{"id":"open","label":"Open","keys":["o"]},{"id":"look","label":"Look around","keys":[";"]}]}})],
        )
        .on(
            "bn.world.describe",
            vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":[{"kind":"terrain","text":"Door"}],
                "actions":[{"id":"open","label":"Open","keys":["o"]},{"id":"look","label":"Look around","keys":[";"]}]}})],
        );
    let clock = Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(model).with_clock(clock),
        );
    (harness, h)
}

fn operations(h: &ScriptHandle) -> Vec<Value> {
    h.sent()
        .into_iter()
        .filter(|m| m["method"] == "bn.command.submit")
        .map(|m| m["params"]["operation"].clone())
        .collect()
}

/// The view square at `view`, given as if the avatar stood at (20, 12); it is really at the view's centre.
fn square(h: &mut H, view: (f32, f32)) -> egui::Pos2 {
    let me = h.state().model.player();
    let (dx, dy) = (me.x as f32 - 20.0, me.y as f32 - 12.0);
    h.state().map_squares().unwrap().min + egui::vec2((view.0 + dx) * CELL, (view.1 + dy) * CELL)
}

fn click(h: &mut H, pos: egui::Pos2, button: egui::PointerButton) {
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(2);
}

/// The pushed menu: the fixture's pickup dialog over the map.
fn open_menu(h: &mut H, script: &ScriptHandle) {
    h.run_steps(3);
    for name in ["events_41_walk", "events_42_message", "events_43_menu"] {
        script.push(fixture(name));
    }
    h.run_steps(3);
}

#[test]
fn hovering_a_map_square_asks_the_engine_for_its_native_description_and_shows_it() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    h.hover_at(at);
    h.run_steps(4);
    let asked: Vec<_> = script
        .sent()
        .into_iter()
        .filter(|m| m["method"] == "bn.world.describe")
        .collect();
    // The focused map's keyboard cursor sits on the avatar's square and is described once, then the hover.
    assert_eq!(asked.len(), 2, "one request per described square");
    assert_eq!(
        asked[1]["params"]["pos"],
        json!({"dim":"","x":5,"y":4,"z":0})
    );
    assert_eq!(asked[1]["params"]["boundary_id"], "b:12");
    h.run_steps(3);
    h.get_by_label("A zombie is here.");
    // What more the engine says of a fact is shown with it.
    h.get_by_label("Slow and hungry.");
    // Staying on the square asks nothing more; moving to another asks again.
    h.run_steps(3);
    assert_eq!(
        script
            .sent()
            .iter()
            .filter(|m| m["method"] == "bn.world.describe")
            .count(),
        2
    );
}

#[test]
fn a_long_description_wraps_in_tooltip_text_at_most_420_points_wide() {
    let wearing = "Wearing: leather pants, dress shirt, undershirt, boxer briefs, pair of socks, pair of crocs, \
        pair of medical gloves, lab coat, filter mask, skid lid, knit scarf, and leather belt";
    let (t, _h) = session();
    let reply =
        |parts: Value| vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":parts,"actions":[]}})];
    let t = t
        .on(
            "bn.world.describe",
            reply(json!([{"kind":"terrain","text":"Floor"}])),
        )
        .on(
            "bn.world.describe",
            reply(json!([{"kind":"creature","text":"Gabrielle","detail":wearing}])),
        );
    let clock = Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(model).with_clock(clock),
        );
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    h.hover_at(at);
    h.run_steps(8);
    let shown = h.get_by_label(wearing).rect();
    assert!(shown.width() <= 420.0, "{shown:?}");
    assert!(
        shown.height() > 2.0 * h.get_by_label("Gabrielle").rect().height() - 1.0,
        "wrapped: {shown:?}"
    );
}

#[test]
fn a_creatures_tooltip_has_its_name_as_heading_and_its_health_as_a_bar_in_the_bars_colour() {
    let (t, _h) = session();
    let reply =
        |parts: Value| vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":parts,"actions":[]}})];
    let t = t
        .on(
            "bn.world.describe",
            reply(json!([{"kind":"terrain","text":"Floor"}])),
        )
        .on(
            "bn.world.describe",
            reply(json!([
                {"kind":"hp","text":"<color_c_yellow>|||</color>","values":{"hp":30,"max":50}},
                {"kind":"creature","text":"<color_c_light_green>zombie</color>","id":"mon_zombie"},
                {"kind":"description","text":"It shambles."}
            ])),
        );
    let clock = Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(model).with_clock(clock),
        );
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    h.hover_at(at);
    h.run_steps(8);
    let name = h.get_by_label("zombie").rect();
    let bar = h.get_by_role(egui::accesskit::Role::ProgressIndicator);
    assert_eq!(bar.accesskit_node().numeric_value(), Some(60.0));
    assert!(
        bar.rect().top() >= name.bottom(),
        "{:?} {name:?}",
        bar.rect()
    );
    let text = h.get_by_label("It shambles.").rect();
    assert!(text.top() >= bar.rect().bottom(), "{text:?}");
    // The bar stands for the native bar's text.
    assert!(h.query_by_label("|||").is_none());
    let yellow = h.state().model.colors().resolve("c_yellow").0;
    let fill = egui::Color32::from_rgb(yellow.0, yellow.1, yellow.2);
    let filled = h.output().shapes.iter().any(|c| match &c.shape {
        egui::Shape::Rect(r) => r.fill == fill && r.rect.top() >= name.bottom(),
        _ => false,
    });
    assert!(filled, "a bar in the native bar's colour");
}

#[test]
fn a_square_nothing_is_known_about_has_no_tooltip() {
    let (t, _h) = session();
    let reply =
        |parts: Value| vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":parts,"actions":[]}})];
    let t = t
        .on(
            "bn.world.describe",
            reply(json!([{"kind":"terrain","text":"Floor"}])),
        )
        .on(
            "bn.world.describe",
            reply(json!([{"kind":"terrain","text":"Unseen."}])),
        );
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(EngineModel::new(Box::new(t))),
        );
    h.run_steps(3);
    let size = h.state().model.size();
    let unknown = (0..size.y)
        .flat_map(|y| (0..size.x).map(move |x| bn_client_egui::Pos { x, y }))
        .find(|&p| {
            let cell = h.state().model.cell(p);
            cell.layers.is_empty() && cell.desc.is_empty()
        })
        .expect("an unknown square");
    let map = h.get_by_label("Map").rect();
    h.hover_at(map.min + egui::vec2(unknown.x as f32 + 0.5, unknown.y as f32 + 0.5) * CELL);
    h.run_steps(8);
    assert!(h.query_by_label("Unseen.").is_none());
}

#[test]
fn left_click_travels_to_the_square_even_next_to_the_avatar() {
    let (mut h, script) = harness();
    h.run_steps(3);
    // The avatar is at view (20, 12): an adjacent square plans a route like any other.
    let at = square(&mut h, (21.5, 12.5));
    click(&mut h, at, egui::PointerButton::Primary);
    assert_eq!(
        operations(&script),
        [json!({"kind":"travel","pos":{"dim":"","x":4,"y":4,"z":0}})]
    );
}

fn described(script: &ScriptHandle) -> usize {
    (script.sent().iter())
        .filter(|m| m["method"] == "bn.world.describe")
        .count()
}

#[test]
fn arrow_keys_on_the_map_only_walk_and_neither_move_the_cursor_nor_describe_a_square() {
    let (mut h, script) = harness();
    h.run_steps(3);
    h.get_by_label("Map").focus();
    h.run_steps(4);
    let (asked, before) = (described(&script), h.get_by_label("Map").rect());
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(2);
    }
    assert!(!operations(&script).is_empty(), "the arrows walk");
    assert_eq!(described(&script), asked, "an arrow sends no hover");
    h.get_by_label_contains("Cursor (3, 4)");
    assert_eq!(h.get_by_label("Map").rect(), before);
}

#[test]
fn arrow_keys_leave_a_hovered_square_as_the_cursor() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    h.hover_at(at);
    h.run_steps(4);
    let asked = described(&script);
    h.get_by_label("Map").focus();
    h.run_steps(2);
    for _ in 0..2 {
        h.key_press(egui::Key::ArrowDown);
        h.run_steps(2);
    }
    assert_eq!(described(&script), asked, "an arrow sends no hover");
    h.get_by_label_contains("Cursor (5, 4)");
}

/// The square's own actions, as the engine described it, in the menu a right click opens.
#[test]
fn right_click_lists_the_engines_actions_for_the_square_and_choosing_one_sends_it() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    click(&mut h, at, egui::PointerButton::Secondary);
    h.run_steps(3);
    h.get_by_label("Look around [;]");
    h.get_by_label("Open [o]").click();
    h.run_steps(3);
    assert_eq!(
        operations(&script),
        [json!({"kind":"tile_action","action_id":"open","pos":{"dim":"","x":5,"y":4,"z":0}})]
    );
    assert!(h.query_by_label("Open [o]").is_none(), "the menu closes");
}

#[test]
fn the_menu_acts_on_the_square_the_press_landed_on_not_where_the_pointer_was_last_seen() {
    let (mut h, script) = harness();
    h.run_steps(3);
    // The pointer was last seen two squares east; the press arrives at another square in one frame.
    let seen = square(&mut h, (22.5, 12.5));
    h.hover_at(seen);
    h.run_steps(2);
    let landed = square(&mut h, (23.5, 12.5));
    h.event(egui::Event::PointerMoved(landed));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: landed,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(4);
    h.get_by_label("Look around [;]").click();
    h.run_steps(3);
    assert_eq!(
        operations(&script),
        [json!({"kind":"tile_action","action_id":"look","pos":{"dim":"","x":6,"y":4,"z":0}})]
    );
}

#[test]
fn the_menu_acts_on_the_square_it_opened_on_after_the_view_scrolled() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    click(&mut h, at, egui::PointerButton::Secondary);
    h.run_steps(3);
    h.get_by_label("Open [o]");
    let origin = h.state().model.origin();
    // The avatar walks while the menu is open: the view follows it.
    script.push(fixture("events_41_walk"));
    h.run_steps(4);
    assert_ne!(h.state().model.origin(), origin, "the view scrolled");
    h.get_by_label("Open [o]").click();
    h.run_steps(3);
    assert_eq!(
        operations(&script),
        [json!({"kind":"tile_action","action_id":"open","pos":{"dim":"","x":5,"y":4,"z":0}})]
    );
}

#[test]
fn the_map_does_not_move_with_the_length_of_the_hovered_description() {
    let long = "very dark interlocking wooden tiles that are more than likely treated against fire, with wooden posts and beams supporting a roof. ".repeat(4);
    let (t, _script) = session();
    let t = t
        .on("bn.command.submit", vec![fixture("submit_result")])
        .on(
            "bn.world.describe",
            vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":[{"kind":"terrain","text":long}, {"kind":"terrain","text":"Move cost: 150"}],"actions":[]}})],
        )
        .on(
            "bn.world.describe",
            vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":[{"kind":"terrain","text":"floor"}],"actions":[]}})],
        );
    let clock = Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(model).with_clock(clock),
        );
    h.run_steps(3);
    let map = h.get_by_label("Map").rect();
    let at = |h: &mut H, x: f32| {
        let p = square(h, (x, 12.5));
        h.hover_at(p);
        h.run_steps(4);
    };
    at(&mut h, 22.5);
    assert_eq!(h.get_by_label("Map").rect(), map, "long text moved the map");
    at(&mut h, 23.5);
    assert_eq!(
        h.get_by_label("Map").rect(),
        map,
        "short text moved the map"
    );
}

#[test]
fn a_square_under_an_open_screen_has_no_actions_and_asks_nothing() {
    let (mut h, script) = harness();
    open_menu(&mut h, &script);
    let asked = |script: &ScriptHandle| {
        script
            .sent()
            .into_iter()
            .filter(|m| m["method"] == "bn.world.describe")
            .count()
    };
    let before = asked(&script);
    let me = h.state().model.player();
    assert_eq!(h.state_mut().model.tile_actions(me), Some(vec![]));
    h.run_steps(3);
    assert_eq!(asked(&script), before);
}

#[test]
fn keys_go_to_the_square_menu_and_not_to_the_game_under_it() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    click(&mut h, at, egui::PointerButton::Secondary);
    h.run_steps(3);
    h.get_by_label("Open [o]");
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Open [o]").is_none(), "the menu closes");
    assert_eq!(operations(&script), Vec::<Value>::new());
}

#[test]
fn the_hover_tooltip_keeps_the_engines_colours() {
    let (t, _h) = session();
    let reply =
        |parts: Value| vec![json!({"jsonrpc":"2.0","id":0,"result":{"parts":parts,"actions":[]}})];
    let t = t
        .on(
            "bn.world.describe",
            reply(json!([{"kind":"terrain","text":"Floor"}])),
        )
        .on(
            "bn.world.describe",
            reply(json!([
                {"kind":"description","text":"It is <color_c_light_red>angry</color> now."}
            ])),
        );
    let clock = Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(model).with_clock(clock),
        );
    h.run_steps(3);
    let at = square(&mut h, (22.5, 12.5));
    h.hover_at(at);
    h.run_steps(8);
    h.get_by_label("It is angry now.");
    let colours = h
        .output()
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "It is angry now." => Some(
                t.galley
                    .job
                    .sections
                    .iter()
                    .map(|s| s.format.color)
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .expect("the tooltip text is painted");
    let [plain, red, ..] = colours[..] else {
        panic!("{colours:?}");
    };
    assert_eq!(plain, egui::Color32::PLACEHOLDER, "{colours:?}");
    assert!(red.r() > red.g() + 40, "the red run is red: {red:?}");
}
