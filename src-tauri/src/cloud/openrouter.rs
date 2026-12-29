use std::time::Duration;

use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use serde_json::json;

use super::{CloudError, CloudRequest, fetch, http, read_audio, wav_part};
use crate::engines::{Engine, OPENROUTER_KEY};
use crate::secrets;

const ENDPOINT: &str = "https://openrouter.ai/api/v1/audio/transcriptions";
const WARM_URL: &str = "https://openrouter.ai/";
const TIMEOUT: Duration = Duration::from_secs(65);
const REFERER: &str = "https://github.com/JDrechsler/speech-to-text";
const TITLE: &str = "Speech to Text";

#[derive(Deserialize)]
struct TranscriptReply {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    error: Option<OpenRouterError>,
}

#[derive(Deserialize)]
struct OpenRouterError {
    #[serde(default)]
    code: u16,
    #[serde(default)]
    message: String,
}

pub async fn transcribe(request: &CloudRequest<'_>) -> Result<String, CloudError> {
    let key = secrets::read(OPENROUTER_KEY.id).ok_or(CloudError::MissingKey(request.engine))?;
    let audio = read_audio(request.wav).await?;
    send(ENDPOINT, request.engine, &key, audio, &request.dictionary, &request.spoken_languages).await
}

/// Best-effort TLS warm-up when recording begins so the socket to OpenRouter
/// is already hot by the time the user stops talking.
pub fn warm_connection() {
    if secrets::read(OPENROUTER_KEY.id).is_none() {
        return;
    }
    tauri::async_runtime::spawn(async {
        let _ = http()
            .head(WARM_URL)
            .timeout(Duration::from_secs(3))
            .send()
            .await;
    });
}

fn build_provider_json(engine: Engine, languages: &[String]) -> String {
    let mut provider = json!({ "data_collection": "deny" });
    if engine.zdr() {
        provider["zdr"] = json!(true);
    }
    let mut options = engine.provider_options().unwrap_or_else(|| json!({}));
    if languages.len() >= 2 {
        match engine.language_mode() {
            "assembly" => {
                if !options["assemblyai"].is_object() {
                    options["assemblyai"] = json!({});
                }
                options["assemblyai"]["language_codes"] = json!(languages);
            }
            "scribe" => {
                if !options["elevenlabs"].is_object() {
                    options["elevenlabs"] = json!({});
                }
                options["elevenlabs"]["secondary_language_codes"] = json!(&languages[1..]);
            }
            "openai" => {
                if !options["openai"].is_object() {
                    options["openai"] = json!({});
                }
                options["openai"]["languages"] = json!(languages);
            }
            _ => {}
        }
    }
    if options.as_object().is_some_and(|map| !map.is_empty()) {
        provider["options"] = options;
    }
    provider.to_string()
}

fn build_form(
    engine: Engine,
    audio: Vec<u8>,
    dictionary: &[String],
    spoken_languages: &[String],
) -> Result<Form, CloudError> {
    let model = engine.openrouter_model().ok_or(CloudError::LocalEngine)?;
    let mut form = Form::new().text("model", model);

    match engine.language_mode() {
        "scribe" => {
            if let Some(first) = spoken_languages.first() {
                form = form.text("language", first.clone());
            }
        }
        _ => {
            if spoken_languages.len() == 1 {
                form = form.text("language", spoken_languages[0].clone());
            }
        }
    }

    let limit = engine.keyterm_limit();
    if limit > 0 {
        let mut added = 0usize;
        for term in dictionary {
            if added >= limit {
                break;
            }
            let trimmed = term.trim();
            if trimmed.is_empty()
                || trimmed.len() > 100
                || trimmed.contains(['<', '>', '\r', '\n'])
            {
                continue;
            }
            if engine.language_mode() == "scribe" && trimmed.split_whitespace().count() > 5 {
                continue;
            }
            form = form.part("keyterms[]", Part::text(trimmed.to_string()));
            added += 1;
        }
    }

    form = form
        .text("provider", build_provider_json(engine, spoken_languages))
        .part("file", wav_part(audio));
    Ok(form)
}

