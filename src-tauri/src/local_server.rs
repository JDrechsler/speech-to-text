use std::path::Path;
use std::process::Command;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::session;
use crate::state::Shared;

pub const DEFAULT_PORT: u16 = 8771;
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;

pub fn configured_port() -> u16 {
    std::env::var("SPEECH_TO_TEXT_LOCAL_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// Start a loopback-only HTTP server so companion tools on this computer
/// (such as JD-Key's authenticated MacLink relay) can reuse the exact same
/// downloaded Cohere Transcribe 2 model and idle unload lifecycle.
pub fn start(state: Shared) {
    let port = configured_port();
    tauri::async_runtime::spawn(async move {
        let addr = format!("127.0.0.1:{port}");
        let listener = match TcpListener::bind(&addr).await {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("local_server: could not bind {addr} ({error}); skipping");
                return;
            }
        };
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let state = state.clone();
            tauri::async_runtime::spawn(async move {
                handle_connection(stream, state).await;
            });
        }
    });
}

async fn handle_connection(mut stream: TcpStream, state: Shared) {
    let request = match read_request(&mut stream).await {
        Ok(request) => request,
        Err((status, message)) => {
            let _ = write_json(&mut stream, status, &json!({ "error": message })).await;
            return;
        }
    };
    let path = request.path.split('?').next().unwrap_or("/");
    match (request.method.as_str(), path) {
        ("GET", "/" | "/health") => {
            let model = state.local_model();
            let body = json!({
                "ok": true,
                "engine": "cohere-transcribe-2",
                "model": model.id,
                "modelName": model.name,
                "installed": model.is_installed(),
            });
            let _ = write_json(&mut stream, 200, &body).await;
        }
        ("POST", "/inference") => {
            let (status, body) = handle_inference(&request, &state).await;
            let _ = write_json(&mut stream, status, &body).await;
        }
        _ => {
            let _ = write_json(&mut stream, 404, &json!({ "error": "not found" })).await;
        }
    }
}

async fn handle_inference(request: &HttpRequest, state: &Shared) -> (u16, serde_json::Value) {
    let model = state.local_model();
    if !model.is_installed() {
        return (
            503,
            json!({ "error": "No Cohere Transcribe 2 model downloaded in Speech to Text." }),
        );
    }
    let Some(content_type) = request.header("content-type") else {
        return (400, json!({ "error": "missing Content-Type header" }));
    };
    let Some(boundary) = multipart_boundary(content_type) else {
        return (400, json!({ "error": "expected multipart/form-data" }));
    };
    let parts = parse_multipart(&request.body, &boundary);
    let Some(file_part) = parts.iter().find(|part| part.name == "file") else {
        return (400, json!({ "error": "missing file field" }));
    };
    if file_part.data.is_empty() {
        return (400, json!({ "error": "empty audio file" }));
    }
    let language = parts
        .iter()
        .find(|part| part.name == "language")
        .and_then(|part| std::str::from_utf8(&part.data).ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(String::from)
        .unwrap_or_else(|| state.settings().local_language);

    let filename = file_part.filename.clone().unwrap_or_else(|| "audio.wav".into());
    let audio_bytes = file_part.data.clone();
    let model_path = model.path();
    let state_clone = state.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        transcribe_uploaded_bytes(&state_clone, &model_path, &filename, &audio_bytes, &language)
    })
    .await;

    match result {
        Ok(Ok(text)) => {
            session::schedule_local_unload(state);
            (200, json!({ "text": text }))
        }
        Ok(Err(error)) => (500, json!({ "error": error })),
        Err(error) => (500, json!({ "error": error.to_string() })),
    }
}

