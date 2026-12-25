//! Listening on Windows (M118) with the system's own speech recognition.
//!
//! The web view's recognition, used before, does not answer reliably inside an app. Windows uses
//! Microsoft's online service for dictation and asks for it in its own privacy settings; the
//! interface says so.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::ipc::Channel;
use tauri::AppHandle;
use windows::core::{Ref, Result, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionCompletedEventArgs,
    SpeechContinuousRecognitionResultGeneratedEventArgs, SpeechContinuousRecognitionSession,
    SpeechRecognitionConfidence, SpeechRecognitionHypothesisGeneratedEventArgs,
    SpeechRecognitionResultStatus, SpeechRecognitionScenario, SpeechRecognitionTopicConstraint,
    SpeechRecognizer, SpeechRecognizerState, SpeechRecognizerStateChangedEventArgs,
};

use crate::listen::{ListenEvent, ListenLocale, ListenStatus};

pub const NOTE: &str = "Windows recognises speech with Microsoft's online service while the microphone is on. It has to be allowed in Windows Settings › Privacy & security › Speech.";

enum Say {
    Stop,
    Cancel,
    /// The recogniser ended by itself; the text says why when that was a problem.
    Over(Option<String>),
}

static NOW: Mutex<Option<(u64, Sender<Say>)>> = Mutex::new(None);

fn tell(what: Say) {
    let now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, to)) = now.as_ref() {
        let _ = to.send(what);
    }
}

pub fn stop() {
    tell(Say::Stop);
}

pub fn cancel() {
    tell(Say::Cancel);
}

fn languages() -> Result<(Vec<ListenLocale>, Vec<String>)> {
    let mut all = Vec::new();
    for l in SpeechRecognizer::SupportedTopicLanguages()? {
        all.push(ListenLocale {
            id: l.LanguageTag()?.to_string_lossy(),
            name: l.DisplayName()?.to_string_lossy(),
            on_device: true,
        });
    }
    let first = SpeechRecognizer::SystemSpeechLanguage()
        .and_then(|l| l.LanguageTag())
        .map(|t| vec![t.to_string_lossy()])
        .unwrap_or_default();
    Ok((all, first))
}

pub fn status() -> ListenStatus {
    match languages() {
        Ok((locales, preferred)) if !locales.is_empty() => ListenStatus {
            available: true,
            reason: None,
            note: Some(NOTE.into()),
            speech: "windows".into(),
            microphone: "prompt".into(),
            locales,
            preferred,
        },
        _ => ListenStatus {
            reason: Some("Windows has no speech language installed. Add one in Settings › Time & language › Speech.".into()),
            ..Default::default()
        },
    }
}

fn why(e: &windows::core::Error) -> String {
    match e.code().0 as u32 {
        // The user has not agreed to online speech recognition.
        0x8004_5509 => "Turn on “Online speech recognition” in Windows Settings › Privacy & security › Speech, then try again.".into(),
        0x8007_0005 => "Windows does not let this app use the microphone. Allow it in Settings › Privacy & security › Microphone.".into(),
        _ => format!("Windows could not start listening: {}", e.message()),
    }
}

/// Starts listening; events go to `on_event` until `End`. Returns at once.
pub fn start(app: AppHandle, locale: String, on_event: Channel<ListenEvent>) {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = channel();
    if let Some((_, old)) = NOW
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace((id, tx.clone()))
    {
        let _ = old.send(Say::Cancel);
    }
    std::thread::spawn(move || {
        let said = Arc::new(Mutex::new(String::new()));
        let run = || -> Result<Option<String>> {
            let (rec, session) = open(&locale, &on_event, &said, &tx)?;
            session.StartAsync()?.join()?;
            let _ = on_event.send(ListenEvent::Ready { locale });
            let end = rx.recv().unwrap_or(Say::Cancel);
            let text = match end {
                Say::Cancel => {
                    let _ = session.CancelAsync().and_then(|a| a.join());
                    None
                }
                Say::Stop => {
                    // Lets Windows finish the last words.
                    let _ = session.StopAsync().and_then(|a| a.join());
                    std::thread::sleep(Duration::from_millis(150));
                    Some(String::new())
                }
                Say::Over(problem) => Some(problem.unwrap_or_default()),
            };
            drop((session, rec));
            Ok(text)
        };
        match run() {
            Ok(None) => {}
            Ok(Some(problem)) => {
                let text = said.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if !text.is_empty() {
                    let _ = on_event.send(ListenEvent::Final { text });
                } else if !problem.is_empty() {
                    let _ = on_event.send(ListenEvent::Error {
                        message: problem,
                        code: None,
                    });
                }
            }
            Err(e) => {
                let _ = on_event.send(ListenEvent::Error {
                    message: why(&e),
                    code: Some(format!("{:#x}", e.code().0)),
                });
            }
        }
        let _ = on_event.send(ListenEvent::End);
        let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
        if now.as_ref().is_some_and(|(n, _)| *n == id) {
            *now = None;
            drop(now);
            crate::wake::resume(&app);
        }
    });
}

