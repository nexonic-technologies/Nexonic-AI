//! nexonic-voice: Sharee's and Nexa's natural voices, on the Mac.
//!
//! Kokoro-82M (Apache-2.0) run by sherpa-onnx (Apache-2.0) with espeak-ng
//! phonemes. The model stays loaded; the app sends one sentence per line and
//! gets the sentence back as a WAV file (base64), so speech starts quickly and
//! nothing leaves the Mac.
//!
//!   nexonic-voice <model-dir>     then, per line on stdin:
//!       {"id":1,"text":"Hello.","voice":16,"speed":1.0}
//!   answers, per line on stdout:
//!       {"type":"ready","voices":54}
//!       {"id":1,"type":"audio","wav":"<base64>","seconds":1.2}
//!       {"id":1,"type":"error","message":"…"}

use std::io::{BufRead, Write};

use base64::Engine;
use serde::Deserialize;
use sherpa_rs::tts::{KokoroTts, KokoroTtsConfig};

#[derive(Deserialize)]
struct Ask {
    id: u64,
    text: String,
    voice: i32,
    #[serde(default = "one")]
    speed: f32,
}

fn one() -> f32 {
    1.0
}

/// 16-bit mono WAV.
fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

fn say(out: &mut impl Write, v: serde_json::Value) {
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let p = |f: &str| format!("{dir}/{f}");
    for f in ["model.int8.onnx", "voices.bin", "tokens.txt"] {
        if !std::path::Path::new(&p(f)).is_file() {
            println!("{}", serde_json::json!({"type":"error","message":format!("The voice model is missing ({f}).")}));
            std::process::exit(1);
        }
    }
    let threads = std::thread::available_parallelism().map(|n| n.get().min(4) as i32).unwrap_or(2);
    let mut tts = KokoroTts::new(KokoroTtsConfig {
        model: p("model.int8.onnx"),
        voices: p("voices.bin"),
        tokens: p("tokens.txt"),
        data_dir: p("espeak-ng-data"),
        dict_dir: p("dict"),
        lexicon: format!("{},{}", p("lexicon-us-en.txt"), p("lexicon-zh.txt")),
        length_scale: 1.0,
        onnx_config: sherpa_rs::OnnxConfig { num_threads: threads, ..Default::default() },
        ..Default::default()
    });
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    say(&mut out, serde_json::json!({"type":"ready","voices":54}));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(ask) = serde_json::from_str::<Ask>(&line) else { continue };
        let text: String = ask.text.chars().take(1_000).collect();
        if text.trim().is_empty() || !(0..54).contains(&ask.voice) {
            say(&mut out, serde_json::json!({"id":ask.id,"type":"error","message":"nothing to say"}));
            continue;
        }
        match tts.create(&text, ask.voice, ask.speed.clamp(0.7, 1.4)) {
            Ok(audio) => {
                let bytes = wav(&audio.samples, audio.sample_rate as u32);
                let seconds = audio.samples.len() as f32 / audio.sample_rate.max(1) as f32;
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                say(&mut out, serde_json::json!({"id":ask.id,"type":"audio","wav":b64,"seconds":seconds}));
            }
            Err(e) => say(&mut out, serde_json::json!({"id":ask.id,"type":"error","message":e.to_string()})),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn wav_header_is_valid() {
        let w = super::wav(&[0.0, 0.5, -0.5, 1.0], 24_000);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 24_000);
        assert_eq!(w.len(), 44 + 8);
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), 16383);
    }
}
