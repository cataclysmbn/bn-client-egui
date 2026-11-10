use crate::common::{fixture, session};
use bn_client_egui::app::CELL;
use bn_client_egui::transport::ScriptHandle;
use bn_client_egui::{App, Clock, EngineModel, GameModel};
use eframe::egui::{self, accesskit};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use std::time::Duration;

type H<'a> = Harness<'a, App<EngineModel>>;

fn harness<'a>() -> (H<'a>, ScriptHandle) {
    let (harness, script, _) = harness_clocked();
    (harness, script)
}

/// `harness` with the manual clock the client reads, to let the time a command has run pass.
fn harness_clocked<'a>() -> (H<'a>, ScriptHandle, Clock) {
    let (t, h) = session();
    let t = t.on("bn.command.submit", vec![fixture("submit_result")]);
    let clock = Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(model).with_clock(clock.clone()),
        );
    (harness, h, clock)
}

fn submits(h: &ScriptHandle) -> Vec<serde_json::Value> {
    h.sent()
        .into_iter()
        .filter(|m| m["method"] == "bn.command.submit")
        .collect()
}

#[test]
fn engine_map_renders_and_a_click_submits_a_travel_through_the_protocol() {
    let (mut h, script) = harness();
    h.run_steps(3);
    assert_eq!(script.sent_methods()[..2], ["bn.hello", "bn.subscribe"]);
    let origin = h.state().map_squares().unwrap().min;
    // The avatar is at the middle of the view; click two cells east of it.
    let me = h.state().model.player();
    let pos = origin + egui::vec2((me.x as f32 + 2.5) * CELL, (me.y as f32 + 0.5) * CELL);
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(3);
    let sent = submits(&script);
    assert_eq!(sent.len(), 1, "one command in flight at a time");
    assert_eq!(
        sent[0]["params"]["operation"],
        json!({"kind":"travel","pos":{"dim":"","x":5,"y":4,"z":0}})
    );
}

#[test]
fn planned_route_is_announced_in_the_engine_words_and_cleared_by_an_empty_route() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let event = |sequence: &str, changes: serde_json::Value| {
        json!({"jsonrpc":"2.0","method":"bn.events","params":{"epoch":"e7f3","events":[{
            "sequence": sequence, "revision": "32", "type": "cells.seen", "changes": changes}]}})
    };
    let at = |x| json!({"dim":"","x":x,"y":4,"z":0});
    let said = "경로 2칸. 끝을 다시 고르면 갑니다.";
    script.push(event(
        "41",
        json!({"route": [at(4), at(5)], "route_text": said}),
    ));
    h.run_steps(3);
    assert_eq!(h.state().model.route().len(), 2);
    let map = h.get_by_label("Map");
    let description = map.accesskit_node().description().unwrap_or_default();
    assert!(description.ends_with(&format!(" {said}")), "{description}");
    assert!(!description.contains("Route"), "{description}");
    script.push(event("42", json!({"route": []})));
    h.run_steps(3);
    assert!(h.state().model.route().is_empty());
    let map = h.get_by_label("Map");
    let description = map.accesskit_node().description().unwrap_or_default();
    assert!(!description.contains(said), "{description}");
}

#[test]
fn ground_and_inventory_come_from_the_engine_state() {
    let (mut h, _) = harness();
    h.run_steps(3);
    h.get_by_label("Pick up knife_combat");
    h.get_by_label("Drop flashlight");
}