fn open(
    locale: &str,
    on_event: &Channel<ListenEvent>,
    said: &Arc<Mutex<String>>,
    tx: &Sender<Say>,
) -> Result<(SpeechRecognizer, SpeechContinuousRecognitionSession)> {
    let language = Language::CreateLanguage(&HSTRING::from(locale.replace('_', "-")))?;
    let rec = SpeechRecognizer::Create(&language)?;
    let anything = SpeechRecognitionTopicConstraint::Create(
        SpeechRecognitionScenario::Dictation,
        &HSTRING::from("dictation"),
    )?;
    rec.Constraints()?.Append(&anything)?;
    rec.CompileConstraintsAsync()?.join()?;

    let (out, so_far) = (on_event.clone(), said.clone());
    rec.HypothesisGenerated(&TypedEventHandler::new(
        move |_, args: Ref<'_, SpeechRecognitionHypothesisGeneratedEventArgs>| {
            let args = args.ok()?;
            let new = args.Hypothesis()?.Text()?.to_string_lossy();
            let before = so_far.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let _ = out.send(ListenEvent::Partial {
                text: format!("{before} {new}").trim().to_string(),
            });
            Ok(())
        },
    ))?;
    let out = on_event.clone();
    rec.StateChanged(&TypedEventHandler::new(
        move |_, args: Ref<'_, SpeechRecognizerStateChangedEventArgs>| {
            let args = args.ok()?;
            // Windows tells only that there is sound or speech, not how loud it is.
            let value = match args.State()? {
                SpeechRecognizerState::SpeechDetected => 0.7,
                SpeechRecognizerState::SoundStarted => 0.35,
                _ => 0.05,
            };
            let _ = out.send(ListenEvent::Level { value });
            Ok(())
        },
    ))?;

    let session = rec.ContinuousRecognitionSession()?;
    let (out, so_far) = (on_event.clone(), said.clone());
    session.ResultGenerated(&TypedEventHandler::new(
        move |_, args: Ref<'_, SpeechContinuousRecognitionResultGeneratedEventArgs>| {
            let args = args.ok()?;
            let result = args.Result()?;
            if result.Confidence()? == SpeechRecognitionConfidence::Rejected {
                return Ok(());
            }
            let new = result.Text()?.to_string_lossy();
            let text = {
                let mut all = so_far.lock().unwrap_or_else(|e| e.into_inner());
                *all = format!("{all} {new}").trim().to_string();
                all.clone()
            };
            let _ = out.send(ListenEvent::Partial { text });
            Ok(())
        },
    ))?;
    let tx = tx.clone();
    session.Completed(&TypedEventHandler::new(
        move |_, args: Ref<'_, SpeechContinuousRecognitionCompletedEventArgs>| {
            let args = args.ok()?;
            let problem = match args.Status()? {
                SpeechRecognitionResultStatus::NetworkFailure => {
                    Some("Windows' speech service cannot be reached. Is this computer online?")
                }
                SpeechRecognitionResultStatus::MicrophoneUnavailable => {
                    Some("No microphone was found.")
                }
                SpeechRecognitionResultStatus::AudioQualityFailure => {
                    Some("The microphone is too quiet or too noisy to understand.")
                }
                _ => None,
            };
            let _ = tx.send(Say::Over(problem.map(str::to_string)));
            Ok(())
        },
    ))?;
    Ok((rec, session))
}