fn transcribe_uploaded_bytes(
    state: &Shared,
    model_path: &Path,
    filename: &str,
    bytes: &[u8],
    language: &str,
) -> Result<String, String> {
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("wav")
        .to_ascii_lowercase();
    let safe_ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let ext = if safe_ext.is_empty() { "wav" } else { safe_ext.as_str() };
    let stem = format!("stt-local-{}", uuid::Uuid::new_v4());
    let raw_path = std::env::temp_dir().join(format!("{stem}.{ext}"));
    let wav_path = std::env::temp_dir().join(format!("{stem}-16k.wav"));
    std::fs::write(&raw_path, bytes).map_err(|error| error.to_string())?;

    let target = if ext == "wav" && is_16k_mono_wav(&raw_path) {
        raw_path.clone()
    } else {
        convert_to_16k_mono_wav(&raw_path, &wav_path)?;
        wav_path.clone()
    };

    let outcome = state.local.transcribe(&target, model_path, language);
    let _ = std::fs::remove_file(&raw_path);
    let _ = std::fs::remove_file(&wav_path);
    outcome
}

fn is_16k_mono_wav(path: &Path) -> bool {
    hound::WavReader::open(path)
        .map(|reader| {
            let spec = reader.spec();
            spec.sample_rate == crate::audio::SAMPLE_RATE && spec.channels == 1
        })
        .unwrap_or(false)
}

fn convert_to_16k_mono_wav(input: &Path, output: &Path) -> Result<(), String> {
    if run_ffmpeg(input, output).is_ok() && output.exists() {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        if run_afconvert(input, output).is_ok() && output.exists() {
            return Ok(());
        }
    }
    Err("Could not decode uploaded audio (install ffmpeg or send 16 kHz mono WAV).".into())
}

fn run_ffmpeg(input: &Path, output: &Path) -> Result<(), String> {
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "ffmpeg"]
    } else {
        &["ffmpeg"]
    };
    for bin in candidates {
        let status = Command::new(bin)
            .args(["-y", "-v", "error", "-i"])
            .arg(input)
            .args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
            .arg(output)
            .status();
        if let Ok(exit) = status {
            if exit.success() {
                return Ok(());
            }
        }
    }
    Err("ffmpeg unavailable".into())
}

#[cfg(target_os = "macos")]
fn run_afconvert(input: &Path, output: &Path) -> Result<(), String> {
    let status = Command::new("/usr/bin/afconvert")
        .arg(input)
        .arg("-o")
        .arg(output)
        .args(["-d", "LEI16@16000", "-c", "1", "-f", "WAVE"])
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("afconvert failed".into())
    }
}

struct HttpRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

async fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, (u16, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err((431, "headers too large".into()));
        }
        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|error| (400, error.to_string()))?;
        if n == 0 {
            return Err((400, "unexpected EOF".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or((400, "missing request line".to_string()))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or((400, "missing method".to_string()))?.to_string();
    let path = parts.next().ok_or((400, "missing path".to_string()))?.to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.push((key.trim().to_string(), value.trim().to_string()));
        }
    }

    let rest = buf[header_end + 4..].to_vec();
    let is_chunked = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
        .is_some_and(|(_, v)| v.to_ascii_lowercase().contains("chunked"));

    let body = if is_chunked {
        read_chunked_body(stream, rest).await?
    } else {
        let content_length = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.parse::<usize>().ok())
            .unwrap_or(0);
        if content_length > MAX_BODY_BYTES {
            return Err((413, "payload too large".into()));
        }
        let mut body = rest;
        while body.len() < content_length {
            let n = stream
                .read(&mut chunk)
                .await
                .map_err(|error| (400, error.to_string()))?;
            if n == 0 {
                return Err((400, "truncated body".into()));
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(content_length);
        body
    };

    Ok(HttpRequest { method, path, headers, body })
}

async fn read_chunked_body(stream: &mut TcpStream, mut raw: Vec<u8>) -> Result<Vec<u8>, (u16, String)> {
    let mut decoded = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut cursor = 0usize;
    loop {
        while raw[cursor..].windows(2).position(|w| w == b"\r\n").is_none() {
            let n = stream.read(&mut chunk).await.map_err(|e| (400, e.to_string()))?;
            if n == 0 {
                return Err((400, "truncated chunk header".into()));
            }
            raw.extend_from_slice(&chunk[..n]);
        }
        let rel = raw[cursor..].windows(2).position(|w| w == b"\r\n").unwrap();
        let size_line = String::from_utf8_lossy(&raw[cursor..cursor + rel]);
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| (400, "invalid chunk size".to_string()))?;
        cursor += rel + 2;
        if size == 0 {
            break;
        }
        if decoded.len() + size > MAX_BODY_BYTES {
            return Err((413, "payload too large".into()));
        }
        while raw.len() < cursor + size + 2 {
            let n = stream.read(&mut chunk).await.map_err(|e| (400, e.to_string()))?;
            if n == 0 {
                return Err((400, "truncated chunk body".into()));
            }
            raw.extend_from_slice(&chunk[..n]);
        }
        decoded.extend_from_slice(&raw[cursor..cursor + size]);
        cursor += size + 2;
    }
    Ok(decoded)
}

