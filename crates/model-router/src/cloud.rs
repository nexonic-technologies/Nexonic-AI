//! Cloud providers: OpenAI-compatible chat completions (OpenRouter, OpenAI,
//! Google Gemini, DeepSeek) and Anthropic messages, both streamed as
//! server-sent events.

use crate::{split_data_url, GenOptions, Message, Provider, Role, RouterError, StopFlag, Wire};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::time::Duration;

/// Request body for a provider. Kept separate from the network call so it can be tested.
pub fn request_body(p: &Provider, model: &str, messages: &[Message], opts: GenOptions) -> Value {
    match p.wire {
        Wire::OpenAiCompatible => {
            let msgs: Vec<Value> = messages
                .iter()
                .map(|m| json!({ "role": m.role.as_str(), "content": openai_content(m) }))
                .collect();
            let mut body = json!({
                "model": model,
                "messages": msgs,
                "stream": true,
                "temperature": opts.temperature,
            });
            // OpenAI's current models take max_completion_tokens; the others max_tokens.
            let key = if p.id == "openai" {
                "max_completion_tokens"
            } else {
                "max_tokens"
            };
            body[key] = json!(opts.max_tokens);
            body
        }
        Wire::Anthropic => {
            let system: Vec<&str> = messages
                .iter()
                .filter(|m| m.role == Role::System)
                .map(|m| m.content.as_str())
                .collect();
            let msgs: Vec<Value> = messages
                .iter()
                .filter(|m| m.role != Role::System)
                .map(|m| json!({ "role": m.role.as_str(), "content": anthropic_content(m) }))
                .collect();
            let mut body = json!({
                "model": model,
                "max_tokens": opts.max_tokens,
                "messages": msgs,
                "stream": true,
                "temperature": opts.temperature,
            });
            if !system.is_empty() {
                body["system"] = json!(system.join("\n\n"));
            }
            body
        }
    }
}

/// Plain text, or text plus pictures in the OpenAI format.
fn openai_content(m: &Message) -> Value {
    if m.images.is_empty() {
        return json!(m.content);
    }
    let mut parts = vec![json!({ "type": "text", "text": m.content })];
    parts.extend(
        m.images
            .iter()
            .filter(|url| split_data_url(url).is_some())
            .map(|url| json!({ "type": "image_url", "image_url": { "url": url } })),
    );
    json!(parts)
}

/// Plain text, or pictures then text in the Anthropic format.
fn anthropic_content(m: &Message) -> Value {
    if m.images.is_empty() {
        return json!(m.content);
    }
    let mut parts: Vec<Value> = m
        .images
        .iter()
        .filter_map(|url| split_data_url(url))
        .map(|(media, data)| json!({ "type": "image", "source": { "type": "base64", "media_type": media, "data": data } }))
        .collect();
    parts.push(json!({ "type": "text", "text": m.content }));
    json!(parts)
}

