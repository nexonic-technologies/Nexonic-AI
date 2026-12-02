//! Offline evaluation suite covering bilingual speech preparation quality
//! (`speech_prep::prepare_for_supertonic`) and personalization guardrails
//! (`personalize::validate`).

#[cfg(test)]
mod tests {
    use crate::personalize::{validate, Personalization};
    use crate::speech_prep::prepare_for_supertonic;

    #[test]
    fn eval_speech_prep_english_and_urdu_accuracy() {
        let (en_text, en_lang) = prepare_for_supertonic(
            "Hello Sharee! Check **this** link: https://nexonictechnologies.com",
        );
        assert!(
            !en_text.contains("https://") && !en_text.contains("**"),
            "Markdown or URL leaked into English speech output: {en_text:?}"
        );
        assert_eq!(en_lang, "en");

        let (ur_text, ur_lang) = prepare_for_supertonic("السلام علیکم دوست، آج موسم کیسا ہے؟");
        assert!(!ur_text.trim().is_empty());
        assert_eq!(ur_lang, "hi");

        let (ro_text, ro_lang) =
            prepare_for_supertonic("Haan bilkul, aaj hum yeh kaam aaram se kar lete hain.");
        assert!(!ro_text.trim().is_empty());
        assert_eq!(ro_lang, "hi");
    }

    #[test]
    fn eval_personalization_validation_and_bounds() {
        let valid = validate(Personalization {
            assistant_name: String::new(),
            user_name: "  Shahrukh  \n ".into(),
            workspace_title: "   ".into(),
            accent: " AURORA ".into(),
            default_mode: " Create ".into(),
        })
        .expect("valid input normalizes cleanly");
        assert_eq!(valid.user_name, "Shahrukh");
        assert_eq!(valid.workspace_title, "My Intelligence Environment");
        assert_eq!(valid.accent, "aurora");
        assert_eq!(valid.default_mode, "create");

        assert!(validate(Personalization {
            accent: "unknown".into(),
            ..Personalization::default()
        })
        .is_err());

        assert!(validate(Personalization {
            user_name: "x".repeat(41),
            ..Personalization::default()
        })
        .is_err());
    }
}
