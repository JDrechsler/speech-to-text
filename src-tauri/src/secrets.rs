use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::sync::{Mutex, OnceLock};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use hkdf::Hkdf;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::paths;

const FORMAT: &str = "speech-to-text-sealed-v1";
const KEY_INFO: &[u8] = b"com.jdrechsler.SpeechToText api keys";
const NONCE_LENGTH: usize = 12;
#[cfg(target_os = "macos")]
const MAC_APP_KEYCHAIN_SERVICE: &str = "SpeechToText";

#[derive(Serialize, Deserialize)]
struct SealedFile {
    format: String,
    salt: String,
    sealed: String,
}

fn cache() -> &'static Mutex<Option<BTreeMap<String, String>>> {
    static CACHE: OnceLock<Mutex<Option<BTreeMap<String, String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

pub fn read(name: &str) -> Option<String> {
    let mut guard = cache().lock().unwrap();
    let all = load_cached(&mut guard).ok()?;
    all.get(name).filter(|value| !value.is_empty()).cloned()
}

pub fn contains(name: &str) -> bool {
    read(name).is_some()
}

pub fn save(name: &str, value: &str) -> Result<(), String> {
    let mut guard = cache().lock().unwrap();
    let mut updated = load_cached(&mut guard)?.clone();
    updated.insert(name.to_string(), value.to_string());
    write(&updated)?;
    *guard = Some(updated);
    Ok(())
}

pub fn delete(name: &str) -> Result<(), String> {
    let mut guard = cache().lock().unwrap();
    let mut updated = load_cached(&mut guard)?.clone();
    if updated.remove(name).is_none() {
        return Ok(());
    }
    write(&updated)?;
    *guard = Some(updated);
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn copy_from_mac_app_keychain<'a>(names: impl IntoIterator<Item = &'a str>) {
    for name in names {
        if contains(name) {
            continue;
        }
        let Ok(bytes) = security_framework::passwords::get_generic_password(MAC_APP_KEYCHAIN_SERVICE, name) else {
            continue;
        };
        let value = String::from_utf8_lossy(&bytes).trim().to_string();
        if !value.is_empty() {
            let _ = save(name, &value);
        }
    }
}

pub fn sealed(values: &BTreeMap<String, String>, machine_id: &str) -> Option<Vec<u8>> {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let mut nonce = [0u8; NONCE_LENGTH];
    rand::thread_rng().fill_bytes(&mut nonce);

    let cipher = Aes256Gcm::new_from_slice(&derived_key(machine_id, &salt)).ok()?;
    let plain = serde_json::to_vec(values).ok()?;
    let ciphertext = cipher.encrypt(Nonce::from_slice(&nonce), plain.as_slice()).ok()?;

    let mut combined = nonce.to_vec();
    combined.extend_from_slice(&ciphertext);
    let file = SealedFile {
        format: FORMAT.into(),
        salt: BASE64.encode(salt),
        sealed: BASE64.encode(combined),
    };
    serde_json::to_vec(&file).ok()
}

pub fn opened(data: &[u8], machine_id: &str) -> Option<BTreeMap<String, String>> {
    let file: SealedFile = serde_json::from_slice(data).ok()?;
    if file.format != FORMAT {
        return None;
    }
    let salt = BASE64.decode(file.salt).ok()?;
    let combined = BASE64.decode(file.sealed).ok()?;
    if combined.len() <= NONCE_LENGTH {
        return None;
    }
    let (nonce, ciphertext) = combined.split_at(NONCE_LENGTH);
    let cipher = Aes256Gcm::new_from_slice(&derived_key(machine_id, &salt)).ok()?;
    let plain = cipher.decrypt(Nonce::from_slice(nonce), ciphertext).ok()?;
    serde_json::from_slice(&plain).ok()
}

fn load_cached(slot: &mut Option<BTreeMap<String, String>>) -> Result<&BTreeMap<String, String>, String> {
    if slot.is_none() {
        let loaded = load_from_disk()?;
        *slot = Some(loaded);
    }
    Ok(slot.as_ref().expect("cache was just populated"))
}

fn load_from_disk() -> Result<BTreeMap<String, String>, String> {
    match fs::read(paths::keys_file()) {
        Ok(data) => open_bytes(&data, machine_id()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(format!("Could not read saved API keys: {error}")),
    }
}

fn open_bytes(data: &[u8], machine_id: Option<&str>) -> Result<BTreeMap<String, String>, String> {
    let machine_id = machine_id.ok_or("Could not read this computer's ID")?;
    opened(data, machine_id).ok_or_else(|| "Could not decrypt saved API keys".into())
}

fn write(values: &BTreeMap<String, String>) -> Result<(), String> {
    let machine_id = machine_id().ok_or("Could not read this computer's ID")?;
    let data = sealed(values, machine_id).ok_or("Could not encrypt the keys")?;
    let path = paths::keys_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = path.with_extension("enc.tmp");
    write_restricted(&temporary, &data)?;
    fs::rename(&temporary, &path).map_err(|error| error.to_string())
}

#[cfg(unix)]
fn write_restricted(path: &std::path::Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.write_all(data).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn write_restricted(path: &std::path::Path, data: &[u8]) -> Result<(), String> {
    fs::write(path, data).map_err(|error| error.to_string())
}

fn derived_key(machine_id: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(salt), machine_id.as_bytes())
        .expand(KEY_INFO, &mut key)
        .expect("32 bytes is a valid HKDF-SHA256 output length");
    key
}

fn machine_id() -> Option<&'static str> {
    static MACHINE_ID: OnceLock<Option<String>> = OnceLock::new();
    MACHINE_ID
        .get_or_init(|| machine_uid::get().ok().filter(|id| !id.is_empty()))
        .as_deref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_keys_open_only_on_the_same_machine() {
        let keys = BTreeMap::from([("ELEVENLABS_API_KEY".to_string(), "sk-test-123".to_string())]);
        let data = sealed(&keys, "machine-a").unwrap();
        assert_eq!(opened(&data, "machine-a"), Some(keys));
        assert_eq!(opened(&data, "machine-b"), None);
        assert!(!String::from_utf8_lossy(&data).contains("sk-test"));
    }

    #[test]
    fn unreadable_key_file_returns_an_error_instead_of_an_empty_map() {
        assert!(open_bytes(b"corrupt", Some("machine-a")).is_err());
        assert!(open_bytes(b"{}", None).is_err());
    }
}
