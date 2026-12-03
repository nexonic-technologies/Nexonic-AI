//! Downloads the on-device model on computers whose installer does not
//! include it (Windows and Linux; development builds on the Mac).
//!
//! The model comes from its published source and is accepted only if its
//! size and SHA-256 match the values pinned in `nexonic-model-router`. It is
//! written next to the app's data as a `.part` file and renamed when
//! verified, so an interrupted download never leaves a broken model.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nexonic_model_router::BUNDLED_MODEL;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::brain::{self, BrainState, BrainStatus};
use crate::AppState;

/// Only one model download at a time.
#[derive(Default)]
pub struct DownloadFlag(AtomicBool);

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelProgress {
    /// "downloading", "verifying" or "ready".
    pub stage: &'static str,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Lower-case hex SHA-256 of a file on disk.
pub fn file_sha256(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("could not read the model: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// True when `path` is the exact pinned model (size and checksum).
pub fn is_verified(path: &Path, bytes: u64, sha256: &str) -> bool {
    fs::metadata(path)
        .map(|m| m.len() == bytes)
        .unwrap_or(false)
        && file_sha256(path).map(|h| h == sha256).unwrap_or(false)
}

fn download(app: &AppHandle, on_event: &Channel<ModelProgress>) -> Result<(), String> {
    let total = BUNDLED_MODEL.bytes;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("models");
    fs::create_dir_all(&dir).map_err(|e| format!("could not create the models folder: {e}"))?;
    let dest = dir.join(BUNDLED_MODEL.file);
    if dest.is_file() {
        // Keep a good copy; replace a damaged or partial one.
        if is_verified(&dest, total, BUNDLED_MODEL.sha256) {
            return Ok(());
        }
        fs::remove_file(&dest).map_err(|e| format!("could not replace the damaged model: {e}"))?;
    }
    let part = dir.join(format!("{}.part", BUNDLED_MODEL.file));
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(4 * 60 * 60))
        .build()
        .map_err(|e| format!("could not start the download: {e}"))?;
    let mut resp = client
        .get(BUNDLED_MODEL.source)
        .send()
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download failed: HTTP {}", resp.status()));
    }
    let mut file = File::create(&part).map_err(|e| format!("could not save the model: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let (mut done, mut last) = (0u64, 0u64);
    loop {
        let n = resp
            .read(&mut buf)
            .map_err(|e| format!("download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("could not save the model (disk full?): {e}"))?;
        hasher.update(&buf[..n]);
        done += n as u64;
        if done - last >= 8 << 20 {
            last = done;
            let _ = on_event.send(ModelProgress {
                stage: "downloading",
                done_bytes: done,
                total_bytes: total,
            });
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    let _ = on_event.send(ModelProgress {
        stage: "verifying",
        done_bytes: done,
        total_bytes: total,
    });
    let sum = hex(&hasher.finalize());
    if done != total || sum != BUNDLED_MODEL.sha256 {
        let _ = fs::remove_file(&part);
        return Err(
            "The downloaded model did not match its published checksum, so it was discarded. Please try again."
                .into(),
        );
    }
    fs::rename(&part, &dest).map_err(|e| format!("could not finish saving the model: {e}"))?;
    let _ = on_event.send(ModelProgress {
        stage: "ready",
        done_bytes: total,
        total_bytes: total,
    });
    Ok(())
}

/// Downloads and verifies the on-device model, then reports the new brain status.
#[tauri::command]
pub async fn brain_download_local(
    app: AppHandle,
    on_event: Channel<ModelProgress>,
) -> Result<BrainStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let flag = app.state::<DownloadFlag>();
        if flag
            .0
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("The on-device model is already downloading.".into());
        }
        let result = download(&app, &on_event);
        flag.0.store(false, Ordering::SeqCst);
        result?;
        let brain = app.state::<BrainState>();
        let state = app.state::<AppState>();
        brain::reload_local(&brain);
        brain::activate_if_unready(&app, &state, &brain, "local");
        Ok(brain::status(&app, &state, &brain))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_size_and_checksum() {
        let dir = std::env::temp_dir().join(format!("nx-model-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("m.gguf");
        fs::write(&p, b"abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(file_sha256(&p).unwrap(), abc);
        assert!(is_verified(&p, 3, abc));
        assert!(!is_verified(&p, 4, abc));
        assert!(!is_verified(&p, 3, &"0".repeat(64)));
        let _ = fs::remove_dir_all(&dir);
    }
}
