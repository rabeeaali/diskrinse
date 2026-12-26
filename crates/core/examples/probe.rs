//! Read-only look at this Mac through the core. Deletes nothing.
//!
//!   cargo run --release -p diskrinse-core --example probe

use diskrinse_core::fsx::{self, Ctx};
use diskrinse_core::{apps, junk, macos, simulators};
use std::path::Path;
use std::time::Instant;

fn gb(bytes: u64) -> String {
    format!("{:>8.2} GB", bytes as f64 / 1e9)
}

fn main() {
    let home = fsx::home();

    let volume = macos::volume(Path::new("/System/Volumes/Data")).expect("volume");
    println!(
        "{}: {} total, {} free, {} purgeable",
        volume.name,
        gb(volume.total).trim(),
        gb(volume.free).trim(),
        gb(volume.purgeable).trim()
    );
    println!("full disk access: {}", macos::full_disk_access(&home));

    let started = Instant::now();
    let ctx = Ctx::new();
    let report = junk::scan(&home, &ctx, true, &|_| {});
    println!("\njunk scan: {:.1}s", started.elapsed().as_secs_f32());
    for target in &report.targets {
        println!(
            "  {} {:<10} {:<28} {:>3} items{}",
            gb(target.size),
            target.group,
            target.title,
            target.items.len(),
            if target.locked { "  (locked)" } else { "" }
        );
    }
    println!("  {} reclaimable in total", gb(report.total));

    if let Some(devices) = simulators::list(&ctx) {
        let dead = devices.iter().filter(|d| !d.available).count();
        println!(
            "\nsimulators: {} devices, {} ({} cannot boot)",
            devices.len(),
            gb(devices.iter().map(|d| d.size).sum()).trim(),
            dead
        );
    }

    let started = Instant::now();
    let installed = apps::list(&home, &ctx);
    println!("\napps: {} in {:.1}s", installed.len(), started.elapsed().as_secs_f32());
    for app in installed.iter().take(5) {
        let icon = macos::icon_png(Path::new(&app.path), 64).map_or(0, |png| png.len());
        println!(
            "  {} {:<28} {:<34} icon {icon} B, last used {:?}, running {}",
            gb(app.size),
            app.name,
            app.bundle_id,
            app.last_used,
            app.running
        );
    }
}
