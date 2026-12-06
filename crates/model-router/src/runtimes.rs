//! Optional localhost model runtimes: Ollama (`127.0.0.1:11434`) and
//! LM Studio (`127.0.0.1:1234`). Strictly loopback-only so prompts and
//! answers never leave the user's device, with short connect timeouts so probing
//! when neither runtime is installed never stalls the UI.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cloud::{delta_text, error_message, reasoning_delta_text, request_body};
use crate::{GenOptions, Message, Provider, RouterError, StopFlag, Wire};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalRuntimeKind {
    Ollama,
    LmStudio,
}

impl LocalRuntimeKind {
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "ollama" => Some(Self::Ollama),
            "lmstudio" | "lm-studio" | "lm_studio" => Some(Self::LmStudio),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::LmStudio => "lmstudio",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::Ollama => "http://127.0.0.1:11434",
            Self::LmStudio => "http://127.0.0.1:1234",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeProbe {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub online: bool,
    pub models: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Enforces `http(s)://127.0.0.1[:port]`, `localhost`, or `[::1]` so local runtimes stay strictly on-device.
pub fn validate_loopback_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Local engine URL cannot be empty.".into());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid local URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Local engine URL must use http:// or https://.".into());
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("Local engine URL must not contain credentials, queries, or fragments.".into());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "Local engine URL needs a host.".to_string())?
        .to_ascii_lowercase();
    let is_loopback =
        host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]";
    if !is_loopback {
        return Err(format!(
            "Local runtimes allow loopback hosts only (127.0.0.1 / localhost); '{host}' was blocked."
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn push_unique(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
        out.push(trimmed.to_string());
    }
}

pub fn parse_ollama_tags(body: &str) -> Result<Vec<String>, String> {
    let v: Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid Ollama tags JSON: {e}"))?;
    let Some(arr) = v.get("models").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for m in arr {
        if let Some(s) = m
            .get("name")
            .or_else(|| m.get("model"))
            .and_then(Value::as_str)
        {
            push_unique(&mut out, s);
        }
    }
    Ok(out)
}

pub fn parse_openai_models(body: &str) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("Invalid models JSON: {e}"))?;
    let Some(arr) = v.get("data").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for m in arr {
        if let Some(s) = m.get("id").and_then(Value::as_str) {
            push_unique(&mut out, s);
        }
    }
    Ok(out)
}

pub fn probe_local_runtime(kind: LocalRuntimeKind, custom_url: Option<&str>) -> LocalRuntimeProbe {
    let raw = custom_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind.default_base_url());
    let base_url = match validate_loopback_base_url(raw) {
        Ok(u) => u,
        Err(err) => {
            return LocalRuntimeProbe {
                id: kind.id().into(),
                name: kind.name().into(),
                base_url: kind.default_base_url().into(),
                online: false,
                models: Vec::new(),
                error: Some(err),
            };
        }
    };

    let endpoint = match kind {
        LocalRuntimeKind::Ollama => format!("{base_url}/api/tags"),
        LocalRuntimeKind::LmStudio => format!("{base_url}/v1/models"),
    };

    let client = match reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return LocalRuntimeProbe {
                id: kind.id().into(),
                name: kind.name().into(),
                base_url,
                online: false,
                models: Vec::new(),
                error: Some(e.to_string()),
            };
        }
    };

    match client.get(&endpoint).send() {
        Ok(resp) if resp.status().is_success() => {
            let body = resp.text().unwrap_or_default();
            let parsed = match kind {
                LocalRuntimeKind::Ollama => parse_ollama_tags(&body),
                LocalRuntimeKind::LmStudio => parse_openai_models(&body),
            };
            match parsed {
                Ok(models) => LocalRuntimeProbe {
                    id: kind.id().into(),
                    name: kind.name().into(),
                    base_url,
                    online: true,
                    models,
                    error: None,
                },
                Err(e) => LocalRuntimeProbe {
                    id: kind.id().into(),
                    name: kind.name().into(),
                    base_url,
                    online: false,
                    models: Vec::new(),
                    error: Some(e),
                },
            }
        }
        Ok(resp) => LocalRuntimeProbe {
            id: kind.id().into(),
            name: kind.name().into(),
            base_url,
            online: false,
            models: Vec::new(),
            error: Some(format!("{} returned HTTP {}", kind.name(), resp.status())),
        },
        Err(_) => LocalRuntimeProbe {
            id: kind.id().into(),
            name: kind.name().into(),
            base_url,
            online: false,
            models: Vec::new(),
            error: Some(format!("{} not detected on localhost", kind.name())),
        },
    }
}

