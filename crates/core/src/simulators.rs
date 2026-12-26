//! Xcode simulator devices, via `xcrun simctl`.
//!
//! Each simulator is a full OS data volume, several GB once booted. Xcode
//! never removes them. One whose OS runtime is not installed cannot boot,
//! but that is not the same as dead: put the runtime back and it starts
//! again with its apps and data. Deciding which of those are worth keeping
//! is `junk`'s job; this module only reports what is there.

use crate::fsx::{self, Ctx};
use crate::{Failure, Outcome};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimDevice {
    pub udid: String,
    pub name: String,
    /// "iOS 26.4"
    pub runtime: String,
    pub state: String,
    /// False when the runtime it was created for is not installed right now.
    pub available: bool,
    pub size: u64,
    /// Unix seconds; `None` if it was never booted.
    pub last_used: Option<i64>,
    pub path: String,
}

/// `None` when Xcode's command-line tools are not installed.
pub fn list(ctx: &Ctx) -> Option<Vec<SimDevice>> {
    let out = Command::new("/usr/bin/xcrun").args(["simctl", "list", "devices", "-j"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(parse(&out.stdout, ctx))
}

fn parse(json: &[u8], ctx: &Ctx) -> Vec<SimDevice> {
    let Ok(root) = serde_json::from_slice::<Value>(json) else {
        return Vec::new();
    };
    let Some(runtimes) = root.get("devices").and_then(Value::as_object) else {
        return Vec::new();
    };

    let mut devices = Vec::new();
    for (runtime_id, list) in runtimes {
        let runtime = pretty_runtime(runtime_id);
        for dev in list.as_array().into_iter().flatten() {
            let text = |key: &str| dev.get(key).and_then(Value::as_str).unwrap_or_default();
            let udid = text("udid");
            if !is_udid(udid) {
                continue;
            }
            // dataPath is `<Devices>/<udid>/data`; the device is its parent.
            let device_dir = Path::new(text("dataPath")).parent().map(Path::to_path_buf);
            let size = match dev.get("dataPathSize").and_then(Value::as_u64) {
                Some(size) => size,
                None => device_dir.as_deref().map_or(0, |d| fsx::dir_size(d, ctx)),
            };
            devices.push(SimDevice {
                udid: udid.to_string(),
                name: text("name").to_string(),
                runtime: runtime.clone(),
                state: text("state").to_string(),
                available: dev.get("isAvailable").and_then(Value::as_bool).unwrap_or(true),
                size,
                last_used: parse_iso8601(text("lastUsedAt")),
                path: device_dir.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
            });
        }
    }
    devices.sort_by_key(|d| std::cmp::Reverse(d.size));
    devices
}

/// Delete simulators through CoreSimulator so its device database stays
/// consistent. `tick` is called after each device with (done, total).
pub fn delete(devices: &[SimDevice], tick: &(dyn Fn(usize, usize) + Sync)) -> Outcome {
    let mut outcome = Outcome::default();
    for (i, dev) in devices.iter().enumerate() {
        match delete_one(dev) {
            Ok(()) => {
                outcome.freed += dev.size;
                outcome.done += 1;
            }
            Err(error) => outcome.failures.push(Failure {
                label: format!("{} ({})", dev.name, dev.runtime),
                path: dev.path.clone(),
                error,
            }),
        }
        tick(i + 1, devices.len());
    }
    outcome
}

fn delete_one(dev: &SimDevice) -> Result<(), String> {
    if !is_udid(&dev.udid) {
        return Err("not a simulator identifier".into());
    }
    if dev.state == "Booted" {
        let _ = Command::new("/usr/bin/xcrun").args(["simctl", "shutdown", &dev.udid]).output();
    }
    let out =
        Command::new("/usr/bin/xcrun").args(["simctl", "delete", &dev.udid]).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn is_udid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-26-4` → `iOS 26.4`
fn pretty_runtime(id: &str) -> String {
    let tail = id.rsplit('.').next().unwrap_or(id);
    match tail.split_once('-') {
        Some((os, version)) => format!("{os} {}", version.replace('-', ".")),
        None => tail.to_string(),
    }
}

/// `2026-12-06T04:55:45Z` → Unix seconds.
pub(crate) fn parse_iso8601(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| s.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);

    // Days since 1970-01-01 for a proleptic Gregorian date.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3_600 + mm * 60 + ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "devices": {
        "com.apple.CoreSimulator.SimRuntime.iOS-26-4": [
          {
            "availabilityError": "runtime profile not found",
            "dataPath": "/Users/someone/Library/Developer/CoreSimulator/Devices/2D751361-41CC-4895-951E-E81F363DC630/data",
            "dataPathSize": 4661379072,
            "udid": "2D751361-41CC-4895-951E-E81F363DC630",
            "lastUsedAt": "2026-12-06T04:55:45Z",
            "isAvailable": false,
            "state": "Shutdown",
            "name": "iPhone 17 Pro"
          }
        ],
        "com.apple.CoreSimulator.SimRuntime.watchOS-27-0": [
          {
            "dataPath": "/Users/someone/Library/Developer/CoreSimulator/Devices/94AF7C78-39AE-47DA-B4EE-F63774759533/data",
            "dataPathSize": 1200,
            "udid": "94AF7C78-39AE-47DA-B4EE-F63774759533",
            "isAvailable": true,
            "state": "Booted",
            "name": "Apple Watch"
          },
          { "udid": "$(rm -rf ~)", "name": "hostile" }
        ]
      }
    }"#;

    #[test]
    fn parses_simctl_output() {
        let devices = parse(SAMPLE.as_bytes(), &Ctx::new());
        assert_eq!(devices.len(), 2, "the malformed udid must be dropped");

        let phone = &devices[0];
        assert_eq!(phone.name, "iPhone 17 Pro");
        assert_eq!(phone.runtime, "iOS 26.4");
        assert!(!phone.available);
        assert_eq!(phone.size, 4_661_379_072);
        assert!(phone.path.ends_with("2D751361-41CC-4895-951E-E81F363DC630"));
        assert_eq!(phone.last_used, Some(1_796_532_945));

        let watch = &devices[1];
        assert_eq!(watch.runtime, "watchOS 27.0");
        assert!(watch.available);
        assert_eq!(watch.last_used, None);
    }

    #[test]
    fn iso8601_epoch_reference_points() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_iso8601("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(parse_iso8601("nonsense"), None);
    }

    #[test]
    fn only_real_udids_reach_the_command_line() {
        assert!(is_udid("2D751361-41CC-4895-951E-E81F363DC630"));
        assert!(!is_udid("unavailable"));
        assert!(!is_udid("2D751361-41CC-4895-951E-E81F363DC63; rm"));
    }
}
