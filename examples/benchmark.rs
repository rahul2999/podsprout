//! Reproducible process-start and synthetic-library timing; no real device access.
#[path = "../tests/common/mod.rs"]
mod common;
use std::{path::PathBuf, process::Command, time::Instant};
fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}
fn measure(mut cmd: impl FnMut() -> Command) -> f64 {
    for _ in 0..3 {
        assert!(cmd().output().unwrap().status.success());
    }
    let mut samples = vec![];
    for _ in 0..40 {
        let now = Instant::now();
        assert!(cmd().output().unwrap().status.success());
        samples.push(now.elapsed().as_secs_f64() * 1000.0);
    }
    median(samples)
}
fn main() {
    let binary = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/release/podsprout".into()),
    );
    let d = common::Device::new();
    std::fs::write(d.root.join(podsprout::db::DB), common::seeded_database(128)).unwrap();
    let startup = measure(|| {
        let mut c = Command::new(&binary);
        c.arg("--version");
        c
    });
    let status = measure(|| {
        let mut c = Command::new(&binary);
        c.arg("--device")
            .arg(&d.root)
            .args(["--guid", common::GUID, "--json", "status"])
            .arg("--state")
            .arg(&d.ctx.state);
        c
    });
    println!("{}",serde_json::to_string_pretty(&serde_json::json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"binary_bytes":binary.metadata().unwrap().len(),"samples":40,"warmups":3,"version_median_ms":startup,"status_128_tracks_median_ms":status,"notes":"Warm filesystem cache; includes process launch. Synthetic library only; no USB copy, conversion or network."})).unwrap());
}