fn open_palette(h: &mut H) {
    h.event(egui::Event::Key {
        key: egui::Key::P,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.run_steps(3);
}

#[test]
fn action_palette_shows_name_and_keys_and_clicking_submits_the_action_id() {
    let (mut h, script) = harness();
    h.run_steps(3);
    open_palette(&mut h);
    h.get_by_label("Move right (RIGHT, l)").click();
    h.run_steps(2);
    assert_eq!(
        submits(&script)[0]["params"]["operation"],
        json!({"kind":"action","action_id":"RIGHT"})
    );
}

#[test]
fn typing_a_game_key_submits_its_action() {
    let (mut h, script) = harness();
    h.run_steps(3);
    h.event(egui::Event::Text("k".into()));
    h.run_steps(2);
    assert_eq!(
        submits(&script)[0]["params"]["operation"],
        json!({"kind":"action","action_id":"UP"})
    );
}

#[test]
fn typed_key_with_no_offered_action_submits_nothing() {
    let (mut h, script) = harness();
    h.run_steps(3);
    h.event(egui::Event::Text("q".into()));
    h.run_steps(2);
    assert!(submits(&script).is_empty(), "q is bound to nothing offered");
}

fn notice(stage: &str, error: Option<&str>) -> serde_json::Value {
    let words = match stage {
        "validated" => "Accepted.",
        "executing" => "Under way.",
        "completed" => "Done.",
        "rejected" => "Refused.",
        _ => "Interrupted.",
    };
    let mut params = json!({"epoch":"e7f3","command_id":"c:5","stage":stage,"stage_text":words});
    if let Some(e) = error {
        params["error"] = e.into();
        params["error_text"] = "The game is not ready.".into();
    }
    json!({"jsonrpc":"2.0","method":"bn.command","params":params})
}

/// Presses the key of the engine's move up action, which submits it.
fn move_up(h: &mut H) {
    h.event(egui::Event::Text("k".into()));
    h.run_steps(2);
}

const SETTLE: Duration = Duration::from_millis(200);

#[test]
fn status_line_names_the_stage_and_shows_the_engines_reason_for_a_rejection_in_its_words() {
    let (mut h, script) = harness();
    h.get_by_label("Ready");
    move_up(&mut h);
    let line = h.get_by_label("Move up: Received.");
    assert_eq!(
        line.accesskit_node().live(),
        egui::accesskit::Live::Polite,
        "announced to screen readers"
    );
    script.push(notice("executing", None));
    h.run_steps(2);
    h.get_by_label("Move up: Under way.");
    script.push(notice("interrupted", Some("not_ready")));
    h.run_steps(2);
    h.get_by_label("Move up: Interrupted. The game is not ready.");
}

#[test]
fn status_line_keeps_executing_until_the_boundary_is_reached_then_goes_back_to_ready() {
    let (mut h, script) = harness();
    move_up(&mut h);
    script.push(notice("executing", None));
    h.run_steps(40);
    h.get_by_label("Move up: Under way.");
    assert!(h.state().model.busy(), "still busy without any bn.loading");
    script.push(notice("completed", None));
    h.run_steps(2);
    h.get_by_label("Ready");
    assert!(!h.state().model.busy());
}

fn spinners(h: &H) -> usize {
    h.query_all_by_role(accesskit::Role::ProgressIndicator)
        .count()
}

#[test]
fn a_spinner_runs_in_the_top_bar_while_a_command_executes_and_is_gone_when_it_completes() {
    let (mut h, script, clock) = harness_clocked();
    assert_eq!(spinners(&h), 0, "nothing runs yet");
    move_up(&mut h);
    script.push(notice("executing", None));
    h.run_steps(5);
    assert_eq!(
        spinners(&h),
        0,
        "a command that has just started is too short to show"
    );
    clock.advance(std::time::Duration::from_millis(500));
    h.run_steps(3);
    assert_eq!(spinners(&h), 1, "the command is executing");
    script.push(notice("completed", None));
    h.run_steps(3);
    assert_eq!(spinners(&h), 0, "the command is over");
}

#[test]
fn reduced_motion_shows_a_still_mark_in_place_of_the_spinner() {
    let (t, script) = session();
    let t = t.on("bn.command.submit", vec![fixture("submit_result")]);
    let clock = Clock::manual();
    let clock_handle = clock.clone();
    let path = crate::common::scratch("spinner").join("settings.json");
    std::fs::write(
        &path,
        r#"{"tiles":false,"tileset":null,"reduced_motion":true}"#,
    )
    .unwrap();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let app = App::new(model).with_clock(clock).with_settings(path);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(|ui, app: &mut App<EngineModel>| app.show(ui), app);
    move_up(&mut h);
    script.push(notice("executing", None));
    h.run_steps(5);
    clock_handle.advance(std::time::Duration::from_millis(500));
    h.run_steps(3);
    assert_eq!(spinners(&h), 0, "nothing spins");
    h.get_by_label("…");
    h.get_by_label("Move up: Under way.");
}

#[test]
fn map_click_marks_the_cell_before_the_route_arrives() {
    let (mut h, script) = harness();
    h.run_steps(3);
    let origin = h.state().map_squares().unwrap().min;
    let pos = origin + egui::vec2(22.5 * CELL, 12.5 * CELL);
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(2);
    assert!(h.state().model.route().is_empty(), "no route yet");
    assert_eq!(
        h.state().marker(),
        Some(bn_client_egui::Pos { x: 22, y: 12 })
    );
    h.get_by_label("Travel: Received.");
    script.push(notice("completed", None));
    h.run_steps(3);
    assert_eq!(h.state().marker(), None, "cleared once the command ends");
}

fn click_map(h: &mut H, view: (f32, f32)) {
    let origin = h.state().map_squares().unwrap().min;
    let pos = origin + egui::vec2(view.0 * CELL, view.1 * CELL);
    h.hover_at(pos);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
}

fn operations(script: &ScriptHandle) -> Vec<serde_json::Value> {
    submits(script)
        .iter()
        .map(|m| m["params"]["operation"].clone())
        .collect()
}

#[test]
fn arrow_key_walks_after_a_button_was_clicked() {
    let (mut h, script) = harness();
    h.run_steps(3);
    open_palette(&mut h);
    h.get_by_label("Move left (LEFT, h)").click();
    h.run_steps(2);
    script.push(notice("completed", None));
    h.run_steps(3);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    let ops = operations(&script);
    assert_eq!(ops.len(), 2, "{ops:?}");
    assert_eq!(ops[1], json!({"kind":"action","action_id":"RIGHT"}));
}

#[test]
fn arrow_key_walks_after_the_map_was_clicked() {
    let (mut h, script) = harness();
    h.run_steps(3);
    click_map(&mut h, (22.5, 12.5));
    h.run_steps(2);
    script.push(notice("completed", None));
    h.run_steps(3);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(3);
    let ops = operations(&script);
    assert_eq!(ops.len(), 2, "{ops:?}");
    assert_eq!(ops[1], json!({"kind":"action","action_id":"UP"}));
}

#[test]
fn action_palette_does_not_blink_during_a_short_command() {
    let (mut h, _script) = harness();
    h.run_steps(3);
    open_palette(&mut h);
    let before = h.get_by_label("Move right (RIGHT, l)").rect();
    // Beside the palette, which is open over the middle of the map.
    click_map(&mut h, (1.5, 12.5));
    h.run_steps(3);
    assert!(h.state().model.busy());
    let during = h.get_by_label("Move right (RIGHT, l)");
    assert!(!during.accesskit_node().is_disabled(), "no disabled blink");
    assert_eq!(during.rect(), before, "no re-layout");
}

#[test]
fn action_palette_keeps_its_layout_when_a_long_command_disables_it() {
    let (mut h, _script) = harness();
    h.run_steps(3);
    open_palette(&mut h);
    let before = h.get_by_label("Move right (RIGHT, l)").rect();
    click_map(&mut h, (1.5, 12.5));
    h.run_steps(2);
    h.state().clock().advance(SETTLE);
    h.run_steps(3);
    let during = h.get_by_label("Move right (RIGHT, l)");
    assert!(
        during.accesskit_node().is_disabled(),
        "disabled once it lasts"
    );
    assert_eq!(during.rect(), before, "same size and place");
}

#[test]
fn native_log_lines_show_with_repeat_count_and_the_new_ones_are_announced_together() {
    let (mut h, script) = harness();
    h.run_steps(3);
    script.push(fixture("events_41_walk"));
    for (sequence, id, text, count) in [
        (42, "7", "You open the door.", 1),
        (43, "8", "Bang!", 1),
        (44, "8", "Bang!", 2),
    ] {
        let label = if count > 1 {
            format!("{text} x {count}")
        } else {
            text.to_string()
        };
        script.push(json!({"jsonrpc": "2.0", "method": "bn.events", "params": {"epoch": "e7f3",
            "events": [{"sequence": sequence.to_string(), "revision": "32", "type": "message.logged",
            "data": {"id": id, "text": text, "kind": "bad", "color": "c_red", "count": count, "label": label}}]}}));
    }
    h.run_steps(3);
    h.get_by_label("You open the door.");
    let live: Vec<String> = h
        .root()
        .children_recursive()
        .filter(|n| n.accesskit_node().live() == accesskit::Live::Polite)
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    assert!(
        live.iter().any(|v| v == "You open the door. Bang! x 2"),
        "{live:?}"
    );
}

#[test]
fn a_rule_parts_the_log_lines_of_one_turn_from_the_next() {
    let (mut h, script) = harness();
    h.run_steps(3);
    script.push(fixture("events_41_walk"));
    for (sequence, id, text, turn) in [
        (42, "7", "You open the door.", "10"),
        (43, "8", "Bang!", "10"),
        (44, "9", "You hear a scream.", "12"),
    ] {
        script.push(json!({"jsonrpc": "2.0", "method": "bn.events", "params": {"epoch": "e7f3",
            "events": [{"sequence": sequence.to_string(), "revision": "32", "type": "message.logged",
            "data": {"id": id, "text": text, "kind": "info", "color": "c_white", "count": 1,
                "turn": turn, "label": text}}]}}));
    }
    h.run_steps(3);
    let rect = |label: &str| h.get_by_label(label).rect();
    let (door, bang, scream) = (
        rect("You open the door."),
        rect("Bang!"),
        rect("You hear a scream."),
    );
    let rules = |above: egui::Rect, below: egui::Rect| {
        h.output()
            .shapes
            .iter()
            .filter(|c| match &c.shape {
                egui::Shape::LineSegment { points, .. } => {
                    points[0].y == points[1].y
                        && points[0].y > above.center().y
                        && points[0].y < below.center().y
                        && points[0].x.max(points[1].x) > door.min.x
                }
                _ => false,
            })
            .count()
    };
    assert_eq!(rules(door, bang), 0, "one turn");
    assert_eq!(rules(bang, scream), 1, "the next turn");
}

fn interrupts(script: &ScriptHandle) -> usize {
    let methods = script.sent_methods();
    methods.iter().filter(|m| *m == "bn.interrupt").count()
}

#[test]
fn escape_interrupts_the_running_command_but_does_nothing_when_idle() {
    let (mut h, script) = harness();
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(interrupts(&script), 0, "nothing is running");
    open_palette(&mut h);
    h.get_by_label("Move left (LEFT, h)").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(interrupts(&script), 1);
}

#[test]
fn status_line_offers_interrupt_only_once_a_command_has_run_long_enough_to_show() {
    let (mut h, script) = harness();
    h.run_steps(3);
    assert!(h.query_by_label("Interrupt").is_none());
    open_palette(&mut h);
    h.get_by_label("Move left (LEFT, h)").click();
    h.run_steps(2);
    assert!(
        h.query_by_label("Interrupt").is_none(),
        "a command that has just started is too short to show"
    );
    h.state().clock().advance(SETTLE);
    h.run_steps(2);
    h.get_by_label("Interrupt").click();
    h.run_steps(2);
    assert_eq!(interrupts(&script), 1);
    script.push(notice("completed", None));
    h.run_steps(3);
    assert!(h.query_by_label("Interrupt").is_none());
}

mod failures {
    use super::*;
    use bn_client_core::transport::ScriptedTransport;

    fn dying<'a>() -> (H<'a>, ScriptHandle, ScriptHandle) {
        let (t, first) = session();
        let (next, second) = session();
        let mut spare = Some(next);
        let model = EngineModel::new(Box::new(t)).with_respawn(Box::new(move || {
            Ok(Box::new(spare.take().expect("one restart"))
                as Box<dyn bn_client_egui::transport::Transport>)
        }));
        let _: &ScriptedTransport;
        let harness = Harness::builder()
            .with_size(egui::vec2(1100.0, 800.0))
            .build_ui_state(
                |ui, app: &mut App<EngineModel>| app.show(ui),
                App::new(model),
            );
        (harness, first, second)
    }

    #[test]
    fn a_dead_engine_shows_its_stderr_not_a_frozen_map_and_restart_relaunches() {
        let (mut h, first, second) = dying();
        h.run_steps(3);
        h.get_by_label("Map");
        first.close(&["loading data", "Segmentation fault"]);
        h.run_steps(3);
        h.get_by_label("The engine stopped.");
        h.get_by_label("Segmentation fault");
        assert!(h.query_by_label("Map").is_none(), "no frozen map behind it");
        h.get_by_label("Restart").click();
        h.run_steps(4);
        assert_eq!(second.sent_methods()[..2], ["bn.hello", "bn.subscribe"]);
        h.get_by_label("Map");
        assert!(h.query_by_label("Restart").is_none());
    }
}

mod overmap {
    use super::*;

    fn open_overmap<'a>() -> (H<'a>, ScriptHandle) {
        let (mut h, script) = harness();
        h.run_steps(3);
        script.push(crate::common::overmap_event(100));
        h.run_steps(3);
        (h, script)
    }

    #[test]
    fn the_overmap_screen_names_the_cursor_square_from_the_engines_lines() {
        let (h, _script) = open_overmap();
        h.get_by_role_and_label(egui::accesskit::Role::Canvas, "Overmap");
        h.get_by_label("Overmap forest");
        h.get_by_label("Route of 2 squares.");
        h.get_by_label("LEVEL 0, 100, 200");
        h.get_by_label("List Notes");
    }

    #[test]
    fn the_notes_heading_is_the_engines_and_only_while_there_are_notes() {
        let (mut h, script) = harness();
        h.run_steps(3);
        let mut event = crate::common::overmap_event(100);
        crate::common::squares_mut(&mut event)["notes_title"] = "Anmerkungen".into();
        script.push(event);
        h.run_steps(3);
        h.get_by_label("Anmerkungen");
        h.get_by_label("(99, 200) cache");
    }

    #[test]
    fn a_note_is_listed_in_its_colour_without_its_colour_tags() {
        let (mut h, script) = harness();
        h.run_steps(3);
        let mut event = crate::common::overmap_event(100);
        crate::common::squares_mut(&mut event)["notes"] = json!([{"pos": {"dim": "", "x": 99, "y": 200, "z": 0},
            "text": "<color_c_light_blue>Pond</color>"}]);
        script.push(event);
        h.run_steps(3);
        h.get_by_label("(99, 200) Pond");
        let pond = h.output().shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) => t.galley.job.sections.iter().find_map(|s| {
                let words = &t.galley.job.text[s.byte_range.start.0..s.byte_range.end.0];
                (words == "Pond").then_some(s.format.color)
            }),
            _ => None,
        });
        let plain = h.ctx.global_style().visuals.text_color();
        assert!(pond.is_some_and(|c| c != plain), "{pond:?}");
    }

    #[test]
    fn no_notes_leave_no_notes_heading() {
        let (mut h, script) = harness();
        h.run_steps(3);
        let mut event = crate::common::overmap_event(100);
        crate::common::squares_mut(&mut event)["notes"] = json!([]);
        script.push(event);
        h.run_steps(3);
        h.get_by_label("Overmap forest");
        assert!(h.query_by_label("List Notes").is_none());
    }

    #[test]
    fn the_label_reads_the_engines_lines_for_the_cursor_square() {
        let (mut h, script) = harness();
        h.run_steps(3);
        let mut event = crate::common::overmap_event(100);
        let om = crate::common::squares_mut(&mut event);
        om["cursor_here"] = "現在地。".into();
        om["cursor_note"] = "Note: cache...".into();
        script.push(event);
        h.run_steps(3);
        for line in [
            "現在地。",
            "Overmap forest",
            "Note: cache...",
            "Route of 2 squares.",
        ] {
            h.get_by_label(line);
        }
    }

    #[test]
    fn hovering_another_square_names_it_and_its_note() {
        let (mut h, _script) = open_overmap();
        let canvas = h
            .get_by_role_and_label(egui::accesskit::Role::Canvas, "Overmap")
            .rect();
        // The fixture's three rows of squares, grown to fill the room.
        let (origin, cell) = (canvas.min, canvas.height() / 3.0);
        // Cell (1, 1) is square (99, 200), which holds the note.
        h.hover_at(origin + egui::vec2(1.5 * cell, 1.5 * cell));
        h.run_steps(3);
        h.get_by_label("(99, 200, 0) cache");
    }

    #[test]
    fn clicking_a_square_moves_the_cursor_and_clicking_the_cursor_travels() {
        let (mut h, script) = open_overmap();
        let canvas = h
            .get_by_role_and_label(egui::accesskit::Role::Canvas, "Overmap")
            .rect();
        // The fixture's three rows of squares, grown to fill the room.
        let (origin, cell) = (canvas.min, canvas.height() / 3.0);
        let click = |h: &mut H, col: f32, row: f32| {
            let pos = origin + egui::vec2((col + 0.5) * cell, (row + 0.5) * cell);
            h.hover_at(pos);
            h.run_steps(1);
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                h.run_steps(1);
            }
            h.run_steps(2);
        };
        // Cell (3, 0) is square (101, 199).
        click(&mut h, 3.0, 0.0);
        assert_eq!(
            operations(&script).last().unwrap(),
            &json!({"kind":"invoke","affordance_id":"overmap:cursor",
                "args":{"pos":{"dim":"","x":101,"y":199,"z":0}}})
        );
        // Cell (2, 1) is the cursor.
        click(&mut h, 2.0, 1.0);
        assert_eq!(
            operations(&script).last().unwrap(),
            &json!({"kind":"invoke","affordance_id":"CHOOSE_DESTINATION","args":{}})
        );
    }

    #[test]
    fn escape_leaves_the_overmap_through_the_engines_quit_affordance() {
        let (mut h, script) = open_overmap();
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert_eq!(
            operations(&script).last().unwrap(),
            &json!({"kind":"invoke","affordance_id":"QUIT","args":{}})
        );
    }
}

