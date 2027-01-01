use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

use crate::paths;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModel {
    pub id: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub bytes: u64,
    pub is_recommended: bool,
    #[serde(skip)]
    pub repo: &'static str,
    #[serde(skip)]
    pub filename: &'static str,
}

pub const CATALOG: [LocalModel; 4] = [
    LocalModel {
        id: "cohere-2-nano-q4_k_m",
        name: "Cohere Transcribe 2 Nano (compact)",
        detail: "Smallest and fastest 450M model. Good for tight memory or older computers.",
        bytes: 334_728_224,
        is_recommended: false,
        repo: "handy-computer/cohere-transcribe-2.0-nano-gguf",
        filename: "cohere-transcribe-2.0-nano-Q4_K_M.gguf",
    },
    LocalModel {
        id: "cohere-2-nano-q8_0",
        name: "Cohere Transcribe 2 Nano",
        detail: "Lightweight 450M model at full 8-bit quality across 14 languages.",
        bytes: 527_797_280,
        is_recommended: false,
        repo: "handy-computer/cohere-transcribe-2.0-nano-gguf",
        filename: "cohere-transcribe-2.0-nano-Q8_0.gguf",
    },
    LocalModel {
        id: "cohere-2-q4_k_m",
        name: "Cohere Transcribe 2 (compact)",
        detail: "Near-best 2B accuracy in 14 languages with code-switching at 60% of the size.",
        bytes: 1_404_711_296,
        is_recommended: false,
        repo: "handy-computer/cohere-transcribe-2.0-gguf",
        filename: "cohere-transcribe-2.0-Q4_K_M.gguf",
    },
    LocalModel {
        id: "cohere-2-q8_0",
        name: "Cohere Transcribe 2",
        detail: "Best offline accuracy in 14 languages including mixed-language code-switching. Needs ~2.7 GB of memory while loaded.",
        bytes: 2_352_361_856,
        is_recommended: true,
        repo: "handy-computer/cohere-transcribe-2.0-gguf",
        filename: "cohere-transcribe-2.0-Q8_0.gguf",
    },
];

/// Languages supported by Cohere Transcribe 2 (plus automatic detection).
pub const LANGUAGES: [(&str, &str); 15] = [
    ("auto", "Detect automatically"),
    ("en", "English"),
    ("de", "German"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("el", "Greek"),
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("vi", "Vietnamese"),
];

/// Cloud spoken-language picker list (includes extra languages supported by cloud engines).
pub const SPOKEN_LANGUAGES: [(&str, &str); 16] = [
    ("en", "English"),
    ("de", "German"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("el", "Greek"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("vi", "Vietnamese"),
];

pub fn spoken_languages(chosen: &[String]) -> Vec<String> {
    SPOKEN_LANGUAGES
        .iter()
        .map(|&(code, _)| code)
        .filter(|&code| chosen.iter().any(|picked| picked == code))
        .map(String::from)
        .collect()
}

impl LocalModel {
    pub fn path(&self) -> PathBuf {
        paths::models_dir().join(self.filename)
    }

    pub fn is_installed(&self) -> bool {
        self.path().exists()
    }

    pub fn download_url(&self) -> String {
        format!("https://huggingface.co/{}/resolve/main/{}", self.repo, self.filename)
    }
}

pub fn find(id: &str) -> Option<&'static LocalModel> {
    CATALOG.iter().find(|model| model.id == id)
}

pub fn recommended() -> &'static LocalModel {
    CATALOG.iter().find(|model| model.is_recommended).unwrap_or(&CATALOG[0])
}

pub fn selected(stored: Option<&str>) -> &'static LocalModel {
    if let Some(model) = stored.and_then(find) {
        return model;
    }
    if recommended().is_installed() {
        return recommended();
    }
    CATALOG
        .iter()
        .rev()
        .find(|model| model.is_installed())
        .unwrap_or_else(recommended)
}

#[derive(Default)]
pub struct Downloads {
    cancelled: Mutex<HashMap<&'static str, Arc<AtomicBool>>>,
}

impl Downloads {
    pub fn is_running(&self, model: &LocalModel) -> bool {
        self.cancelled.lock().unwrap().contains_key(model.id)
    }

    pub fn cancel(&self, model: &LocalModel) {
        if let Some(flag) = self.cancelled.lock().unwrap().get(model.id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub async fn download(
        &self,
        model: &'static LocalModel,
        on_progress: impl FnMut(f64),
    ) -> Result<(), String> {
        let flag = Arc::new(AtomicBool::new(false));
        self.cancelled.lock().unwrap().insert(model.id, flag.clone());
        let result = fetch(model, &flag, on_progress).await;
        self.cancelled.lock().unwrap().remove(model.id);
        result
    }
}

async fn fetch(
    model: &LocalModel,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(f64),
) -> Result<(), String> {
    let response = reqwest::get(model.download_url())
        .await
        .map_err(|error| format!("Download failed: {error}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("Download failed (HTTP {status}). Try again later."));
    }
    let partial = model.path().with_extension("gguf.part");
    let mut file = tokio::fs::File::create(&partial)
        .await
        .map_err(|error| error.to_string())?;
    let mut written = 0u64;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancelled.load(Ordering::Relaxed) {
            drop(file);
            let _ = tokio::fs::remove_file(&partial).await;
            return Err("Download cancelled".into());
        }
        let chunk = chunk.map_err(|error| format!("Download interrupted: {error}"))?;
        file.write_all(&chunk).await.map_err(|error| error.to_string())?;
        written += chunk.len() as u64;
        on_progress((written as f64 / model.bytes as f64).min(1.0));
    }
    file.flush().await.map_err(|error| error.to_string())?;
    drop(file);
    if written != model.bytes {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(format!(
            "Download incomplete ({written} of {} bytes). Try again.",
            model.bytes
        ));
    }
    tokio::fs::rename(&partial, model.path())
        .await
        .map_err(|error| error.to_string())
}

pub fn delete(model: &LocalModel) -> Result<(), String> {
    std::fs::remove_file(model.path()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_languages_keep_known_codes_in_catalog_order() {
        let picked = vec!["es".to_string(), "auto".into(), "xx".into(), "en".into(), "de".into(), "es".into()];
        assert_eq!(spoken_languages(&picked), vec!["en", "de", "es"]);
        assert!(spoken_languages(&[]).is_empty());
    }

    #[test]
    fn recommended_model_is_cohere_2_q8() {
        let rec = recommended();
        assert_eq!(rec.id, "cohere-2-q8_0");
        assert!(rec.download_url().ends_with("/cohere-transcribe-2.0-Q8_0.gguf"));
    }
}
