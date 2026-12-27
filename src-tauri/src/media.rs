use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const COMMAND_PLAY: &str = "0";
const COMMAND_PAUSE: &str = "1";
const ADAPTER_TIMEOUT: Duration = Duration::from_secs(3);
const POLL_INTERVAL: Duration = Duration::from_millis(5);
const SCRIPT: &str = "mediaremote-adapter.pl";
const FRAMEWORK: &str = "MediaRemoteAdapter.framework";

#[derive(Default)]
struct MediaState {
    active_generation: Option<u64>,
    paused: bool,
}

impl MediaState {
    fn begin(&mut self, generation: u64) {
        self.active_generation = Some(generation);
    }

    fn still_active(&self, generation: u64) -> bool {
        self.active_generation == Some(generation)
    }

    /// Records that a pause command completed. Returns `true` if the recording
    /// already ended while pausing and playback should be restored immediately.
    fn finish_pause(&mut self) -> bool {
        if self.active_generation.is_some() {
            self.paused = true;
            false
        } else {
            self.paused = false;
            true
        }
    }

    fn end(&mut self) -> bool {
        self.active_generation = None;
        std::mem::replace(&mut self.paused, false)
    }
}

#[derive(Default)]
pub struct Media {
    adapter_dir: Option<PathBuf>,
    state: Arc<Mutex<MediaState>>,
}

impl Media {
    pub fn new(resource_dir: Option<PathBuf>) -> Media {
        let adapter_dir = resource_dir
            .map(|dir| dir.join("mediaremote-adapter"))
            .filter(|dir| dir.join(SCRIPT).exists() && dir.join(FRAMEWORK).exists());
        Media { adapter_dir, state: Arc::new(Mutex::new(MediaState::default())) }
    }
}

pub fn pause(media: &Media, generation: u64) {
    let Some(dir) = media.adapter_dir.clone() else {
        return;
    };
    media.state.lock().unwrap().begin(generation);
    let state = Arc::clone(&media.state);
    std::thread::spawn(move || pause_worker(&dir, &state, generation));
}

fn pause_worker(dir: &Path, state: &Mutex<MediaState>, generation: u64) {
    let playing = run_adapter(dir, &["get", "--no-artwork"])
        .as_deref()
        .is_some_and(reports_playing);
    if !playing {
        return;
    }
    if !state.lock().unwrap().still_active(generation) {
        return;
    }
    run_adapter(dir, &["send", COMMAND_PAUSE]);
    let should_undo = state.lock().unwrap().finish_pause();
    if should_undo {
        run_adapter(dir, &["send", COMMAND_PLAY]);
    }
}

pub fn resume(media: &Media) {
    let should_resume = media.state.lock().unwrap().end();
    if !should_resume {
        return;
    }
    if let Some(dir) = media.adapter_dir.clone() {
        std::thread::spawn(move || run_adapter(&dir, &["send", COMMAND_PLAY]));
    }
}

fn reports_playing(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|info| info.get("playing")?.as_bool())
        .unwrap_or(false)
}

fn run_adapter(dir: &Path, arguments: &[&str]) -> Option<String> {
    let mut child = Command::new("/usr/bin/perl")
        .arg(dir.join(SCRIPT))
        .arg(dir.join(FRAMEWORK))
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < ADAPTER_TIMEOUT => {
                std::thread::sleep(POLL_INTERVAL);
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_playing_flag_from_adapter_output() {
        assert!(reports_playing(r#"{"playing":true,"title":"Song"}"#));
        assert!(!reports_playing(r#"{"playing":false}"#));
        assert!(!reports_playing("null"));
        assert!(!reports_playing(""));
    }

    #[test]
    fn without_an_adapter_nothing_is_paused_or_resumed() {
        let media = Media::new(None);
        pause(&media, 1);
        resume(&media);
    }

    #[test]
    fn pause_and_resume_track_recording_lifecycle() {
        let mut state = MediaState::default();
        state.begin(1);
        assert!(state.still_active(1));
        assert!(!state.finish_pause());
        assert!(state.end());
        assert!(!state.end());
    }

    #[test]
    fn ending_while_pause_is_in_flight_triggers_undo() {
        let mut state = MediaState::default();
        state.begin(1);
        assert!(!state.end());
        assert!(!state.still_active(1));
        assert!(state.finish_pause());
    }

    #[test]
    fn restarting_while_pause_is_in_flight_keeps_media_paused_for_new_session() {
        let mut state = MediaState::default();
        state.begin(1);
        assert!(!state.end());
        state.begin(2);
        assert!(!state.still_active(1));
        assert!(!state.finish_pause());
        assert!(state.end());
    }
}
