//! The engine-drawn sidebar shows whole rows only: when the window is too short for all of its rows, the panel ends
//! between two rows instead of through one.
use crate::common::{fixture, session};
use bn_client_egui::{App, EngineModel};
use eframe::egui;
use egui_kittest::Harness;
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

#[test]
fn a_drawn_sidebar_taller_than_the_window_never_cuts_a_row() {
    for (width, height) in [(1280.0, 720.0), (1000.0, 500.0), (1280.0, 640.0)] {
        let (t, script) = session();
        let mut h = Harness::builder()
            .with_size(egui::vec2(width, height))
            .build_ui_state(
                |ui, app: &mut App<EngineModel>| app.show(ui),
                App::new(EngineModel::new(Box::new(t))),
            );
        h.run_steps(3);
        let mut event = fixture("events_41_walk");
        let mut avatar = example("avatar with creatures on the compass");
        let rows = (0..60)
            .map(|n| json!([[format!("row{n:02}"), 7, 0]]))
            .collect::<Vec<_>>();
        avatar["sidebar"] =
            json!({"side": "right", "width": 50, "canvas": {"cols": 50, "rows": rows}});
        event["params"]["events"][0]["changes"]["avatar"] = avatar;
        script.push(event);
        h.run_steps(6);
        assert_eq!(hidden(&h), vec![], "{width}x{height}");
    }
}
