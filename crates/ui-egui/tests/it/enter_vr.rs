//! Enter VR can be chosen only with a project open and a headset ready

use std::time::{Duration, Instant};

use egui_kittest::Harness;
use texturecraft_ui_egui::TextureCraftApp;
use texturecraft_ui_egui::headset_watch::HeadsetWatch;
use texturecraft_ui_egui::menus::{ENTER_VR, enabled, invoke};
use texturecraft_xr::{Headset, HeadsetStatus};

const LOOK_TIMEOUT: Duration = Duration::from_secs(10);

fn ready() -> HeadsetStatus {
    HeadsetStatus::Ready(Headset { name: "Test headset".into(), runtime: "Test runtime".into() })
}

fn no_headset() -> HeadsetStatus {
    HeadsetStatus::NoHeadset
}

fn broken() -> HeadsetStatus {
    panic!("the runtime crashed the search")
}

/// An app whose watcher finished its first look with `look`
fn app(look: fn() -> HeadsetStatus) -> Harness<'static, TextureCraftApp> {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    harness.state_mut().headset = Some(HeadsetWatch::new(look));

    let start = Instant::now();
    while harness.state().headset.as_ref().unwrap().status() == &HeadsetStatus::NoRuntime {
        assert!(start.elapsed() < LOOK_TIMEOUT, "the first look finishes");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness
}

#[test]
fn a_ready_headset_enables_it_for_an_open_project() {
    let mut harness = app(ready);
    assert!(enabled(harness.state(), ENTER_VR));

    let ctx = harness.ctx.clone();
    invoke(harness.state_mut(), &ctx, "file.close");
    harness.step();

    assert!(!harness.state().session.project_open);
    assert!(!enabled(harness.state(), ENTER_VR), "nothing to show without a project");
}

#[test]
fn it_stays_greyed_without_a_ready_headset() {
    assert!(!enabled(app(no_headset).state(), ENTER_VR));

    let harness = app(broken);
    assert!(matches!(harness.state().headset.as_ref().unwrap().status(), HeadsetStatus::Failed(_)), "a crashed look is reported, not waited for");
    assert!(!enabled(harness.state(), ENTER_VR));
}
