//! Writes PNGs of the windows and the map zoom to `$SHOT_DIR` for a person to look at.
//! Needs a Vulkan adapter, so it only runs when asked: `cargo test --test it ui_shots_u1:: -- --ignored`.
use crate::common::{fixture, subscribe_reply};
use bn_client_egui::transport::{ScriptHandle, ScriptedTransport};
use bn_client_egui::{App, EngineModel};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

type H<'a> = Harness<'a, App<EngineModel>>;

fn harness<'a>(settings: &std::path::Path) -> (H<'a>, ScriptHandle) {
    let mut reply = subscribe_reply();
    reply[0]["result"]["interaction"]["actions"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"id":"zoom_in","name":"Zoom in","keys":["z"]}),
            json!({"id":"zoom_out","name":"Zoom out","keys":["Z"]}),
            json!({"id":"SCROLL_UP","name":"Scroll up","keys":["PPAGE"]}),
            json!({"id":"SCROLL_DOWN","name":"Scroll down","keys":["NPAGE"]}),
        ]);
    let (t, script) = ScriptedTransport::new();
    let t = t
        .on("bn.hello", vec![fixture("hello_result")])
        .on("bn.subscribe", reply.clone())
        .on("bn.subscribe", reply);
    let clock = bn_client_core::Clock::manual();
    let model = EngineModel::new(Box::new(t)).with_clock(clock.clone());
    let mut app = App::new(model).with_clock(clock);
    if std::env::var_os("U1_SETTINGS").is_some() {
        app = app.with_settings(settings.into());
    }
    let h = crate::common::shot_harness(egui::vec2(1100.0, 700.0), app);
    (h, script)
}

fn row(id: &str, label: &str, columns: Value) -> Value {
    json!({"id":id,"label":label,"enabled":true,"description":"","denial":"","selectable":true,
        "selected":false,"columns":columns})
}

fn open(h: &mut H, script: &ScriptHandle, title: &str, rows: Vec<Value>) {
    h.run_steps(3);
    script.push(fixture("events_41_walk"));
    script.push(fixture("events_42_message"));
    let mut menu = fixture("events_43_menu");
    let screen = &mut menu["params"]["events"][0]["changes"]["interaction"]["stack"][1];
    screen["title"] = title.into();
    let list = &mut screen["root"]["children"][1];
    list["total"] = rows.len().into();
    list["rows"] = rows.into();
    script.push(menu);
    h.run_steps(5);
}

fn save(h: &mut H, name: &str) {
    let dir = std::path::PathBuf::from(std::env::var("SHOT_DIR").expect("SHOT_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().expect("renders").save(dir.join(name)).unwrap();
}

fn debug_rows() -> Vec<Value> {
    (0..14)
        .map(|i| row(&format!("e:{i}"), &format!("Debug entry {i}"), json!([])))
        .collect()
}

fn click(h: &mut H, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn drag(h: &mut H, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.run_steps(2);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(button(from, true));
    h.run_steps(1);
    h.hover_at((from + to.to_vec2()) / 2.0);
    h.run_steps(1);
    h.hover_at(to);
    h.run_steps(2);
    h.event(button(to, false));
    h.run_steps(3);
}

fn rect(h: &H, role: egui::accesskit::Role, label: &str) -> egui::Rect {
    let found = h
        .query_all_by_label(label)
        .find(|n| n.accesskit_node().role() == role && n.accesskit_node().bounding_box().is_some());
    if found.is_none() {
        eprintln!("SHOT: no {role:?} labelled {label}");
    }
    found.map_or(egui::Rect::NOTHING, |n| n.rect())
}

#[test]
#[ignore = "needs a Vulkan adapter and SHOT_DIR"]
fn windows() {
    let file = crate::common::scratch("u1-shots").join("settings.json");
    let (mut h, script) = harness(&file);
    open(&mut h, &script, "Debug", debug_rows());
    save(&mut h, "menu.png");
    // Collapsed from the title bar's arrow.
    let (mut c, script) = harness(&file);
    open(&mut c, &script, "Debug", debug_rows());
    let dialog = c.get_by_label("Debug").rect();
    let bar = rect(&c, egui::accesskit::Role::TitleBar, "Move window");
    click(&mut c, egui::pos2(dialog.left() + 14.0, bar.center().y));
    save(&mut c, "collapsed.png");

    // Dragged by its title and resized from its bottom edge.
    let (mut d, script) = harness(&file);
    open(&mut d, &script, "Debug", debug_rows());
    let bar = rect(&d, egui::accesskit::Role::TitleBar, "Move window");
    drag(
        &mut d,
        bar.center(),
        bar.center() + egui::vec2(-120.0, 70.0),
    );
    let dialog = d.get_by_label("Debug").rect();
    let edge = egui::pos2(dialog.center().x, dialog.bottom() + 2.0);
    drag(&mut d, edge, edge + egui::vec2(0.0, -140.0));
    save(&mut d, "dragged-and-resized.png");

    // Narrowed from its left edge.
    let narrow = crate::common::scratch("u1-shots-narrow").join("settings.json");
    let (mut n, script) = harness(&narrow);
    open(&mut n, &script, "Debug", debug_rows());
    let dialog = n.get_by_label("Debug").rect();
    let edge = egui::pos2(dialog.left() - 2.0, dialog.center().y);
    drag(&mut n, edge, edge + egui::vec2(250.0, 0.0));
    save(&mut n, "menu-narrowed.png");
}

#[test]
#[ignore = "needs a Vulkan adapter and SHOT_DIR"]
fn zoom() {
    let file = crate::common::scratch("u1-zoom").join("settings.json");
    let (mut h, _script) = harness(&file);
    h.run_steps(4);
    let step = |h: &mut H, key: &str, name: &str| {
        for _ in 0..2 {
            h.event(egui::Event::Text(key.into()));
            h.run_steps(3);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        h.state().clock().advance(std::time::Duration::from_secs(1));
        h.run_steps(10);
        save(h, name);
    };
    save(&mut h, "zoom-0.png");
    step(&mut h, "z", "zoom-plus2.png");
    step(&mut h, "Z", "zoom-0-again.png");
    step(&mut h, "Z", "zoom-minus2.png");
}
