use std::fs;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::local_server;
use crate::models::LocalModel;
use crate::paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[serde(alias = "whisper")]
    Local,
    Mai,
    Scribe,
    Assembly,
    Stepfun,
    Openai,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialField {
    pub id: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub is_secret: bool,
}

pub const THIS_DEVICE: &str = if cfg!(target_os = "macos") { "this Mac" } else { "this computer" };

pub const OPENROUTER_KEY: CredentialField = CredentialField {
    id: "OPENROUTER_API_KEY",
    label: "OpenRouter API key",
    placeholder: "sk-or-v1-…",
    is_secret: true,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub id: Engine,
    pub is_local: bool,
    pub display_name: &'static str,
    pub provider: &'static str,
    pub short_name: &'static str,
    pub summary: &'static str,
    pub uses_spoken_languages: bool,
    pub credential_fields: &'static [CredentialField],
    pub key_help_url: Option<&'static str>,
    pub privacy_policy_url: Option<&'static str>,
}

impl Engine {
    pub const ALL: [Engine; 6] = [
        Engine::Local,
        Engine::Mai,
        Engine::Assembly,
        Engine::Scribe,
        Engine::Openai,
        Engine::Stepfun,
    ];

    /// Cloud engines exported to `engines.json` for JD-Key MacLink sync.
    pub const PHONE_CATALOG: [Engine; 4] = [
        Engine::Mai,
        Engine::Assembly,
        Engine::Scribe,
        Engine::Openai,
    ];

    pub fn is_local(self) -> bool {
        self == Engine::Local
    }

    pub fn openrouter_model(self) -> Option<&'static str> {
        match self {
            Engine::Local => None,
            Engine::Mai => Some("microsoft/mai-transcribe-2.5"),
            Engine::Assembly => Some("assemblyai/universal-3-6-pro"),
            Engine::Scribe => Some("elevenlabs/scribe-v3"),
            Engine::Openai => Some("openai/gpt-transcribe"),
            Engine::Stepfun => Some("stepfun/stepaudio-3-asr-max"),
        }
    }

    pub fn language_mode(self) -> &'static str {
        match self {
            Engine::Assembly => "assembly",
            Engine::Scribe => "scribe",
            Engine::Openai => "openai",
            Engine::Local | Engine::Mai | Engine::Stepfun => "auto",
        }
    }

    pub fn keyterm_limit(self) -> usize {
        match self {
            Engine::Local | Engine::Stepfun => 0,
            Engine::Mai | Engine::Assembly | Engine::Scribe | Engine::Openai => 100,
        }
    }

    pub fn zdr(self) -> bool {
        matches!(self, Engine::Mai | Engine::Assembly | Engine::Scribe)
    }

    pub fn provider_options(self) -> Option<Value> {
        match self {
            Engine::Mai => Some(json!({
                "azure": {
                    "profanityFilterMode": "None",
                    "enhancedMode": {
                        "enabled": true,
                        "model": "MAI-Transcribe-2.5",
                        "modelOptions": {
                            "transcribeStyle": "clean",
                            "timestamps": "none"
                        }
                    }
                }
            })),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Engine::Local => "Cohere Transcribe 2",
            Engine::Mai => "MAI-Transcribe 2.5",
            Engine::Assembly => "Universal-3.6 Pro (Sync)",
            Engine::Scribe => "Scribe v3",
            Engine::Openai => "GPT Transcribe",
            Engine::Stepfun => "Step-Audio 3 ASR",
        }
    }

    pub fn provider(self) -> &'static str {
        match self {
            Engine::Local => "Cohere · transcribe.cpp",
            Engine::Mai => "Microsoft via OpenRouter",
            Engine::Assembly => "AssemblyAI via OpenRouter",
            Engine::Scribe => "ElevenLabs via OpenRouter",
            Engine::Openai => "OpenAI via OpenRouter",
            Engine::Stepfun => "StepFun via OpenRouter",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Engine::Local => "Cohere 2",
            Engine::Mai => "MAI 2.5",
            Engine::Assembly => "AssemblyAI 3.6",
            Engine::Scribe => "Scribe v3",
            Engine::Openai => "GPT Transcribe",
            Engine::Stepfun => "StepFun",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Engine::Local => "local",
            Engine::Mai => "mai",
            Engine::Scribe => "scribe",
            Engine::Assembly => "assembly",
            Engine::Stepfun => "stepfun",
            Engine::Openai => "openai",
        }
    }

    pub fn from_id(id: &str) -> Option<Engine> {
        if id == "whisper" {
            return Some(Engine::Local);
        }
        Engine::ALL.into_iter().find(|engine| engine.id() == id)
    }

    pub fn menu_title(self) -> String {
        if self.is_local() {
            format!("{} · on {THIS_DEVICE}", self.display_name())
        } else {
            format!("{} · {}", self.display_name(), self.provider())
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Engine::Local => "Cohere's open Transcribe 2 model running on your own computer. 14 languages with code-switching. Works without internet.",
            Engine::Mai => "~$0.10/hr · ~0.4 s · auto EN/DE/ES · ZDR · uploads audio via OpenRouter.",
            Engine::Assembly => "~$0.30/hr · ~0.25 s · fastest sync · ZDR · uploads audio via OpenRouter.",
            Engine::Scribe => "~$0.25/hr · ~0.5 s · 90+ languages · ZDR · uploads audio via OpenRouter.",
            Engine::Openai => "~$0.27/hr · multilingual · uploads audio via OpenRouter.",
            Engine::Stepfun => "StepFun via OpenRouter (no German). Uploads audio via OpenRouter.",
        }
    }

    pub fn uses_spoken_languages(self) -> bool {
        matches!(self, Engine::Scribe | Engine::Assembly | Engine::Openai)
    }

    pub fn credential_fields(self) -> &'static [CredentialField] {
        if self.is_local() {
            &[]
        } else {
            std::slice::from_ref(&OPENROUTER_KEY)
        }
    }

    pub fn key_help_url(self) -> Option<&'static str> {
        if self.is_local() {
            None
        } else {
            Some("https://openrouter.ai/keys")
        }
    }

    pub fn privacy_policy_url(self) -> Option<&'static str> {
        if self.is_local() {
            None
        } else {
            Some("https://openrouter.ai/privacy")
        }
    }

    pub fn history_label(self, local_model_id: &str) -> String {
        match self {
            Engine::Local => local_model_id.to_string(),
            Engine::Mai => "mai-transcribe-2.5".into(),
            Engine::Assembly => "assemblyai-universal-3.6-pro".into(),
            Engine::Scribe => "scribe-v3".into(),
            Engine::Openai => "openai-gpt-transcribe".into(),
            Engine::Stepfun => "stepfun-stepaudio-3-asr-max".into(),
        }
    }

    pub fn info(self) -> EngineInfo {
        EngineInfo {
            id: self,
            is_local: self.is_local(),
            display_name: self.display_name(),
            provider: self.provider(),
            short_name: self.short_name(),
            summary: self.summary(),
            uses_spoken_languages: self.uses_spoken_languages(),
            credential_fields: self.credential_fields(),
            key_help_url: self.key_help_url(),
            privacy_policy_url: self.privacy_policy_url(),
        }
    }
}

