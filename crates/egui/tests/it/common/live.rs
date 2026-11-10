//! What a test against a real engine (`BN_ENGINE`, and `BN_ROOT` when the game root is not beside it) does
//! between its own steps: start the client over an English engine, wait for the engine, pick from its menus.
use bn_client_egui::interaction::InvokeError;
use bn_client_egui::interaction::{on_map, with_role};
use bn_client_egui::protocol::InvokeArgs;
use bn_client_egui::protocol::{AffordanceRole, Component, Row};
use bn_client_egui::transport::{Profile, StdioTransport, game_root};
use bn_client_egui::watchdog::Watchdog;
use bn_client_egui::{App, EngineModel, FailureKind, GameModel};
use eframe::egui;
use egui_kittest::Harness;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub type H<'a> = Harness<'a, App<EngineModel>>;

/// The engine binary the tests run.
pub fn engine() -> PathBuf {
    std::env::var_os("BN_ENGINE").expect("set BN_ENGINE").into()
}

/// The game root of `engine()`.
pub fn root() -> PathBuf {
    game_root(&engine(), std::env::var_os("BN_ROOT").map(Into::into)).expect("game root")
}

/// A new engine in a profile of its own whose game language is English: tests name what they pick by its
/// English label, whatever the language of the machine they run on. It runs on the seed `BN_SEED`, else `2`,
/// so a new game starts in the same place at the same hour every run.
pub fn english_transport() -> StdioTransport {
    english_transport_on(&std::env::var("BN_SEED").unwrap_or_else(|_| "2".into()))
}

thread_local! {
    /// The profile of the engine this test thread spawned last; tests run on threads of their own.
    static PROFILE: std::cell::RefCell<std::path::PathBuf> = std::cell::RefCell::default();
    /// The profile `reserve_profile` set aside for the next engine this thread spawns.
    static RESERVED: std::cell::RefCell<Option<std::path::PathBuf>> = std::cell::RefCell::default();
    /// The profiles this test thread made, removed when the test ends.
    static MADE: MadeProfiles = MadeProfiles::default();
}

#[derive(Default)]
struct MadeProfiles(std::cell::RefCell<Vec<std::path::PathBuf>>);

impl Drop for MadeProfiles {
    fn drop(&mut self) {
        for dir in self.0.borrow().iter() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// A profile directory no engine of this process has had yet.
fn new_profile() -> std::path::PathBuf {
    static SPAWNED: AtomicUsize = AtomicUsize::new(0);
    let n = SPAWNED.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("bn-live-{}-{n}", std::process::id()));
    MADE.with(|made| made.0.borrow_mut().push(dir.clone()));
    dir
}

/// The profile directory the next engine this test spawns will have, for files it must find there at its start.
pub fn reserve_profile() -> std::path::PathBuf {
    let dir = new_profile();
    RESERVED.set(Some(dir.clone()));
    dir
}

/// The profile directory of the engine this test spawned last, where its mod files are written.
pub fn profile_dir() -> std::path::PathBuf {
    PROFILE.with_borrow(Clone::clone)
}

/// `english_transport()` on `seed`, for a test that needs a start the default seed does not give.
pub fn english_transport_on(seed: &str) -> StdioTransport {
    english_transport_with(seed, &[])
}

/// `english_transport_on(seed)` with `files` (name, content) written to the profile's config directory first.
pub fn english_transport_with(seed: &str, files: &[(&str, String)]) -> StdioTransport {
    let dir = RESERVED.take().unwrap_or_else(new_profile);
    PROFILE.set(dir.clone());
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("options.json"),
        r#"[{"name":"USE_LANG","value":"en_US"}]"#,
    )
    .unwrap();
    for (name, content) in files {
        std::fs::write(config.join(name), content).unwrap();
    }
    let profile = Profile {
        fresh: false,
        userdir: Some(dir),
        configdir: Some(config),
        seed: Some(seed.into()),
    };
    StdioTransport::spawn_with(&engine(), &profile).expect("engine starts")
}