/// Text carried by one SSE `data:` payload, if any.
pub fn delta_text(wire: Wire, data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    let text = match wire {
        Wire::OpenAiCompatible => v.pointer("/choices/0/delta/content")?.as_str()?,
        Wire::Anthropic => {
            if v.get("type")?.as_str()? != "content_block_delta" {
                return None;
            }
            v.pointer("/delta/text")?.as_str()?
        }
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// Reasoning/thinking text carried by one SSE `data:` payload, if any
/// (DeepSeek Reasoner, OpenRouter reasoning streams, Anthropic thinking blocks).
pub fn reasoning_delta_text(wire: Wire, data: &str) -> Option<String> {
    let v: Value = serde_json::from_str(data).ok()?;
    let text = match wire {
        Wire::OpenAiCompatible => v
            .pointer("/choices/0/delta/reasoning_content")
            .or_else(|| v.pointer("/choices/0/delta/reasoning"))?
            .as_str()?,
        Wire::Anthropic => {
            if v.get("type")?.as_str()? != "content_block_delta" {
                return None;
            }
            if v.pointer("/delta/type")?.as_str()? != "thinking_delta" {
                return None;
            }
            v.pointer("/delta/thinking")?.as_str()?
        }
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// The provider's own error message from an error body or SSE error event.
pub fn error_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/message")
        .or_else(|| v.get("message"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Removes `temperature` when that is what the provider refused. True when it is worth
/// asking again.
fn drop_temperature(status: u16, answer: &str, body: &mut Value) -> bool {
    matches!(status, 400 | 422)
        && answer.to_ascii_lowercase().contains("temperature")
        && body
            .as_object_mut()
            .is_some_and(|b| b.remove("temperature").is_some())
}

fn refusal(p: &Provider, status: reqwest::StatusCode, text: &str) -> RouterError {
    let why = error_message(text).unwrap_or_else(|| text.chars().take(240).collect());
    let message = format!("{} answered {status}: {why}", p.name);
    if status.as_u16() == 429 {
        RouterError::RateLimited(message)
    } else {
        RouterError::Provider(message)
    }
}

/// Streams a reply from a cloud provider. Returns the full text.
pub fn chat(
    p: &Provider,
    key: &str,
    model: &str,
    messages: &[Message],
    opts: GenOptions,
    stop: &StopFlag,
    on_token: &mut dyn FnMut(&str),
) -> Result<String, RouterError> {
    if key.trim().is_empty() {
        return Err(RouterError::MissingKey(p.name.to_string()));
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| RouterError::Provider(format!("Could not start the network client: {e}")))?;

    let mut body = request_body(p, model, messages, opts);
    let send = |body: &Value| {
        let req = match p.wire {
            Wire::OpenAiCompatible => client
                .post(format!("{}/chat/completions", p.base_url))
                .bearer_auth(key.trim())
                .header("HTTP-Referer", "https://nexonictechnologies.com")
                .header("X-Title", "Nexonic AI"),
            Wire::Anthropic => client
                .post(format!("{}/v1/messages", p.base_url))
                .header("x-api-key", key.trim())
                .header("anthropic-version", "2023-06-01"),
        };
        req.header("Accept", "text/event-stream")
            .json(body)
            .send()
            .map_err(|e| RouterError::Provider(format!("{} could not be reached: {e}", p.name)))
    };
    let first = send(&body)?;
    let resp = if first.status().is_success() {
        first
    } else {
        let status = first.status();
        let text = first.text().unwrap_or_default();
        // Newer reasoning models only take their own temperature: ask again without it.
        if !drop_temperature(status.as_u16(), &text, &mut body) {
            return Err(refusal(p, status, &text));
        }
        let second = send(&body)?;
        if !second.status().is_success() {
            let status = second.status();
            return Err(refusal(p, status, &second.text().unwrap_or_default()));
        }
        second
    };

    let mut full = String::new();
    let mut in_think = false;
    for line in BufReader::new(resp).lines() {
        if stop.is_stopped() {
            return Err(RouterError::Cancelled);
        }
        let line =
            line.map_err(|e| RouterError::Provider(format!("{} stream broke: {e}", p.name)))?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }
        if let Some(r) = reasoning_delta_text(p.wire, data) {
            if !in_think {
                in_think = true;
                full.push_str("<think>\n");
                on_token("<think>\n");
            }
            full.push_str(&r);
            on_token(&r);
        }
        if let Some(t) = delta_text(p.wire, data) {
            if in_think {
                in_think = false;
                full.push_str("\n</think>\n");
                on_token("\n</think>\n");
            }
            full.push_str(&t);
            on_token(&t);
        } else if data.contains("\"error\"") {
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if v.pointer("/error/code").and_then(|c| c.as_u64()) == Some(429) {
                    return Err(RouterError::RateLimited(p.name.into()));
                }
            }
            if let Some(why) = error_message(data) {
                return Err(RouterError::Provider(format!("{}: {why}", p.name)));
            }
        }
    }
    if in_think {
        full.push_str("\n</think>\n");
        on_token("\n</think>\n");
    }
    if full.trim().is_empty() {
        return Err(RouterError::Provider(format!(
            "{} returned an empty reply.",
            p.name
        )));
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider;

    fn msgs() -> Vec<Message> {
        vec![
            Message::new(Role::System, "You are Nexo."),
            Message::new(Role::User, "Hello"),
        ]
    }

    #[test]
    fn openai_compatible_body_keeps_system_message() {
        let p = provider("openrouter").unwrap();
        let b = request_body(p, "openrouter/free", &msgs(), GenOptions::default());
        assert_eq!(b["model"], "openrouter/free");
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["max_tokens"], 700);
        assert_eq!(b["stream"], true);
    }

    #[test]
    fn temperature_is_dropped_only_when_the_provider_refuses_it() {
        let p = provider("openai").unwrap();
        let mut b = request_body(p, "gpt-6-luna", &msgs(), GenOptions::default());
        let no = r#"{"error":{"message":"Unsupported value: 'temperature' does not support 0.7 with this model."}}"#;
        assert!(!drop_temperature(401, no, &mut b));
        assert!(!drop_temperature(400, "model not found", &mut b));
        assert!(b.get("temperature").is_some());
        assert!(drop_temperature(400, no, &mut b));
        assert!(b.get("temperature").is_none());
        // Refused again: no endless retries.
        assert!(!drop_temperature(400, no, &mut b));
    }

    #[test]
    fn openai_uses_max_completion_tokens() {
        let p = provider("openai").unwrap();
        let b = request_body(p, "gpt-6-luna", &msgs(), GenOptions::default());
        assert!(b.get("max_tokens").is_none());
        assert_eq!(b["max_completion_tokens"], 700);
    }

    #[test]
    fn gemini_uses_openai_compatible_chat_completions() {
        let p = provider("gemini").unwrap();
        let b = request_body(p, p.default_model, &msgs(), GenOptions::default());
        assert_eq!(b["model"], "gemini-2.5-flash");
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["max_tokens"], 700);
        assert_eq!(b["stream"], true);
    }

    #[test]
    fn pictures_go_in_each_providers_format() {
        let msgs = vec![Message::new(Role::User, "What is this?")
            .with_images(vec!["data:image/jpeg;base64,QUJD".into()])];
        let o = request_body(
            crate::provider("openai").unwrap(),
            "gpt-4o",
            &msgs,
            GenOptions::default(),
        );
        assert_eq!(o["messages"][0]["content"][0]["text"], "What is this?");
        assert_eq!(
            o["messages"][0]["content"][1]["image_url"]["url"],
            "data:image/jpeg;base64,QUJD"
        );
        let a = request_body(
            crate::provider("anthropic").unwrap(),
            "claude-sonnet-4-5",
            &msgs,
            GenOptions::default(),
        );
        assert_eq!(
            a["messages"][0]["content"][0]["source"]["media_type"],
            "image/jpeg"
        );
        assert_eq!(a["messages"][0]["content"][0]["source"]["data"], "QUJD");
        assert_eq!(a["messages"][0]["content"][1]["text"], "What is this?");
        let plain = request_body(
            crate::provider("openai").unwrap(),
            "gpt-4o",
            &[Message::new(Role::User, "hi")],
            GenOptions::default(),
        );
        assert_eq!(plain["messages"][0]["content"], "hi");
    }

    #[test]
    fn anthropic_body_moves_system_to_top_level() {
        let p = provider("anthropic").unwrap();
        let b = request_body(p, "claude-haiku-5-5", &msgs(), GenOptions::default());
        assert_eq!(b["system"], "You are Nexo.");
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
        assert_eq!(b["messages"][0]["role"], "user");
    }

    #[test]
    fn parses_stream_deltas() {
        assert_eq!(
            delta_text(
                Wire::OpenAiCompatible,
                r#"{"choices":[{"delta":{"content":"Hi"}}]}"#
            ),
            Some("Hi".into())
        );
        assert_eq!(
            delta_text(Wire::OpenAiCompatible, r#"{"choices":[{"delta":{}}]}"#),
            None
        );
        assert_eq!(
            delta_text(
                Wire::Anthropic,
                r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"Yo"}}"#
            ),
            Some("Yo".into())
        );
        assert_eq!(
            delta_text(Wire::Anthropic, r#"{"type":"message_start"}"#),
            None
        );
        assert_eq!(
            reasoning_delta_text(
                Wire::OpenAiCompatible,
                r#"{"choices":[{"delta":{"reasoning_content":"Check step 1"}}]}"#
            ),
            Some("Check step 1".into())
        );
        assert_eq!(
            reasoning_delta_text(
                Wire::Anthropic,
                r#"{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"Verify input"}}"#
            ),
            Some("Verify input".into())
        );
    }

    #[test]
    fn reads_provider_error_messages() {
        assert_eq!(
            error_message(r#"{"error":{"message":"Invalid API key"}}"#),
            Some("Invalid API key".into())
        );
        assert_eq!(error_message("not json"), None);
    }

    #[test]
    fn empty_key_is_refused_without_network() {
        let p = provider("openrouter").unwrap();
        let err = chat(
            p,
            "  ",
            "m",
            &msgs(),
            GenOptions::default(),
            &StopFlag::default(),
            &mut |_| {},
        );
        assert_eq!(err, Err(RouterError::MissingKey("OpenRouter".into())));
    }
}
