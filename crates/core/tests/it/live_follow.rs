//! Needs a real engine build: `BN_ENGINE=... cargo test -p bn-client-core --test it live_follow:: -- --ignored --nocapture`
//! Walks ten steps each way on the tutorial map and prints where the player is in the view.
use crate::common::dismiss_popups;
use crate::common::wait_long as wait_for;
use bn_client_core::transport::StdioTransport;
use bn_client_core::{EngineModel, GameModel, Pos};
use std::time::Duration;

#[test]
#[ignore = "requires BN_ENGINE"]
fn live_player_stays_centred_while_walking() {
    let engine = std::env::var_os("BN_ENGINE").expect("set BN_ENGINE");
    let transport = StdioTransport::spawn_fresh(engine.as_ref()).expect("engine starts");
    let mut model = EngineModel::new(Box::new(transport));
    wait_for(&mut model, "the main menu", |m| m.live());
    crate::common::start_tutorial(&mut model);
    model.set_viewport(Pos { x: 41, y: 26 });
    wait_for(&mut model, "the map", |m| m.size().x > 0);
    wait_for(&mut model, "idle", |m| !m.busy());
    for _ in 0..40 {
        model.poll();
        std::thread::sleep(Duration::from_millis(50));
    }
    dismiss_popups(&mut model);
    for (name, dx, dy) in [("E", 1, 0), ("W", -1, 0), ("S", 0, 1), ("N", 0, -1)] {
        for n in 0..10 {
            dismiss_popups(&mut model);
            let sent = crate::common::step(&mut model, dx, dy);
            wait_for(&mut model, "step", |m| !m.busy());
            model.poll();
            let (size, me) = (model.size(), model.player());
            assert!(sent, "{name}{n}");
            assert_eq!(
                me,
                Pos {
                    x: size.x / 2,
                    y: size.y / 2
                },
                "{name}{n}"
            );
        }
    }
}
