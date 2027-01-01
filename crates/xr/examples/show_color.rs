//! Shows an even color in the headset for a few seconds and prints what the hands do, to check the
//! VR connection without the app

#[cfg(windows)]
fn main() -> Result<(), String> {
    use std::time::{Duration, Instant};

    use texturecraft_render::wgpu;
    use texturecraft_xr::{VrSession, VrStep};

    const SHOWN_FOR: Duration = Duration::from_secs(8);

    let mut vr = VrSession::start()?;
    println!("started on {:?}", vr.device().adapter_info().name);

    let started = Instant::now();
    let mut last = None;
    let mut last_grips = [None; 2];
    while started.elapsed() < SHOWN_FOR {
        let step = vr.step(|device, queue, wearer, pictures| {
            if last != Some(VrStep::Drawn) {
                println!("{wearer:?}");
            }
            let grips = wearer.hands.map(|hand| hand.map(|hand| hand.gripping));
            if last_grips != grips {
                println!("{:?}: gripping {grips:?}", started.elapsed());
                last_grips = grips;
            }
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            for view in pictures {
                let ops = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.1, b: 0.3, a: 1.0 }), store: wgpu::StoreOp::Store };
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops })],
                    ..Default::default()
                });
            }
            queue.submit([encoder.finish()]);
        })?;
        if last != Some(step) {
            println!("{:?}: {step:?}", started.elapsed());
            last = Some(step);
        }
        match step {
            VrStep::Drawn => {}
            VrStep::Waiting => std::thread::sleep(Duration::from_millis(20)),
            VrStep::Ended => break,
        }
    }
    println!("{:?}", vr.times());
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("VR is only available on Windows");
}