async fn write_json(stream: &mut TcpStream, status: u16, value: &serde_json::Value) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let payload = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&payload).await?;
    stream.flush().await
}

struct MultipartPart {
    name: String,
    filename: Option<String>,
    data: Vec<u8>,
}

fn multipart_boundary(content_type: &str) -> Option<String> {
    for segment in content_type.split(';').skip(1) {
        let segment = segment.trim();
        if let Some(rest) = segment.strip_prefix("boundary=").or_else(|| segment.strip_prefix("BOUNDARY=")) {
            let trimmed = rest.trim().trim_matches('"');
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn parse_multipart(body: &[u8], boundary: &str) -> Vec<MultipartPart> {
    let delimiter = format!("--{boundary}").into_bytes();
    let mut parts = Vec::new();
    let mut positions = Vec::new();
    let mut offset = 0;
    while offset + delimiter.len() <= body.len() {
        if let Some(rel) = body[offset..].windows(delimiter.len()).position(|w| w == delimiter.as_slice()) {
            positions.push(offset + rel);
            offset = offset + rel + delimiter.len();
        } else {
            break;
        }
    }
    for window in positions.windows(2) {
        let start = window[0] + delimiter.len();
        let end = window[1];
        let mut slice = &body[start..end];
        if slice.starts_with(b"--") {
            break;
        }
        if let Some(rest) = slice.strip_prefix(b"\r\n") {
            slice = rest;
        }
        if let Some(rest) = slice.strip_suffix(b"\r\n") {
            slice = rest;
        }
        let Some(header_end) = slice.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let header_text = String::from_utf8_lossy(&slice[..header_end]);
        let data = slice[header_end + 4..].to_vec();
        let mut name = None;
        let mut filename = None;
        for line in header_text.split("\r\n") {
            if line.to_ascii_lowercase().starts_with("content-disposition:") {
                name = extract_param(line, "name");
                filename = extract_param(line, "filename");
            }
        }
        if let Some(name) = name {
            parts.push(MultipartPart { name, filename, data });
        }
    }
    parts
}

fn extract_param(header: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = header.find(&needle)? + needle.len();
    let rest = &header[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multipart_fields_and_binary_file() {
        let boundary = "----jdkb12345";
        assert_eq!(
            multipart_boundary("multipart/form-data; boundary=----jdkb12345").as_deref(),
            Some(boundary)
        );
        let mut body = Vec::new();
        body.extend_from_slice(
            b"------jdkb12345\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\nauto\r\n",
        );
        body.extend_from_slice(
            b"------jdkb12345\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.m4a\"\r\nContent-Type: audio/mp4\r\n\r\n",
        );
        body.extend_from_slice(&[0x00, 0x01, 0x02, 0xff]);
        body.extend_from_slice(b"\r\n------jdkb12345--\r\n");

        let parts = parse_multipart(&body, boundary);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].name, "language");
        assert_eq!(parts[0].data, b"auto");
        assert_eq!(parts[1].name, "file");
        assert_eq!(parts[1].filename.as_deref(), Some("voice.m4a"));
        assert_eq!(parts[1].data, &[0x00, 0x01, 0x02, 0xff]);
    }
}