/// Streams a chat completion from a localhost Ollama or LM Studio runtime via OpenAI-compatible SSE.
pub fn chat_local_runtime(
    kind: LocalRuntimeKind,
    base_url: &str,
    model: &str,
    messages: &[Message],
    opts: GenOptions,
    stop: &StopFlag,
    on_token: &mut dyn FnMut(&str),
) -> Result<String, RouterError> {
    let base = validate_loopback_base_url(base_url).map_err(RouterError::LocalUnavailable)?;
    let model = model.trim();
    if model.is_empty() {
        return Err(RouterError::LocalUnavailable(format!(
            "Choose or discover a model in {} first.",
            kind.name()
        )));
    }
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| RouterError::LocalUnavailable(e.to_string()))?;

    let virtual_provider = Provider {
        id: kind.id(),
        name: kind.name(),
        wire: Wire::OpenAiCompatible,
        base_url: "",
        default_model: "",
        presets: &[],
        key_url: "",
        free: true,
        note: "",
    };
    let body = request_body(&virtual_provider, model, messages, opts);
    let url = format!("{base}/v1/chat/completions");
    let resp = client
        .post(&url)
        .bearer_auth(kind.id())
        .header("Accept", "text/event-stream")
        .json(&body)
        .send()
        .map_err(|e| {
            RouterError::LocalUnavailable(format!("Could not reach {} at {base}: {e}", kind.name()))
        })?;

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().unwrap_or_default();
        let why = error_message(&text).unwrap_or_else(|| text.chars().take(200).collect());
        return Err(RouterError::LocalUnavailable(format!(
            "{} answered {status}: {why}",
            kind.name()
        )));
    }

    let mut full = String::new();
    let mut in_think = false;
    for line in BufReader::new(resp).lines() {
        if stop.is_stopped() {
            return Err(RouterError::Cancelled);
        }
        let line = line.map_err(|e| {
            RouterError::LocalUnavailable(format!("{} stream broke: {e}", kind.name()))
        })?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }
        if let Some(r) = reasoning_delta_text(Wire::OpenAiCompatible, data) {
            if !in_think {
                in_think = true;
                full.push_str("<think>\n");
                on_token("<think>\n");
            }
            full.push_str(&r);
            on_token(&r);
        }
        if let Some(t) = delta_text(Wire::OpenAiCompatible, data) {
            if in_think {
                in_think = false;
                full.push_str("\n</think>\n");
                on_token("\n</think>\n");
            }
            full.push_str(&t);
            on_token(&t);
        } else if data.contains("\"error\"") {
            if let Some(why) = error_message(data) {
                return Err(RouterError::LocalUnavailable(format!(
                    "{}: {why}",
                    kind.name()
                )));
            }
        }
    }
    if in_think {
        full.push_str("\n</think>\n");
        on_token("\n</think>\n");
    }
    if full.trim().is_empty() {
        return Err(RouterError::LocalUnavailable(format!(
            "{} returned an empty reply.",
            kind.name()
        )));
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_strictly_loopback_urls_and_blocks_remote_hosts() {
        assert_eq!(
            validate_loopback_base_url("http://127.0.0.1:11434/").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            validate_loopback_base_url("http://localhost:1234").unwrap(),
            "http://localhost:1234"
        );
        assert_eq!(
            validate_loopback_base_url("http://[::1]:11434").unwrap(),
            "http://[::1]:11434"
        );
        assert!(validate_loopback_base_url("https://api.openai.com/v1").is_err());
        assert!(validate_loopback_base_url("http://192.168.1.50:11434").is_err());
        assert!(validate_loopback_base_url("ftp://127.0.0.1:11434").is_err());
        assert!(validate_loopback_base_url("").is_err());
    }

    #[test]
    fn parses_ollama_tags_and_lmstudio_models_cleanly() {
        let ollama_json = r#"{"models":[{"name":"llama3.2:latest"},{"name":"qwen2.5-coder:7b"},{"name":"llama3.2:latest"}]}"#;
        assert_eq!(
            parse_ollama_tags(ollama_json).unwrap(),
            vec!["llama3.2:latest", "qwen2.5-coder:7b"]
        );

        let lm_json = r#"{"object":"list","data":[{"id":"qwen2.5-7b-instruct"},{"id":"deepseek-r1-distill-qwen-7b"}]}"#;
        assert_eq!(
            parse_openai_models(lm_json).unwrap(),
            vec!["qwen2.5-7b-instruct", "deepseek-r1-distill-qwen-7b"]
        );
    }
}
