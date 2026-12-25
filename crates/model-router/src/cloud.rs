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
            if opts.quick {
                // Models without thinking refuse this one, then it is left out (adapt).
                match p.id {
                    "openrouter" => body["reasoning"] = json!({ "effort": "low" }),
                    "openai" | "gemini" => body["reasoning_effort"] = json!("low"),
                    _ => {}
                }
            }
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

/// Whether this SSE payload says the reply ended at the length limit.
pub fn ended_at_limit(data: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(data) else {
        return false;
    };
    let why = v
        .pointer("/choices/0/finish_reason")
        .or_else(|| v.pointer("/delta/stop_reason"))
        .and_then(Value::as_str);
    matches!(why, Some("length" | "max_tokens"))
}

/// The provider's own error message from an error body or SSE error event.
pub fn error_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/message")
        .or_else(|| v.get("message"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Changes what the provider refused: its own `temperature`, or a shorter answer for models (and
/// credit balances) that do not allow a long one. True when it is worth asking again.
fn adapt(status: u16, answer: &str, body: &mut Value) -> bool {
    if !matches!(status, 400 | 402 | 422) {
        return false;
    }
    let said = answer.to_ascii_lowercase();
    let Some(b) = body.as_object_mut() else {
        return false;
    };
    if ["reasoning", "thinking", "effort"]
        .iter()
        .any(|w| said.contains(w))
    {
        let had = b.remove("reasoning_effort").is_some() | b.remove("reasoning").is_some();
        if had {
            return true;
        }
    }
    if said.contains("temperature") {
        return b.remove("temperature").is_some();
    }
    if [
        "max_tokens",
        "max_completion_tokens",
        "max tokens",
        "output tokens",
        "can only afford",
    ]
    .iter()
    .any(|w| said.contains(w))
    {
        for key in ["max_tokens", "max_completion_tokens"] {
            if let Some(now) = b.get(key).and_then(Value::as_u64).filter(|n| *n > 1_024) {
                b.insert(key.into(), json!(if now > 4_096 { 4_096 } else { 1_024 }));
                return true;
            }
        }
    }
    false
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
        .timeout(Duration::from_secs(600))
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
    let mut resp = send(&body)?;
    // Newer reasoning models only take their own temperature, some allow less text: ask again.
    let mut tries = 0;
    while !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        tries += 1;
        if tries > 4 || !adapt(status.as_u16(), &text, &mut body) {
            return Err(refusal(p, status, &text));
        }
        resp = send(&body)?;
    }

    let mut out = Written::new(on_token);
    for line in BufReader::new(resp).lines() {
        if stop.is_stopped() {
            return Err(RouterError::Cancelled);
        }
        let line =
            line.map_err(|e| RouterError::Provider(format!("{} stream broke: {e}", p.name)))?;
        match out.event(p.wire, &line, stop) {
            Next::More => {}
            Next::End => break,
            Next::Busy => return Err(RouterError::RateLimited(p.name.into())),
            Next::Failed(why) => {
                return Err(RouterError::Provider(format!("{}: {why}", p.name)));
            }
        }
    }
    out.finish()
        .ok_or_else(|| RouterError::Provider(format!("{} returned an empty reply.", p.name)))
}

pub(crate) enum Next {
    More,
    End,
    Busy,
    Failed(String),
}

/// A reply as it arrives: thoughts go between `<think>` tags, and every piece is passed on.
pub(crate) struct Written<'a> {
    full: String,
    thinking: bool,
    on_token: &'a mut dyn FnMut(&str),
}

impl<'a> Written<'a> {
    pub(crate) fn new(on_token: &'a mut dyn FnMut(&str)) -> Self {
        Self {
            full: String::new(),
            thinking: false,
            on_token,
        }
    }

    fn add(&mut self, t: &str) {
        self.full.push_str(t);
        (self.on_token)(t);
    }

    pub(crate) fn thought(&mut self, t: &str) {
        if !std::mem::replace(&mut self.thinking, true) {
            self.add("<think>\n");
        }
        self.add(t);
    }

    pub(crate) fn text(&mut self, t: &str) {
        if std::mem::take(&mut self.thinking) {
            self.add("\n</think>\n");
        }
        self.add(t);
    }

    /// One line of a server-sent stream.
    pub(crate) fn event(&mut self, wire: Wire, line: &str, stop: &StopFlag) -> Next {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            return Next::More;
        };
        if data == "[DONE]" {
            return Next::End;
        }
        if ended_at_limit(data) {
            stop.mark_cut();
        }
        if let Some(r) = reasoning_delta_text(wire, data) {
            self.thought(&r);
        }
        if let Some(t) = delta_text(wire, data) {
            self.text(&t);
        } else if data.contains("\"error\"") {
            let code = serde_json::from_str::<Value>(data)
                .ok()
                .and_then(|v| v.pointer("/error/code")?.as_u64());
            if code == Some(429) {
                return Next::Busy;
            }
            if let Some(why) = error_message(data) {
                return Next::Failed(why);
            }
        }
        Next::More
    }

    /// The whole reply; `None` when nothing came.
    pub(crate) fn finish(mut self) -> Option<String> {
        if std::mem::take(&mut self.thinking) {
            self.add("\n</think>\n");
        }
        (!self.full.trim().is_empty()).then_some(self.full)
    }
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
        assert_eq!(b["max_tokens"], GenOptions::LONG);
        assert_eq!(b["stream"], true);
    }

    #[test]
    fn temperature_is_dropped_only_when_the_provider_refuses_it() {
        let p = provider("openai").unwrap();
        let mut b = request_body(p, "gpt-6-luna", &msgs(), GenOptions::default());
        let no = r#"{"error":{"message":"Unsupported value: 'temperature' does not support 0.7 with this model."}}"#;
        assert!(!adapt(401, no, &mut b));
        assert!(!adapt(400, "model not found", &mut b));
        assert!(b.get("temperature").is_some());
        assert!(adapt(400, no, &mut b));
        assert!(b.get("temperature").is_none());
        // Refused again: no endless retries.
        assert!(!adapt(400, no, &mut b));
    }

    #[test]
    fn a_model_that_allows_less_text_is_asked_for_less() {
        let mut b = request_body(
            provider("anthropic").unwrap(),
            "small",
            &msgs(),
            GenOptions::default(),
        );
        let no = r#"{"error":{"message":"max_tokens: 8192 > 4096, which is the maximum"}}"#;
        assert!(adapt(400, no, &mut b));
        assert_eq!(b["max_tokens"], 4_096);
        assert!(adapt(402, "You can only afford 1500", &mut b));
        assert_eq!(b["max_tokens"], 1_024);
        assert!(!adapt(402, "You can only afford 10", &mut b));
        assert!(!adapt(402, "Payment required", &mut b));
    }

    #[test]
    fn small_steps_think_briefly_where_the_provider_knows_how() {
        let quick = GenOptions {
            quick: true,
            ..Default::default()
        };
        let ask = |id: &str, o| request_body(provider(id).unwrap(), "m", &msgs(), o);
        assert_eq!(ask("openai", quick)["reasoning_effort"], "low");
        assert_eq!(ask("openrouter", quick)["reasoning"]["effort"], "low");
        assert!(ask("anthropic", quick).get("reasoning_effort").is_none());
        assert!(ask("openai", GenOptions::default())
            .get("reasoning_effort")
            .is_none());
        // A model that does not think refuses it once, and is asked without.
        let mut b = ask("openai", quick);
        let no =
            r#"{"error":{"message":"Unrecognized request argument supplied: reasoning_effort"}}"#;
        assert!(adapt(400, no, &mut b));
        assert!(b.get("reasoning_effort").is_none());
        assert!(!adapt(400, no, &mut b));
    }

    #[test]
    fn a_reply_that_was_cut_is_noticed() {
        assert!(ended_at_limit(
            r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#
        ));
        assert!(ended_at_limit(
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#
        ));
        for fine in [
            r#"{"choices":[{"delta":{"content":"length"},"finish_reason":null}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
            "not json",
        ] {
            assert!(!ended_at_limit(fine), "{fine}");
        }
    }

    #[test]
    fn openai_uses_max_completion_tokens() {
        let p = provider("openai").unwrap();
        let b = request_body(p, "gpt-6-luna", &msgs(), GenOptions::default());
        assert!(b.get("max_tokens").is_none());
        assert_eq!(b["max_completion_tokens"], GenOptions::LONG);
    }

    #[test]
    fn gemini_uses_openai_compatible_chat_completions() {
        let p = provider("gemini").unwrap();
        let b = request_body(p, p.default_model, &msgs(), GenOptions::default());
        assert_eq!(b["model"], "gemini-2.5-flash");
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["max_tokens"], GenOptions::LONG);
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
