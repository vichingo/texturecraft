//! Shows a project in the VR headset for some seconds and reports how well the pictures kept up:
//! `cargo run -p texturecraft-ui-egui --example show_in_headset -- project.tcraft 20 left-eye.png`
//!
//! A brush radius at the end, as a fraction of the model's diagonal, also paints strokes on the
//! selected layer all the time and reports how long they take. It does not save them.

#[cfg(windows)]
mod scripted_strokes;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    use scripted_strokes::{HAND_MOVEMENT, ScriptedStrokes, Timing};
    use texturecraft_ui_egui::vr::VrView;
    use texturecraft_ui_egui::vr_settings::VrSettings;

    const PICTURE_TIMEOUT: Duration = Duration::from_secs(60);
    const UPDATE_PAUSE: Duration = Duration::from_millis(5);

    let mut arguments = std::env::args().skip(1);
    let project = arguments.next().ok_or("name a project file")?;
    let seconds: u64 = arguments.next().ok_or("give a number of seconds")?.parse()?;
    let output = arguments.next();
    let brush_size: Option<f32> = arguments.next().map(|size| size.parse()).transpose()?;

    let mut session = texturecraft_engine::file_cmds::open_path(&project)?;
    let started = Instant::now();
    let mut view = VrView::start(&mut session, VrSettings::default(), [0.0; 3], || {})?;
    println!("project handed to the headset after {:?}", started.elapsed());
    let (width, height, pixels) = match view.picture().recv_timeout(PICTURE_TIMEOUT) {
        Ok(picture) => picture,
        Err(_) => return Err(view.stop(&mut session).err().unwrap_or_else(|| "the project was not ready in time".into()).into()),
    };
    println!("first finished picture after {:?}: {width} x {height} per eye", started.elapsed());
    if let Some(output) = output {
        image::save_buffer(&output, &pixels, width, height, image::ExtendedColorType::Rgba8)?;
    }

    let mut strokes = brush_size.map(|size| ScriptedStrokes::new(&mut session, size));
    let mut sending = Timing::default();
    let shown = Instant::now();
    while shown.elapsed() < Duration::from_secs(seconds) {
        let pause = match &mut strokes {
            Some(strokes) => {
                let moved = Instant::now();
                strokes.step(&mut session)?;
                sending.measure(|| view.update(&mut session));
                HAND_MOVEMENT.saturating_sub(moved.elapsed())
            }
            None => {
                view.update(&mut session);
                UPDATE_PAUSE
            }
        };
        std::thread::sleep(pause);
    }
    if let Some(strokes) = strokes {
        strokes.report();
        sending.report("send to the headset");
    }
    let times = view.stop(&mut session)?;
    println!("{times:?}");
    println!("average drawing time {:?}, {} of {} refreshes missed", times.average(), times.missed, times.frames + times.missed);
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("VR is only available on Windows");
}
