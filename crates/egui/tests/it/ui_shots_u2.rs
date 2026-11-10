//! Writes PNGs of the sound lines to `$SHOT_DIR` for a person to look at.
//! Needs a Vulkan adapter, so it only runs when asked: `cargo test --test it ui_shots_u2:: -- --ignored`.
use crate::common::{fixture, session};
use bn_client_egui::transport::ScriptHandle;
use bn_client_egui::{App, EngineModel};
use eframe::egui;
use egui_kittest::Harness;
use serde_json::json;
use std::time::Duration;

type H<'a> = Harness<'a, App<EngineModel>>;

fn harness<'a>() -> (H<'a>, ScriptHandle) {
    let (t, h) = session();
    let clock = bn_client_core::Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let harness =
        crate::common::shot_harness(egui::vec2(900.0, 560.0), App::new(model).with_clock(clock));
    (harness, h)
}

fn save(h: &mut H, name: &str) {
    let dir = std::path::PathBuf::from(std::env::var("SHOT_DIR").expect("SHOT_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().expect("renders").save(dir.join(name)).unwrap();
}

#[test]
#[ignore = "needs a Vulkan adapter and SHOT_DIR"]
fn shots() {
    let (mut h, script) = harness();
    h.run_steps(3);
    script.push(fixture("events_41_walk"));
    for (n, text) in ["gargling grunting", "gargling grunting", "a door slamming"]
        .into_iter()
        .enumerate()
    {
        script.push(
            json!({"jsonrpc": "2.0", "method": "bn.events", "params": {"epoch": "e7f3", "events": [{
            "sequence": (42 + n).to_string(), "revision": "32", "type": "sound.heard",
            "data": {"text": text, "volume": 52, "logged": false}}]}}),
        );
    }
    for (secs, name) in [
        (0, "sounds-0s.png"),
        (6, "sounds-6s.png"),
        (5, "sounds-11s.png"),
    ] {
        h.state().clock().advance(Duration::from_secs(secs));
        h.run_steps(4);
        save(&mut h, name);
    }
}
