//! Shows a project in the VR headset for some seconds and reports how well the pictures kept up:
//! `cargo run -p texturecraft-ui-egui --example show_in_headset -- project.tcraft 20 left-eye.png`

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    use texturecraft_ui_egui::vr::VrView;

    const PICTURE_TIMEOUT: Duration = Duration::from_secs(60);

    let mut arguments = std::env::args().skip(1);
    let project = arguments.next().ok_or("name a project file")?;
    let seconds: u64 = arguments.next().ok_or("give a number of seconds")?.parse()?;
    let output = arguments.next();

    let mut session = texturecraft_engine::file_cmds::open_path(&project)?;
    let started = Instant::now();
    let view = VrView::start(&mut session, || {})?;
    println!("project handed to the headset after {:?}", started.elapsed());
    let (width, height, pixels) = match view.picture().recv_timeout(PICTURE_TIMEOUT) {
        Ok(picture) => picture,
        Err(_) => return Err(view.stop().err().unwrap_or_else(|| "the project was not ready in time".into()).into()),
    };
    println!("first finished picture after {:?}: {width} x {height} per eye", started.elapsed());
    if let Some(output) = output {
        image::save_buffer(&output, &pixels, width, height, image::ExtendedColorType::Rgba8)?;
    }

    std::thread::sleep(Duration::from_secs(seconds));
    let times = view.stop()?;
    println!("{times:?}");
    println!("average drawing time {:?}, {} of {} refreshes missed", times.average(), times.missed, times.frames + times.missed);
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("VR is only available on Windows");
}
