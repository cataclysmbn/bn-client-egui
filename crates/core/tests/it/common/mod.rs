#![allow(dead_code)]
use bn_client_core::interaction::Interaction;
use bn_client_core::protocol::{AffordanceRole, Component, InvokeArgs, Row};
use bn_client_core::transport::{ScriptHandle, ScriptedTransport};
use bn_client_core::watchdog::Watchdog;
use bn_client_core::{EngineModel, FailureKind, GameModel, interaction};
use serde_json::Value;
use std::time::Duration;

pub fn fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/design.json"
    ))
    .unwrap();
    serde_json::from_str::<Value>(&text).unwrap()[name].clone()
}

/// The screen `bn.panel.view` answers for `panel` (`character` or `inventory`), from the engine's examples.
pub fn panel_view(panel: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/0.3.examples/{panel}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let all = serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap();
    all["valid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == format!("{panel} panel"))
        .unwrap()["value"]
        .clone()
}

pub fn subscribe_reply() -> Vec<Value> {
    ["subscribe_result", "snapshot_part_0", "snapshot_part_1"]
        .map(fixture)
        .to_vec()
}

/// Answers hello and subscribe with the fixture session; extra replies can be chained.
pub fn session() -> (ScriptedTransport, ScriptHandle) {
    let (t, h) = ScriptedTransport::new();
    (
        t.on("bn.hello", vec![fixture("hello_result")])
            .on("bn.subscribe", subscribe_reply()),
        h,
    )
}

/// A model that finished hello, subscribe and the snapshot.
pub fn connected(script: ScriptedTransport) -> EngineModel {
    let mut m = EngineModel::new(Box::new(script));
    m.poll();
    assert!(m.live());
    m
}

/// One step of the avatar by the engine's move action for the direction `(dx, dy)`.
pub fn step(model: &mut EngineModel, dx: i32, dy: i32) -> bool {
    let id = match (dx, dy) {
        (0, -1) => "UP",
        (1, -1) => "RIGHTUP",
        (1, 0) => "RIGHT",
        (1, 1) => "RIGHTDOWN",
        (0, 1) => "DOWN",
        (-1, 1) => "LEFTDOWN",
        (-1, 0) => "LEFT",
        _ => "LEFTUP",
    };
    model.invoke_action(id)
}

/// Polls the model until `done`; the engine is silent while it loads, so the watchdog is the live one.
pub fn wait_for(model: &mut EngineModel, what: &str, done: impl FnMut(&EngineModel) -> bool) {
    poll_until(
        model,
        what,
        (Watchdog::live(), Duration::from_millis(50)),
        done,
    );
}

/// The same for a probe that samples every 20 ms and lets a slow engine stay silent for 400 s, 1500 s in all.
pub fn wait_long(model: &mut EngineModel, what: &str, done: impl FnMut(&EngineModel) -> bool) {
    let watchdog = Watchdog::new(Duration::from_secs(400), Duration::from_secs(1500));
    poll_until(model, what, (watchdog, Duration::from_millis(20)), done);
}

fn poll_until(
    model: &mut EngineModel,
    what: &str,
    (mut watchdog, every): (Watchdog, Duration),
    mut done: impl FnMut(&EngineModel) -> bool,
) {
    while !done(model) {
        let failure = model.failure().filter(|f| f.kind != FailureKind::Stalled);
        assert!(failure.is_none(), "waiting for {what}: {failure:?}");
        assert!(
            !watchdog.expired(model.received()),
            "timed out waiting for {what}: {:?} {:?} {:?}",
            model.messages(),
            model.failure(),
            model
                .screens()
                .iter()
                .map(|s| (&s.screen_id, s.kind.as_deref(), s.affordances.len()))
                .collect::<Vec<_>>()
        );
        model.poll();
        close_debug_message(model);
        std::thread::sleep(every);
    }
}

/// Presses `key` on the top screen as a player does, once no command is in flight, without waiting for what it runs.
pub fn submit_key(model: &mut EngineModel, key: &str) {
    wait_for(model, "the previous command", |m| !m.busy());
    let top = model.screens().last().cloned().expect("a screen");
    let out = Interaction::default().press(&top, key, &|_| 1, &|list| model.rows(list));
    let (id, args) = out
        .invoke
        .unwrap_or_else(|| panic!("{key} runs nothing on {}", top.screen_id));
    model
        .invoke_affordance(&id, args)
        .unwrap_or_else(|e| panic!("{key}: {e:?}"));
}

/// Presses `key` on the top screen and waits for what it runs to finish.
pub fn press(model: &mut EngineModel, key: &str) {
    submit_key(model, key);
    wait_for(model, key, |m| !m.busy());
}

/// The lines the top screen draws, when it only draws itself.
pub fn drawn_lines(model: &EngineModel) -> Vec<String> {
    match model.screens().last().and_then(|s| s.root.as_ref()) {
        Some(Component::Canvas(canvas)) => canvas
            .rows
            .iter()
            .map(|row| row.iter().map(|cell| cell.0.as_str()).collect())
            .collect(),
        _ => vec![],
    }
}

/// Whether the main menu is the top screen.
pub fn on_main_menu(model: &EngineModel) -> bool {
    model.screens().last().and_then(|s| s.context.as_deref()) == Some("MAIN_MENU")
}

/// Selects the tab of the main menu whose hotkey is `hotkey`, once the menu is on top.
pub fn main_menu_tab(model: &mut EngineModel, hotkey: &str) {
    wait_for(model, "the main menu", on_main_menu);
    press(model, hotkey);
}

/// Moves the main menu's cursor onto the entry labelled `label` and submits it, without waiting for what it runs.
pub fn submit_main_menu(model: &mut EngineModel, label: &str) {
    let cursor = |m: &EngineModel| drawn_lines(m).into_iter().find(|l| l.contains('»'));
    let mut key = "DOWN";
    for _ in 0..30 {
        let at = cursor(model);
        if at.as_deref().is_some_and(|l| l.contains(label)) {
            return submit_key(model, "RETURN");
        }
        press(model, key);
        // The cursor stops at the end of a list that does not wrap; it then goes back up.
        if cursor(model) == at {
            key = "UP";
        }
    }
    panic!("the main menu lists no {label}: {:?}", drawn_lines(model));
}

/// Runs the entry labelled `label` of the main menu's selected tab and waits for it to finish.
pub fn main_menu_entry(model: &mut EngineModel, label: &str) {
    submit_main_menu(model, label);
    wait_for(model, label, |m| !m.busy());
}

/// Starts the tutorial from the main menu's New Game tab.
pub fn start_tutorial(model: &mut EngineModel) {
    main_menu_tab(model, "n");
    main_menu_entry(model, "Tutorial");
}

/// The rows the lists of the top screen hold, each with the id of its list.
pub fn top_rows(model: &EngineModel) -> Vec<(String, Row)> {
    let Some(root) = model.screens().last().and_then(|s| s.root.as_ref()) else {
        return vec![];
    };
    root.nested()
        .into_iter()
        .filter_map(|c| match c {
            Component::List(list) => Some(list),
            _ => None,
        })
        .flat_map(|list| {
            let rows = model.rows(list).into_iter().cloned();
            rows.map(|row| (list.head.id.clone(), row))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The text the top screen shows outside its lists.
pub fn top_text(model: &EngineModel) -> String {
    let Some(root) = model.screens().last().and_then(|s| s.root.as_ref()) else {
        return String::new();
    };
    root.nested()
        .into_iter()
        .filter_map(|c| match c {
            Component::Text(text) => Some(text.markup.shown()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first row of the top screen whose label is `label`, else the first whose label contains it.
pub fn row_labelled(model: &EngineModel, label: &str) -> Option<(String, Row)> {
    let rows = top_rows(model);
    let exact = rows.iter().position(|(_, r)| r.label.shown() == label);
    let at = exact.or_else(|| {
        rows.iter()
            .position(|(_, r)| r.label.shown().contains(label))
    })?;
    rows.into_iter().nth(at)
}

/// Chooses the row labelled `label` once the top screen lists it, with its list's choose affordance.
pub fn submit_label(model: &mut EngineModel, label: &str) {
    wait_for(model, label, |m| {
        !m.busy() && row_labelled(m, label).is_some()
    });
    let (list, row) = row_labelled(model, label).expect("listed");
    let args = InvokeArgs {
        row: Some(row.id.clone()),
        ..Default::default()
    };
    model
        .invoke_affordance(&format!("bn:choose:{list}"), args)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
}

/// Chooses the row labelled `label` and waits for the command to finish.
pub fn choose_label(model: &mut EngineModel, label: &str) {
    submit_label(model, label);
    wait_for(model, &format!("{label} to finish"), |m| !m.busy());
}

/// Closes the screens over the map, as a player does, each by its way out.
pub fn dismiss_popups(model: &mut EngineModel) {
    for _ in 0..20 {
        wait_for(model, "the previous command", |m| !m.busy());
        if interaction::on_map(model.screens()) {
            return;
        }
        let top = model.screens().last().map(|s| s.screen_id.clone());
        let id = way_out(model).unwrap_or_else(|| panic!("{top:?} offers no way out"));
        model
            .invoke_affordance(&id, InvokeArgs::default())
            .unwrap_or_else(|e| panic!("{id}: {e:?}"));
        wait_for(model, "the pop-up closing", |m| !m.busy());
        std::thread::sleep(Duration::from_millis(500));
        model.poll();
    }
    panic!("a pop-up stays open: {:?}", model.screens().last());
}

/// Whether the top screen has a text field to type into.
pub fn prompts(model: &EngineModel) -> bool {
    form_submit(model).is_some()
}

fn form_submit(model: &EngineModel) -> Option<String> {
    let root = model.screens().last()?.root.as_ref()?;
    root.nested().into_iter().find_map(|c| match c {
        Component::Form(form) => form.submit.clone(),
        _ => None,
    })
}

/// Types `text` into the top screen's text field and submits it.
pub fn submit_text(model: &mut EngineModel, text: &str) {
    wait_for(model, "the text field", |m| !m.busy() && prompts(m));
    let id = form_submit(model).expect("a text field");
    let args = InvokeArgs {
        text: Some(text.into()),
        ..Default::default()
    };
    model
        .invoke_affordance(&id, args)
        .unwrap_or_else(|e| panic!("{id}: {e:?}"));
}

/// The affordance a player closes the top screen with: its cancel, else its confirm, else a key nothing binds.
pub fn way_out(model: &EngineModel) -> Option<String> {
    let top = model.screens().last()?;
    [
        AffordanceRole::Cancel,
        AffordanceRole::Confirm,
        AffordanceRole::AnyKey,
    ]
    .into_iter()
    .find_map(|role| interaction::with_role(top, role))
    .map(|a| a.id.clone())
}

/// Closes the debug message the tutorial's save raises while loading, as it names no scenario, once no command is
/// in flight: it offers only a list of choices, and a player picks Continue. Any other debug message stays, so a real
/// engine error fails the test.
pub fn close_debug_message(model: &mut EngineModel) {
    let debug = model.screens().last().and_then(|s| s.context.as_deref()) == Some("DEBUG_MSG");
    let tutorial = top_text(model).contains("non-existent scenario '(null)'");
    if !debug || !tutorial || model.busy() {
        return;
    }
    if let Some((list, row)) = row_labelled(model, "Continue") {
        let args = InvokeArgs {
            row: Some(row.id.clone()),
            ..Default::default()
        };
        let _ = model.invoke_affordance(&format!("bn:choose:{list}"), args);
    }
}
