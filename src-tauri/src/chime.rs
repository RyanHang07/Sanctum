//! Sound cues on a Mac (Slice 8, 2026-12-07). WKWebView won't start Web Audio until a window has
//! been clicked, so the window renders a cue offline into a WAV and the app plays it through
//! macOS's own player (`afplay`). Windows keeps playing cues in the window, and this does nothing.

use std::path::{Path, PathBuf};

/// A cue is a few seconds of 16-bit stereo; anything far past that isn't one.
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// The WAV the window sent, or why it isn't one. Only a RIFF/WAVE file of a sane size is played.
pub fn decode(b64: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    if b64.len() > MAX_BYTES / 3 * 4 + 4 {
        return Err("That sound is too long.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| "That isn't a sound.".to_string())?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("That isn't a sound.".into());
    }
    Ok(bytes)
}

/// Where one cue is written while it plays: its own file, so two cues at once don't share one.
pub fn cue_path(dir: &Path, n: u64) -> PathBuf {
    dir.join(format!("cue-{}-{n}.wav", std::process::id()))
}

/// Writes the cue to `dir`, plays it with `player` and removes the file when it's done.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn play_file(player: &str, dir: &Path, wav: &[u8]) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = cue_path(dir, N.fetch_add(1, Ordering::Relaxed));
    std::fs::write(&path, wav).map_err(|e| e.to_string())?;
    match std::process::Command::new(player).arg(&path).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
                let _ = std::fs::remove_file(&path);
            });
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e.to_string())
        }
    }
}

/// Plays a rendered cue through macOS. Off a Mac it does nothing: cues play in the window.
#[tauri::command(async)]
pub fn play_sound(app: tauri::AppHandle, wav: String) -> Result<(), String> {
    let bytes = decode(&wav)?;
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("cues");
        return play_file("/usr/bin/afplay", &dir, &bytes);
    }
    #[allow(unreachable_code)]
    {
        let _ = (app, bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn wav(len: usize) -> Vec<u8> {
        let mut b = vec![0u8; len.max(44)];
        b[0..4].copy_from_slice(b"RIFF");
        b[8..12].copy_from_slice(b"WAVE");
        b
    }
    fn b64(b: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(b)
    }

    #[test]
    fn only_a_wav_is_played() {
        assert_eq!(decode(&b64(&wav(100))).unwrap().len(), 100);
        assert!(decode("not base64!").is_err());
        assert!(decode(&b64(b"RIFF")).is_err(), "too short for a header");
        let mut exe = wav(100);
        exe[0..2].copy_from_slice(b"MZ");
        assert!(decode(&b64(&exe)).is_err());
    }

    #[test]
    fn a_sound_past_a_few_seconds_is_refused_before_decoding() {
        assert!(decode(&b64(&wav(MAX_BYTES))).is_ok());
        assert!(decode(&b64(&wav(MAX_BYTES + 3))).is_err());
    }

    #[test]
    fn each_cue_gets_its_own_file() {
        let dir = Path::new("cues");
        assert_ne!(cue_path(dir, 1), cue_path(dir, 2));
        assert!(cue_path(dir, 1).starts_with(dir));
    }

    #[test]
    fn a_missing_player_leaves_no_file_behind() {
        let dir = std::env::temp_dir().join(format!("sanctum-chime-test-{}", std::process::id()));
        assert!(play_file("definitely-not-a-player-sanctum", &dir, &wav(64)).is_err());
        assert_eq!(std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
