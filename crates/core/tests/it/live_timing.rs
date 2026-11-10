//! Needs a real engine build: `BN_ENGINE=/path/to/cataclysm-bn-tiles cargo test -p bn-client-core --test it live_timing:: -- --ignored --nocapture`
//! Times starting the tutorial and loading its save, and what the loading screen showed each time.
use crate::common::{choose_label, dismiss_popups};
use bn_client_core::transport::StdioTransport;
use bn_client_core::watchdog::Watchdog;
use bn_client_core::{EngineModel, GameModel};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Phase {
    loading_for: Duration,
    steps: usize,
}

/// Every `bn.loading` step seen, whichever wait was running when it arrived.
static STEPS: AtomicUsize = AtomicUsize::new(0);
static LOADING_MS: AtomicU64 = AtomicU64::new(0);

fn take_loading() -> (usize, Duration) {
    let steps = STEPS.swap(0, Ordering::Relaxed);
    let ms = LOADING_MS.swap(0, Ordering::Relaxed);
    (steps, Duration::from_millis(ms))
}

fn wait_for(
    model: &mut EngineModel,
    what: &str,
    mut done: impl FnMut(&EngineModel) -> bool,
) -> Phase {
    let mut watchdog = Watchdog::new(Duration::from_secs(400), Duration::from_secs(1500));
    let mut phase = Phase::default();
    let mut loading_since = None::<Instant>;
    while !done(model) {
        assert!(
            !watchdog.expired(model.received()),
            "timed out waiting for {what}: {:?}",
            model.screens().last()
        );
        model.poll();
        // The tutorial save raises a harmless debug message while loading; acknowledge it.
        crate::common::close_debug_message(model);
        match (model.loading(), loading_since) {
            (Some(l), None) => {
                loading_since = Some(Instant::now());
                phase.steps = l.entries.len();
                STEPS.fetch_add(1, Ordering::Relaxed);
            }
            (Some(l), Some(_)) => {
                phase.steps = phase.steps.max(l.entries.len());
                STEPS.fetch_add(1, Ordering::Relaxed);
            }
            (None, Some(since)) => {
                phase.loading_for += since.elapsed();
                LOADING_MS.fetch_add(since.elapsed().as_millis() as u64, Ordering::Relaxed);
                loading_since = None;
            }
            (None, None) => {}
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    phase
}

#[test]
#[ignore = "requires BN_ENGINE"]
fn live_timing_of_starting_the_tutorial_and_loading_its_save() {
    let engine = std::env::var_os("BN_ENGINE").expect("set BN_ENGINE");
    let transport = StdioTransport::spawn_fresh(engine.as_ref()).expect("engine starts");
    let mut model = EngineModel::new(Box::new(transport));
    wait_for(&mut model, "the main menu", |m| m.live());

    crate::common::main_menu_tab(&mut model, "new_game");
    take_loading();
    let started = Instant::now();
    crate::common::submit_main_menu(&mut model, "menu:entry", "new_game:tutorial");
    let new_game = wait_for(&mut model, "the tutorial map", |m| m.size().x > 0);
    let new_game_total = started.elapsed();
    let (new_game_steps, new_game_loading) = take_loading();
    assert!(
        new_game_steps > 0,
        "the engine's loading screen reached the client on new game"
    );
    wait_for(&mut model, "idle", |m| !m.busy());
    dismiss_popups(&mut model);

    assert!(model.press("S"), "Save and Quit is bound");
    wait_for(&mut model, "idle", |m| !m.busy());
    // The tutorial warns that its save is odd, then asks.
    for _ in 0..4 {
        if crate::common::row_labelled(&model, "Yes").is_some() {
            break;
        }
        dismiss_one(&mut model);
    }
    choose_label(&mut model, "Yes");
    wait_for(&mut model, "the main menu again", |m| {
        !crate::common::main_menu_tabs(m).is_empty()
    });

    crate::common::main_menu_tab(&mut model, "load");
    let world = wait_for(&mut model, "the world entry", |m| {
        crate::common::main_menu_entries(m)
            .iter()
            .any(|id| id.starts_with("load:"))
    });
    let _ = world;
    let entry = crate::common::main_menu_entries(&model)
        .into_iter()
        .find(|id| id.starts_with("load:"))
        .unwrap();
    take_loading();
    let started = Instant::now();
    crate::common::main_menu_entry(&mut model, &entry);
    // The world's only character is the first row of the list that follows.
    wait_for(&mut model, "the character list", |m| {
        !crate::common::top_rows(m).is_empty()
    });
    let (list, character) = crate::common::top_rows(&model).remove(0);
    wait_for(&mut model, "idle", |m| !m.busy());
    let args = bn_client_core::protocol::InvokeArgs {
        row: Some(character.id),
        ..Default::default()
    };
    model
        .invoke_affordance(&format!("bn:choose:{list}"), args)
        .unwrap();
    // A debug message about the tutorial save may ask to continue first.
    let load = wait_for(&mut model, "the loaded map", |m| {
        m.size().x > 0 && crate::common::main_menu_tabs(m).is_empty()
    });
    let load_total = started.elapsed();
    let (load_steps, load_loading) = take_loading();
    assert!(
        load_steps > 0,
        "the engine's loading screen reached the client on load"
    );
    let _ = (new_game, load);
    println!(
        "TIMING new game: {new_game_total:?} (loading screen {new_game_loading:?}, {new_game_steps} polls); load: {load_total:?} (loading screen {load_loading:?}, {load_steps} polls)"
    );
}

fn dismiss_one(model: &mut EngineModel) {
    if let Some(id) = crate::common::way_out(model) {
        let _ = model.invoke_affordance(&id, Default::default());
        wait_for(model, "popup closing", |m| !m.busy());
    }
}