/// The client drawing `UltimateCataclysm` tiles over `english_transport()`, in a window of `size`, its fonts the
/// game's.
pub fn tiled<'a>(name: &str, size: egui::Vec2) -> H<'a> {
    let root = root();
    let dir = super::scratch(name);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.json");
    std::fs::write(&settings, r#"{"tiles":true,"tileset":"UltimateCataclysm"}"#).unwrap();
    let app = App::new(EngineModel::new(Box::new(english_transport())))
        .with_settings(settings)
        .with_root(root.clone())
        .with_target_format(eframe::wgpu::TextureFormat::Rgba8Unorm);
    let h = Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / 60.0)
        .wgpu()
        .build_ui_state(|ui, app: &mut App<EngineModel>| app.show(ui), app);
    bn_client_egui::fonts::install(&h.ctx, &root);
    h
}

/// Steps the client until `done`; fails naming `what` once the engine has been silent for `secs`.
pub fn run_until(h: &mut H, what: &str, secs: u64, mut done: impl FnMut(&H) -> bool) {
    let mut watchdog = Watchdog::new(Duration::from_secs(secs), Duration::from_secs(900));
    while !done(h) {
        let failure = h
            .state()
            .model
            .failure()
            .filter(|f| f.kind != FailureKind::Stalled);
        assert!(failure.is_none(), "{what}: {failure:?}");
        assert!(
            !watchdog.expired(h.state().model.received()),
            "timed out: {what}; {:?}; {:?}",
            h.state().model.command(),
            h.state().model.screens().last().map(|s| &s.screen_id)
        );
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Invokes `affordance` on `row` of the screen on top once the screen offers it and the engine is free.
pub fn choose(h: &mut H, affordance: &str, row: &str) {
    let offered = |h: &H| {
        h.state()
            .model
            .screens()
            .last()
            .is_some_and(|s| s.affordances.iter().any(|a| a.id == affordance))
    };
    loop {
        run_until(h, row, 180, |h| offered(h) && !h.state().model.busy());
        // A frame takes in what the engine sent since the last one, as a player's click comes after it.
        h.run_steps(1);
        if !offered(h) || h.state().model.busy() {
            continue;
        }
        let args = InvokeArgs {
            row: Some(row.into()),
            ..Default::default()
        };
        match h.state_mut().model.invoke_affordance(affordance, args) {
            Err(InvokeError::Busy) => h.run_steps(1),
            sent => return sent.unwrap_or_else(|e| panic!("{affordance} on {row}: {e:?}")),
        }
    }
}

/// Sets safe mode off, whatever it holds: a start with a zombie in view refuses every step while it is on, as
/// natively.
pub fn safe_mode_off(h: &mut H) {
    let off = |h: &H| {
        h.state()
            .model
            .modes()
            .iter()
            .any(|m| m.id == "safe_mode" && m.value == "off")
    };
    run_until(h, "the modes", 180, |h| {
        !h.state().model.modes().is_empty() && !h.state().model.busy()
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    while !off(h) {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out: safe mode off"
        );
        if !h.state_mut().model.set_mode("safe_mode", "off") {
            h.run_steps(1);
        }
        run_until(h, "safe mode off", 120, |h| !h.state().model.busy());
    }
}

/// The list the top screen's `bn:choose:<list>` affordance picks from: that affordance's id and the list's rows.
pub fn choices(model: &EngineModel) -> Option<(String, Vec<Row>)> {
    let screen = model.screens().last()?;
    let choose = screen
        .affordances
        .iter()
        .find(|a| a.id.starts_with("bn:choose:"))?;
    let id = choose.id.strip_prefix("bn:choose:")?;
    let Component::List(list) = screen.root.as_ref()?.find(id)? else {
        return None;
    };
    let rows = model.rows(list).into_iter().cloned().collect();
    Some((choose.id.clone(), rows))
}

/// Whether the list on top has a row labelled `label`.
pub fn has_choice(model: &EngineModel, label: &str) -> bool {
    choices(model).is_some_and(|(_, rows)| rows.iter().any(|r| r.label.shown() == label))
}

/// Chooses the row of the list on top labelled `label`, else the first whose label contains it, once the list
/// has it: `East` is East, not North East.
pub fn pick(h: &mut H, label: &str) {
    let listed = |h: &H| {
        let (affordance, rows) = choices(&h.state().model)?;
        let exact = rows.iter().position(|r| r.label.shown() == label);
        let at = exact.or_else(|| rows.iter().position(|r| r.label.shown().contains(label)))?;
        Some((affordance, rows[at].id.clone()))
    };
    run_until(h, label, 120, |h| {
        !h.state().model.busy() && listed(h).is_some()
    });
    let (affordance, id) = listed(h).expect("listed");
    choose(h, &affordance, &id);
    run_until(h, label, 120, |h| !h.state().model.busy());
    h.run_steps(3);
}

/// The affordance that closes the pop-up on top: its cancel, else its confirm, else its any-key affordance.
pub fn closer(model: &EngineModel) -> Option<String> {
    let screen = model.screens().last()?;
    [
        AffordanceRole::Cancel,
        AffordanceRole::Confirm,
        AffordanceRole::AnyKey,
    ]
    .into_iter()
    .find_map(|role| with_role(screen, role))
    .map(|a| a.id.clone())
}

/// Closes the pop-up on top through its `closer`.
pub fn dismiss_popup(h: &mut H) {
    let id = closer(&h.state().model).unwrap_or_else(|| {
        panic!(
            "a pop-up cannot be closed: {:?}",
            h.state().model.screens().last()
        )
    });
    run_until(h, "popup", 180, |h| !h.state().model.busy());
    match (h.state_mut().model).invoke_affordance(&id, InvokeArgs::default()) {
        Err(InvokeError::Busy) => h.run_steps(1),
        sent => sent.unwrap_or_else(|e| panic!("{id}: {e:?}")),
    }
    run_until(h, "popup", 180, |h| !h.state().model.busy());
    h.run_steps(3);
}

/// Closes the pop-ups on top until the map takes the input.
pub fn dismiss_popups(h: &mut H) {
    for _ in 0..20 {
        if on_map(h.state().model.screens()) {
            return;
        }
        dismiss_popup(h);
    }
    panic!(
        "a pop-up stays open: {:?}",
        h.state().model.screens().last()
    );
}

/// The entry the main menu's cursor is on, as drawn.
fn main_menu_cursor(model: &EngineModel) -> Option<String> {
    let Component::Canvas(canvas) = model.screens().last()?.root.as_ref()? else {
        return None;
    };
    canvas.rows.iter().find_map(|row| {
        let line = row.iter().map(|cell| cell.0.as_str()).collect::<String>();
        let (_, entry) = line.split_once('»')?;
        Some(
            entry
                .trim_matches(|c: char| c == '│' || c.is_whitespace())
                .to_string(),
        )
    })
}

/// Frames until the command the last key sent is done.
fn key_done(h: &mut H) {
    h.run_steps(1);
    run_until(h, "the key", 180, |h| !h.state().model.busy());
    h.run_steps(1);
}

/// Picks the entry `label` of the main menu's tab with the hotkey `tab` with the keys a player presses: the tab's
/// hotkey, the arrows until the cursor is on the entry, then Enter. Does not wait for what it runs.
pub fn main_menu_entry(h: &mut H, tab: &str, label: &str) {
    run_until(h, "the main menu", 180, |h| {
        on_main_menu(&h.state().model) && !h.state().model.busy()
    });
    h.run_steps(1);
    h.event(egui::Event::Text(tab.into()));
    key_done(h);
    let mut key = egui::Key::ArrowDown;
    for _ in 0..30 {
        let at = main_menu_cursor(&h.state().model);
        if at.as_deref() == Some(label) {
            h.key_press(egui::Key::Enter);
            return h.run_steps(1);
        }
        h.key_press(key);
        key_done(h);
        // The cursor stops at the end of a list that does not wrap; it then goes back up.
        if main_menu_cursor(&h.state().model) == at {
            key = egui::Key::ArrowUp;
        }
    }
    panic!("the main menu lists no {label}");
}

/// The main menu's New Game entry `label`, played until the map shows and its pop-ups are closed.
pub fn new_game(h: &mut H, label: &str) {
    main_menu_entry(h, "n", label);
    run_until(h, "the map", 900, |h| h.state().model.size().x > 0);
    run_until(h, "the settled game", 300, |h| !h.state().model.busy());
    dismiss_popups(h);
    settle(h);
}

/// Half a second of frames, for the engine's answers to land.
pub fn settle(h: &mut H) {
    for _ in 0..30 {
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Writes the client as drawn to `$SHOT_DIR/name`, when `SHOT_DIR` is set.
pub fn save(h: &mut H, name: &str) {
    let image = h.render().expect("renders");
    if let Some(dir) = std::env::var_os("SHOT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        image.save(std::path::Path::new(&dir).join(name)).unwrap();
    }
}

/// The faults that keep the frame last drawn from being read, against the screen on top.
pub fn faults(h: &H) -> Vec<String> {
    let screen = (h.state().model.screens().last()).map_or(serde_json::Value::Null, |s| {
        serde_json::to_value(s).unwrap()
    });
    crate::common::legible::legible(h, &screen)
        .into_iter()
        .map(|f| format!("{:?} {}", f.kind, f.what))
        .collect()
}

/// `save`, and the frame must be legible: no line cut or cut short, no word broken, no window outside the room.
pub fn save_legible(h: &mut H, name: &str) {
    save(h, name);
    let faults = faults(h);
    assert!(faults.is_empty(), "{name}: {faults:?}");
}

/// Whether a screen other than the map takes the input: the engine has sent a stack and its top is no map.
pub fn in_screen(model: &EngineModel) -> bool {
    !model.screens().is_empty() && !on_map(model.screens())
}

/// Whether the screen on top is the main menu.
pub fn on_main_menu(model: &EngineModel) -> bool {
    model.screens().last().and_then(|s| s.context.as_deref()) == Some("MAIN_MENU")
}

/// Whether the screen on top says `text` anywhere in its components.
pub fn says(model: &EngineModel, text: &str) -> bool {
    (model.screens().last()).is_some_and(|s| serde_json::to_string(s).unwrap().contains(text))
}

/// The affordance of the screen on top that takes a typed text or a count, as a prompt asks for it.
pub fn prompt(model: &EngineModel) -> Option<String> {
    let args = |a: &&bn_client_egui::protocol::Affordance| {
        (a.args.as_ref()).is_some_and(|s| s.text.is_some() || s.count.is_some())
    };
    let screen = model.screens().last()?;
    screen.affordances.iter().find(args).map(|a| a.id.clone())
}

/// Answers the prompt on top with `text` (a count, where it asks for a number).
pub fn fill(h: &mut H, text: &str) {
    run_until(h, "the prompt", 60, |h| prompt(&h.state().model).is_some());
    let id = prompt(&h.state().model).unwrap();
    let counted = (h.state().model.screens().last())
        .and_then(|s| s.affordances.iter().find(|a| a.id == id))
        .is_some_and(|a| a.args.as_ref().is_some_and(|s| s.text.is_none()));
    let args = match counted {
        true => InvokeArgs {
            count: Some(text.parse().expect("a count")),
            ..Default::default()
        },
        false => InvokeArgs {
            text: Some(text.into()),
            ..Default::default()
        },
    };
    run_until(h, text, 60, |h| !h.state().model.busy());
    h.state_mut()
        .model
        .invoke_affordance(&id, args)
        .unwrap_or_else(|e| panic!("{id} with {text}: {e:?}"));
    run_until(h, text, 60, |h| !h.state().model.busy());
    h.run_steps(3);
}

/// Closes the pop-up on top through its `closer`, without waiting for the engine; nothing when none is open.
pub fn close_popup(h: &mut H) {
    if let Some(id) = closer(&h.state().model).filter(|_| in_screen(&h.state().model)) {
        let _ = h
            .state_mut()
            .model
            .invoke_affordance(&id, InvokeArgs::default());
    }
}
