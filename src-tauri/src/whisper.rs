use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

const THREADS: i32 = 4;

struct Loaded {
    path: PathBuf,
    state: WhisperState,
    _context: WhisperContext,
    last_used: Instant,
}

#[derive(Default)]
pub struct LocalWhisper {
    loaded: Mutex<Option<Loaded>>,
}

impl LocalWhisper {
    #[cfg(test)]
    pub fn is_loaded(&self) -> bool {
        self.loaded.lock().unwrap().is_some()
    }

    pub fn load(&self, model: &Path) -> Result<(), String> {
        self.with_state(model, |_| ())
    }

    pub fn transcribe(
        &self,
        wav: &Path,
        model: &Path,
        language: &str,
        prompt: Option<&str>,
    ) -> Result<String, String> {
        let samples = read_samples(wav)?;
        if samples.is_empty() {
            return Ok(String::new());
        }
        self.with_state(model, |state| run(state, &samples, language, prompt))?
    }

    pub fn unload(&self) {
        *self.loaded.lock().unwrap() = None;
    }

    pub fn unload_if_idle_for(&self, idle: Duration) -> bool {
        let mut loaded = self.loaded.lock().unwrap();
        let is_idle = loaded.as_ref().is_some_and(|current| current.last_used.elapsed() >= idle);
        if !is_idle {
            return false;
        }
        *loaded = None;
        true
    }

    fn with_state<R>(&self, model: &Path, work: impl FnOnce(&mut WhisperState) -> R) -> Result<R, String> {
        let mut loaded = self.loaded.lock().unwrap();
        if loaded.as_ref().is_none_or(|current| current.path != model) {
            *loaded = None;
            let context = load_context(model)?;
            let state = context.create_state().map_err(|error| error.to_string())?;
            *loaded = Some(Loaded {
                path: model.to_path_buf(),
                state,
                _context: context,
                last_used: Instant::now(),
            });
        }
        let current = loaded.as_mut().expect("context was just loaded");
        current.last_used = Instant::now();
        let result = work(&mut current.state);
        current.last_used = Instant::now();
        Ok(result)
    }
}

fn load_context(model: &Path) -> Result<WhisperContext, String> {
    if !model.exists() {
        return Err("The Whisper model is not downloaded. Open Settings to download it.".into());
    }
    whisper_rs::install_logging_hooks();
    let mut parameters = WhisperContextParameters::default();
    parameters.use_gpu(true).flash_attn(false);
    WhisperContext::new_with_params(model, parameters).map_err(|error| {
        format!("Could not load the Whisper model ({error}). Delete and download it again in Settings.")
    })
}

fn run(
    state: &mut WhisperState,
    samples: &[f32],
    language: &str,
    prompt: Option<&str>,
) -> Result<String, String> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_n_threads(THREADS);
    params.set_translate(false);
    params.set_no_timestamps(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_temperature(0.0);
    params.set_language(Some(language));
    if let Some(prompt) = prompt {
        params.set_initial_prompt(prompt);
    }
    state
        .full(params, samples)
        .map_err(|error| format!("Whisper failed to transcribe ({error}). Audio saved to history."))?;
    let text: Vec<String> = state
        .as_iter()
        .filter_map(|segment| segment.to_str_lossy().ok().map(|text| text.into_owned()))
        .collect();
    Ok(text.join(" ").split_whitespace().collect::<Vec<_>>().join(" "))
}

fn read_samples(wav: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(wav).map_err(|error| error.to_string())?;
    let spec = reader.spec();
    if spec.sample_rate != crate::audio::SAMPLE_RATE || spec.channels != 1 {
        return Err("Whisper needs a 16 kHz mono recording made by this app.".into());
    }
    match spec.sample_format {
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|sample| sample.map(|value| value as f32 / 32_768.0))
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string()),
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string()),
    }
}

pub fn vocabulary_prompt(terms: &[String]) -> Option<String> {
    if terms.is_empty() {
        return None;
    }
    Some(format!("Note to self. I sometimes mention {}.", terms.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a downloaded model and SPEECH_TO_TEXT_TEST_WAV"]
    fn transcribes_a_spoken_clip_and_frees_the_model() {
        let wav = std::env::var("SPEECH_TO_TEXT_TEST_WAV").expect("set SPEECH_TO_TEXT_TEST_WAV");
        let model = crate::models::selected(None).path();
        let whisper = LocalWhisper::default();

        let cold = Instant::now();
        let text = whisper.transcribe(Path::new(&wav), &model, "en", None).unwrap();
        let cold = cold.elapsed();
        let warm = Instant::now();
        whisper.transcribe(Path::new(&wav), &model, "en", None).unwrap();
        let warm = warm.elapsed();
        println!("TRANSCRIPT {text:?} first {cold:?} warm {warm:?}");

        assert!(text.to_lowercase().contains("dictation"), "{text}");
        assert!(whisper.is_loaded());
        assert!(whisper.unload_if_idle_for(Duration::ZERO));
        assert!(!whisper.is_loaded());
    }

    #[test]
    fn vocabulary_prompt_reads_like_dictation() {
        assert_eq!(vocabulary_prompt(&[]), None);
        assert_eq!(
            vocabulary_prompt(&["Kubernetes".into(), "Tauri".into()]).as_deref(),
            Some("Note to self. I sometimes mention Kubernetes, Tauri.")
        );
    }
}
