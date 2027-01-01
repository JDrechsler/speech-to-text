use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use transcribe_cpp::{Model, RunOptions, Session, SessionOptions, TimestampKind, TranscriptStyle};

const THREADS: i32 = 4;

static INIT_RUNTIME: Once = Once::new();

struct Loaded {
    path: PathBuf,
    session: Session,
    _model: Model,
    last_used: Instant,
}

#[derive(Default)]
pub struct LocalTranscriber {
    loaded: Mutex<Option<Loaded>>,
}

impl LocalTranscriber {
    #[cfg(test)]
    pub fn is_loaded(&self) -> bool {
        self.loaded.lock().unwrap().is_some()
    }

    pub fn load(&self, model: &Path) -> Result<(), String> {
        self.with_session(model, |_| ())
    }

    pub fn transcribe(&self, wav: &Path, model: &Path, language: &str) -> Result<String, String> {
        let samples = read_samples(wav)?;
        if samples.is_empty() {
            return Ok(String::new());
        }
        self.with_session(model, |session| run(session, &samples, language))?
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

    fn with_session<R>(
        &self,
        model_path: &Path,
        work: impl FnOnce(&mut Session) -> R,
    ) -> Result<R, String> {
        let mut loaded = self.loaded.lock().unwrap();
        if loaded.as_ref().is_none_or(|current| current.path != model_path) {
            *loaded = None;
            let model = load_model(model_path)?;
            let mut session_opts = SessionOptions::default();
            session_opts.n_threads = THREADS;
            let session = model
                .session_with(&session_opts)
                .map_err(|error| format!("Could not initialize Cohere Transcribe 2 ({error})."))?;
            *loaded = Some(Loaded {
                path: model_path.to_path_buf(),
                session,
                _model: model,
                last_used: Instant::now(),
            });
        }
        let current = loaded.as_mut().expect("model was just loaded");
        current.last_used = Instant::now();
        let result = work(&mut current.session);
        current.last_used = Instant::now();
        Ok(result)
    }
}

fn load_model(model_path: &Path) -> Result<Model, String> {
    if !model_path.exists() {
        return Err("No Cohere Transcribe 2 model downloaded. Open Settings to download one.".into());
    }
    INIT_RUNTIME.call_once(|| {
        transcribe_cpp::disable_logging();
        let _ = transcribe_cpp::init_backends_default();
    });
    Model::load(model_path).map_err(|error| {
        format!("Could not load Cohere Transcribe 2 ({error}). Delete and download it again in Settings.")
    })
}

fn run(session: &mut Session, samples: &[f32], language: &str) -> Result<String, String> {
    let lang = language.trim();
    let options = RunOptions {
        language: (!lang.is_empty() && lang != "auto").then(|| lang.to_string()),
        transcript_style: TranscriptStyle::Verbatim,
        timestamps: TimestampKind::None,
        ..Default::default()
    };
    let transcript = session
        .run(samples, &options)
        .map_err(|error| format!("Cohere Transcribe 2 failed to transcribe ({error}). Audio saved to history."))?;
    Ok(transcript.text.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn read_samples(wav: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(wav).map_err(|error| error.to_string())?;
    let spec = reader.spec();
    if spec.sample_rate != crate::audio::SAMPLE_RATE || spec.channels != 1 {
        return Err("Local transcription needs a 16 kHz mono WAV recording.".into());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a downloaded Cohere Transcribe 2 GGUF model and SPEECH_TO_TEXT_TEST_WAV"]
    fn transcribes_a_spoken_clip_and_frees_the_model() {
        let wav = std::env::var("SPEECH_TO_TEXT_TEST_WAV").expect("set SPEECH_TO_TEXT_TEST_WAV");
        let model = crate::models::selected(None).path();
        let transcriber = LocalTranscriber::default();

        let cold = Instant::now();
        let text = transcriber.transcribe(Path::new(&wav), &model, "auto").unwrap();
        let cold = cold.elapsed();
        let warm = Instant::now();
        let text2 = transcriber.transcribe(Path::new(&wav), &model, "auto").unwrap();
        let warm = warm.elapsed();
        println!("TRANSCRIPT {text:?} first {cold:?} warm {warm:?}");

        assert!(!text.is_empty());
        assert_eq!(text, text2);
        assert!(transcriber.is_loaded());
        assert!(transcriber.unload_if_idle_for(Duration::ZERO));
        assert!(!transcriber.is_loaded());
    }
}