pub fn all_credential_fields() -> impl Iterator<Item = CredentialField> {
    std::iter::once(OPENROUTER_KEY)
}

/// Build the version 2 `engines.json` manifest consumed by JD-Key's phone-link
/// relay so both apps share one cloud STT catalog AND the active local engine.
pub fn manifest_json(local_model: &LocalModel) -> String {
    let entries: Vec<Value> = Engine::PHONE_CATALOG
        .into_iter()
        .map(|engine| {
            let mut obj = json!({
                "id": engine.id(),
                "name": engine.display_name(),
                "provider": engine.provider(),
                "summary": engine.summary(),
                "model": engine.openrouter_model(),
                "languageMode": engine.language_mode(),
                "keytermLimit": engine.keyterm_limit(),
                "zdr": engine.zdr(),
                "fields": [{
                    "id": OPENROUTER_KEY.id,
                    "label": OPENROUTER_KEY.label,
                    "placeholder": OPENROUTER_KEY.placeholder,
                    "secret": OPENROUTER_KEY.is_secret,
                }],
            });
            if let Some(opts) = engine.provider_options() {
                obj["providerOptions"] = opts;
            }
            obj
        })
        .collect();
    let local = json!({
        "id": "local",
        "name": Engine::Local.display_name(),
        "provider": format!("Cohere · on {THIS_DEVICE}"),
        "summary": format!("Free · offline · 14 languages with code-switching · {}", local_model.name),
        "model": local_model.id,
        "modelName": local_model.name,
        "installed": local_model.is_installed(),
        "port": local_server::configured_port(),
    });
    serde_json::to_string_pretty(&json!({ "version": 2, "engines": entries, "local": local }))
        .expect("engine manifest serializes")
}

/// Export `engines.json` to the app data directory so JD-Key's MacLink relay
/// always serves the exact cloud and local catalog defined here.
pub fn export_manifest(local_model: &LocalModel) {
    let dir = paths::support_dir();
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(paths::engines_manifest_file(), manifest_json(local_model));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models;

    #[test]
    fn only_engines_that_take_a_language_list_use_spoken_languages() {
        let users: Vec<Engine> = Engine::ALL.into_iter().filter(|engine| engine.uses_spoken_languages()).collect();
        assert_eq!(users, vec![Engine::Assembly, Engine::Scribe, Engine::Openai]);
    }

    #[test]
    fn legacy_whisper_engine_deserializes_to_local() {
        let parsed: Engine = serde_json::from_str(r#""whisper""#).unwrap();
        assert_eq!(parsed, Engine::Local);
        assert_eq!(Engine::from_id("whisper"), Some(Engine::Local));
        assert_eq!(Engine::from_id("local"), Some(Engine::Local));
    }

    #[test]
    fn manifest_exports_version_2_cloud_and_local_catalog() {
        let parsed: Value = serde_json::from_str(&manifest_json(models::recommended())).unwrap();
        assert_eq!(parsed["version"], 2);
        let engines = parsed["engines"].as_array().unwrap();
        assert_eq!(engines[0]["id"], "mai");
        assert_eq!(engines[0]["model"], "microsoft/mai-transcribe-2.5");
        assert_eq!(engines[0]["zdr"], true);
        assert_eq!(engines[0]["providerOptions"]["azure"]["profanityFilterMode"], "None");
        assert_eq!(engines[1]["id"], "assembly");
        assert_eq!(engines[1]["model"], "assemblyai/universal-3-6-pro");
        assert_eq!(engines[1]["languageMode"], "assembly");
        assert_eq!(engines[2]["id"], "scribe");
        assert_eq!(engines[2]["model"], "elevenlabs/scribe-v3");
        assert_eq!(engines[2]["languageMode"], "scribe");
        assert_eq!(parsed["local"]["id"], "local");
        assert_eq!(parsed["local"]["name"], "Cohere Transcribe 2");
        assert_eq!(parsed["local"]["model"], "cohere-2-q8_0");
    }
}
