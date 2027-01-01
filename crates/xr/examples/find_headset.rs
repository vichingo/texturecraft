//! Prints whether a VR headset is ready: `cargo run -p texturecraft-xr --example find_headset`

use std::time::Instant;

fn main() {
    let start = Instant::now();
    let status = texturecraft_xr::find_headset();
    println!("{status:?} ({:.0} ms)", start.elapsed().as_secs_f64() * 1000.0);
}