async fn send(
    endpoint: &str,
    engine: Engine,
    api_key: &str,
    audio: Vec<u8>,
    dictionary: &[String],
    spoken_languages: &[String],
) -> Result<String, CloudError> {
    let form = build_form(engine, audio, dictionary, spoken_languages)?;
    let request = http()
        .post(endpoint)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("HTTP-Referer", REFERER)
        .header("X-Title", TITLE)
        .timeout(TIMEOUT)
        .multipart(form);
    let reply = fetch(engine, request).await?;
    if reply.status == 504 || reply.status == 524 {
        return Err(CloudError::TimedOut(engine));
    }
    if !(200..300).contains(&reply.status) {
        if let Ok(parsed) = serde_json::from_slice::<TranscriptReply>(&reply.body) {
            if let Some(err) = parsed.error {
                if !err.message.is_empty() && reply.status != 401 && reply.status != 402 && reply.status != 403 {
                    return Err(CloudError::Provider {
                        engine,
                        message: err.message,
                    });
                }
            }
        }
        return Err(CloudError::Status {
            engine,
            status: reply.status,
        });
    }
    let parsed: TranscriptReply =
        serde_json::from_slice(&reply.body).map_err(|_| CloudError::BadResponse(engine))?;
    if let Some(err) = parsed.error {
        if err.code == 504 || err.code == 524 {
            return Err(CloudError::TimedOut(engine));
        }
        return Err(CloudError::Provider {
            engine,
            message: if err.message.is_empty() {
                "OpenRouter error".into()
            } else {
                err.message
            },
        });
    }
    parsed
        .text
        .map(|text| text.trim().to_string())
        .ok_or(CloudError::BadResponse(engine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::test_server;
    use serde_json::Value;

    #[test]
    fn mai_provider_json_includes_zdr_and_profanity_none() {
        let parsed: Value = serde_json::from_str(&build_provider_json(
            Engine::Mai,
            &["es".into(), "en".into(), "de".into()],
        ))
        .unwrap();
        assert_eq!(parsed["data_collection"], "deny");
        assert_eq!(parsed["zdr"], true);
        assert_eq!(parsed["options"]["azure"]["profanityFilterMode"], "None");
        assert_eq!(
            parsed["options"]["azure"]["enhancedMode"]["modelOptions"]["transcribeStyle"],
            "clean"
        );
    }

    #[test]
    fn assembly_provider_json_passes_language_codes() {
        let parsed: Value = serde_json::from_str(&build_provider_json(
            Engine::Assembly,
            &["es".into(), "en".into(), "de".into()],
        ))
        .unwrap();
        assert_eq!(parsed["zdr"], true);
        assert_eq!(parsed["options"]["assemblyai"]["language_codes"], json!(["es", "en", "de"]));
    }

    #[test]
    fn scribe_provider_json_passes_secondary_languages() {
        let parsed: Value = serde_json::from_str(&build_provider_json(
            Engine::Scribe,
            &["es".into(), "en".into(), "de".into()],
        ))
        .unwrap();
        assert_eq!(parsed["zdr"], true);
        assert_eq!(
            parsed["options"]["elevenlabs"]["secondary_language_codes"],
            json!(["en", "de"])
        );
    }

    #[tokio::test]
    async fn sends_openrouter_multipart_with_repeated_keyterms_and_parses_text() {
        let server = test_server::serve(vec![(200, r#"{"text":"  Hola amor, ich bin da.  "}"#.into())]);
        let text = send(
            &server.url,
            Engine::Mai,
            "sk-or-test",
            b"RIFFfakewav".to_vec(),
            &["Yazio".into(), "Avanza".into()],
            &["es".into(), "en".into(), "de".into()],
        )
        .await
        .unwrap();
        assert_eq!(text, "Hola amor, ich bin da.");
        let reqs = server.received();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].header("authorization"), Some("Bearer sk-or-test"));
        let body = reqs[0].body_text();
        assert!(body.contains("name=\"model\"\r\n\r\nmicrosoft/mai-transcribe-2.5"));
        assert!(!body.contains("name=\"language\""));
        assert!(body.contains("name=\"keyterms[]\"\r\n\r\nYazio"));
        assert!(body.contains("name=\"keyterms[]\"\r\n\r\nAvanza"));
        assert!(body.contains("profanityFilterMode"));
    }

    #[tokio::test]
    async fn gateway_timeout_504_maps_to_non_retryable_timed_out() {
        let server = test_server::serve(vec![(504, "Gateway Timeout".into())]);
        let err = send(&server.url, Engine::Assembly, "sk-or-test", b"wav".to_vec(), &[], &[])
            .await
            .unwrap_err();
        assert!(matches!(err, CloudError::TimedOut(Engine::Assembly)));
    }
}