#[test]
fn a_korean_connection_words_the_clients_own_status_and_buttons_in_korean() {
    let mut hello = fixture("hello_result");
    hello["result"]["locale"] = json!("ko");
    let (t, _script) = bn_client_egui::transport::ScriptedTransport::new();
    let t = t
        .on("bn.hello", vec![hello])
        .on("bn.subscribe", crate::common::subscribe_reply())
        .on("bn.subscribe", crate::common::subscribe_reply());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(EngineModel::new(Box::new(t))),
        );
    h.run_steps(3);
    h.get_by_label("준비");
    h.get_by_label("클라이언트 설정");
    h.get_by_label("지도");
    assert!(h.query_by_label("Ready").is_none());
}

#[test]
fn the_map_key_opens_the_clients_map_window_and_the_game_keeps_taking_keys() {
    let (t, script) = bn_client_egui::transport::ScriptedTransport::new();
    let mut subscribed = fixture("subscribe_result");
    subscribed["result"]["interaction"]["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "map", "name": "Map", "keys": ["m"]}));
    let reply = || {
        [
            subscribed.clone(),
            fixture("snapshot_part_0"),
            fixture("snapshot_part_1"),
        ]
        .to_vec()
    };
    let squares = json!({"jsonrpc": "2.0", "id": 0, "result": {
        "origin": {"dim": "", "x": 0, "y": 0, "z": 0}, "player": {"dim": "", "x": 1, "y": 1, "z": 0},
        "cols": 3, "rows": 3, "cells": [[[".", 2, 0], [".", 2, 0], [".", 2, 0]], [[".", 2, 0], [".", 2, 0], [".", 2, 0]], [[".", 2, 0], [".", 2, 0], [".", 2, 0]]], "legend": [],
        "cursor_description": "", "notes": [], "path": []}});
    let t = t
        .on("bn.hello", vec![fixture("hello_result")])
        .on("bn.subscribe", reply())
        .on("bn.subscribe", reply())
        .on("bn.overmap.cells", vec![squares.clone()])
        .on("bn.overmap.cells", vec![squares])
        .on("bn.command.submit", vec![fixture("submit_result")]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(
            |ui, app: &mut App<EngineModel>| app.show(ui),
            App::new(EngineModel::new(Box::new(t))),
        );
    h.run_steps(3);
    h.event(egui::Event::Text("m".into()));
    h.run_steps(4);
    h.get_by_label("Travel and notes");
    assert!(
        submits(&script).is_empty(),
        "the map key runs no engine command"
    );
    assert!(
        script
            .sent_methods()
            .iter()
            .any(|m| m == "bn.overmap.cells")
    );
    h.event(egui::Event::Text("k".into()));
    h.run_steps(2);
    assert_eq!(
        submits(&script)[0]["params"]["operation"],
        json!({"kind":"action","action_id":"UP"}),
        "the player moves with the map open"
    );
    h.get_by_label("Travel and notes");
}

#[test]
fn the_text_cursor_does_not_blink() {
    let (mut h, _) = harness();
    h.run_steps(3);
    assert!(!h.ctx.global_style().visuals.text_cursor.blink);
}
