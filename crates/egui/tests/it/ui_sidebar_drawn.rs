//! The engine-drawn sidebar shows whole rows only: when the window is too short for all of its rows, the panel ends
//! between two rows instead of through one.
use crate::common::{fixture, session};
use bn_client_egui::{App, EngineModel};
use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::{Value, json};

fn example(name: &str) -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../core/tests/fixtures/0.3.examples/world.json"
    ))
    .unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    let mut found = all["valid"].as_array().unwrap().iter();
    found.find(|e| e["name"] == name).unwrap()["value"].clone()
}

/// Per glyph of the drawing that shows in part, the part its clip rectangle hides, in points.
fn hidden(h: &Harness<'_, App<EngineModel>>) -> Vec<(String, f32)> {
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| {
            let egui::Shape::Text(text) = &clipped.shape else {
                return None;
            };
            let name = text.galley.text().to_string();
            let full = text.visual_bounding_rect();
            let shown = full.intersect(clipped.clip_rect).height().max(0.0);
            let lost = full.height() - shown;
            (matches!(name.as_str(), "r" | "o" | "w") && shown > 0.5 && lost > 0.5)
                .then_some((name, lost))
        })
        .collect()
}

/// A session at `size` whose engine draws a sidebar of 60 rows, `row00` to `row59`.
fn tall_sidebar(
    size: egui::Vec2,
) -> (
    Harness<'static, App<EngineModel>>,
    bn_client_egui::transport::ScriptHandle,
) {
    let (t, script) = session();
    let mut h = Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut App<EngineModel>| app.show(ui),
        App::new(EngineModel::new(Box::new(t))),
    );
    h.run_steps(3);
    let mut event = fixture("events_41_walk");
    let mut avatar = example("avatar with creatures on the compass");
    let rows = (0..60)
        .map(|n| json!([[format!("row{n:02}"), 7, 0]]))
        .collect::<Vec<_>>();
    avatar["sidebar"] = json!({"side": "right", "width": 50, "canvas": {"cols": 50, "rows": rows}});
    event["params"]["events"][0]["changes"]["avatar"] = avatar;
    script.push(event);
    h.run_steps(4);
    (h, script)
}

#[test]
fn a_drawn_sidebar_taller_than_the_window_never_cuts_a_row() {
    for (width, height) in [(1280.0, 720.0), (1000.0, 500.0), (1280.0, 640.0)] {
        let (mut h, _script) = tall_sidebar(egui::vec2(width, height));
        h.run_steps(2);
        assert_eq!(hidden(&h), vec![], "{width}x{height}");
    }
}

/// A touchpad scrolls a few points a frame; the sidebar follows it and still ends on whole rows.
#[test]
fn a_drawn_sidebar_scrolls_by_a_touchpad() {
    let (mut h, _script) = tall_sidebar(egui::vec2(1000.0, 500.0));
    let top = h.get_by_label("row00").rect().top();
    h.hover_at(h.get_by_label("row05").rect().center());
    for _ in 0..20 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -4.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(30);
    let moved = top - h.get_by_label("row00").rect().top();
    assert!(moved > 40.0, "the rows moved up {moved}");
    assert_eq!(hidden(&h), vec![]);
}

#[test]
fn a_drawn_sidebar_keeps_its_rows_whole_under_a_canvas_screen_of_a_bigger_font() {
    let (mut h, script) = tall_sidebar(egui::vec2(1000.0, 500.0));
    let map = fixture("subscribe_result")["result"]["interaction"]["stack"][0].clone();
    let screen = json!({"screen_id": "screen:9", "role": "dialog", "title": "Big",
        "root": {"id": "canvas", "kind": "canvas", "cols": 4, "rows": [[["big", 15, 0]]]},
        "refresh_ms": 100, "affordances": []});
    script.push(json!({"jsonrpc": "2.0", "method": "bn.events", "params": {"epoch": "e7f3", "events": [{
        "sequence": "42", "revision": "33", "type": "interaction.changed", "changes": {"interaction": {
        "boundary_id": "b:60",
        "readiness": {"phase": "playing", "game_ready": true, "accepts_interaction_commands": true,
            "accepts_registered_actions": true},
        "actions": [], "stack": [map, screen]}}}]}}));
    h.run_steps(8);
    assert_eq!(hidden(&h), vec![]);
}
