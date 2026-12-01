//! Speech preparation for Sharee and Nexa's on-device human voice.
//!
//! Keeps screen text untouched while cleaning markdown/code/links/emojis and
//! mapping Perso-Arabic Urdu (and clear Roman Urdu) into phonetic Devanagari
//! so Supertonic 3 (`lang = "hi"`) speaks everyday Pakistani Urdu naturally
//! alongside English (`lang = "en"`). Everything runs locally in microseconds.

/// Cleans markdown, code blocks, links, URLs, `ACTION:` directives and emojis
/// into natural spoken text before synthesis.
pub fn clean_for_speech(raw: &str) -> String {
    let mut lines = Vec::new();
    let mut in_fence = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.to_ascii_uppercase().starts_with("ACTION:") {
            continue;
        }
        let cleaned_line = strip_heading_or_bullet(trimmed);
        if !cleaned_line.is_empty() {
            lines.push(cleaned_line);
        }
    }

    let joined = lines.join(" ");
    let mut s = strip_inline_markdown(&joined);
    s = strip_urls(&s);
    s = strip_emojis(&s);
    s = normalize_punctuation(&s);
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_heading_or_bullet(line: &str) -> String {
    let l = line.trim_start();
    if l.starts_with('#') {
        return l.trim_start_matches('#').trim_start().to_string();
    }
    if let Some(rest) = l.strip_prefix("> ") {
        return rest.trim_start().to_string();
    }
    if let Some(rest) = l
        .strip_prefix("- ")
        .or_else(|| l.strip_prefix("* "))
        .or_else(|| l.strip_prefix("+ "))
    {
        return rest.trim_start().to_string();
    }
    let digits_end = l.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_end > 0 {
        let rest = &l[digits_end..];
        if let Some(after) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return after.trim_start().to_string();
        }
    }
    line.to_string()
}

fn strip_inline_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Image markdown ![alt](url) -> skipped
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(end_alt) = find_char(&chars, i + 2, ']') {
                if end_alt + 1 < chars.len() && chars[end_alt + 1] == '(' {
                    if let Some(end_url) = find_char(&chars, end_alt + 2, ')') {
                        i = end_url + 1;
                        continue;
                    }
                }
            }
        }
        // Link markdown [label](url) -> label
        if chars[i] == '[' {
            if let Some(end_lbl) = find_char(&chars, i + 1, ']') {
                if end_lbl + 1 < chars.len() && chars[end_lbl + 1] == '(' {
                    if let Some(end_url) = find_char(&chars, end_lbl + 2, ')') {
                        let label: String = chars[i + 1..end_lbl].iter().collect();
                        out.push_str(&label);
                        i = end_url + 1;
                        continue;
                    }
                }
            }
        }
        // Formatting delimiters: **, __, ~~, *, _, `
        if chars[i] == '`' || chars[i] == '*' || chars[i] == '~' {
            i += 1;
            continue;
        }
        if chars[i] == '_' {
            // Keep snake_case spacing clean while dropping __bold__ / _italic_.
            out.push(' ');
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn find_char(chars: &[char], from: usize, needle: char) -> Option<usize> {
    (from..chars.len()).find(|&idx| chars[idx] == needle)
}

fn strip_urls(s: &str) -> String {
    let mut out = Vec::new();
    for tok in s.split_whitespace() {
        if tok.starts_with("http://") || tok.starts_with("https://") {
            continue;
        }
        out.push(tok);
    }
    out.join(" ")
}

fn strip_emojis(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            let cp = c as u32;
            !((0x1F300..=0x1FAFF).contains(&cp)
                || (0x2600..=0x27BF).contains(&cp)
                || cp == 0xFE0F
                || cp == 0x200D)
        })
        .collect()
}

fn normalize_punctuation(s: &str) -> String {
    s.replace(['–', '—'], ", ")
        .replace('‑', "-")
        .replace(['\u{201C}', '\u{201D}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'")
        .replace("؟", "?")
        .replace("۔", ".")
        .replace("،", ",")
        .replace("؛", ";")
        .replace("e.g.,", "for example,")
        .replace("e.g.", "for example")
        .replace("i.e.,", "that is,")
        .replace("i.e.", "that is")
        .replace("etc.", "and so on.")
        .replace('@', " at ")
        .replace(
            ['[', ']', '|', '/', '\\', '#', '→', '←', '♥', '☆', '♡', '©'],
            " ",
        )
}

/// Converts cleaned conversation text into `(prepared_text, supertonic_lang)`.
///
/// Urdu script and unambiguous Roman Urdu are routed to `"hi"` with Devanagari
/// phonetics so Supertonic 3 pronounces Pakistani Urdu cleanly while keeping any
/// inline English words in Latin script. Regular English stays on `"en"`.
pub fn prepare_for_supertonic(raw: &str) -> (String, &'static str) {
    let cleaned = clean_for_speech(raw);
    if cleaned.is_empty() {
        return (String::new(), "en");
    }

    if cleaned.chars().any(is_perso_arabic) {
        let converted = convert_mixed_urdu_to_devanagari(&cleaned);
        return (finish_utterance(converted), "hi");
    }

    if cleaned.chars().any(is_devanagari) {
        return (finish_utterance(cleaned), "hi");
    }

    if looks_like_roman_urdu(&cleaned) {
        let converted = convert_roman_urdu_to_devanagari(&cleaned);
        return (finish_utterance(converted), "hi");
    }

    (finish_utterance(cleaned), "en")
}

fn finish_utterance(s: String) -> String {
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().to_string();
    if trimmed.is_empty() {
        return trimmed;
    }
    let last = trimmed.chars().last().unwrap_or('.');
    if matches!(last, '.' | '!' | '?' | ';' | ':' | ',' | '।' | '"' | '\'') {
        trimmed
    } else {
        format!("{trimmed}.")
    }
}

fn is_perso_arabic(c: char) -> bool {
    ('\u{0600}'..='\u{06FF}').contains(&c) || ('\u{0750}'..='\u{077F}').contains(&c)
}

fn is_devanagari(c: char) -> bool {
    ('\u{0900}'..='\u{097F}').contains(&c)
}

fn convert_mixed_urdu_to_devanagari(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut token = String::new();
    let flush = |tok: &mut String, dst: &mut String| {
        if tok.is_empty() {
            return;
        }
        if tok.chars().any(is_perso_arabic) {
            if let Some(exact) = urdu_word_to_devanagari(tok) {
                dst.push_str(exact);
            } else {
                dst.push_str(&transliterate_urdu_word(tok));
            }
        } else {
            dst.push_str(tok);
        }
        tok.clear();
    };

    for c in text.chars() {
        if c.is_alphanumeric() || is_perso_arabic(c) {
            token.push(c);
        } else {
            flush(&mut token, &mut out);
            out.push(c);
        }
    }
    flush(&mut token, &mut out);
    out
}

fn split_word_punct(tok: &str) -> (&str, &str, &str) {
    let start = tok.find(|c: char| c.is_alphanumeric()).unwrap_or(tok.len());
    let end = tok
        .rfind(|c: char| c.is_alphanumeric())
        .map(|i| {
            let ch = tok[i..].chars().next().map_or(1, char::len_utf8);
            i + ch
        })
        .unwrap_or(start);
    if start >= end {
        return ("", "", tok);
    }
    (&tok[..start], &tok[start..end], &tok[end..])
}

fn looks_like_roman_urdu(text: &str) -> bool {
    let mut hits = 0usize;
    for tok in text.split_whitespace() {
        let (_, core, _) = split_word_punct(tok);
        if core.is_empty() {
            continue;
        }
        let low = core.to_ascii_lowercase();
        if is_strong_roman_urdu_marker(&low) {
            hits += 1;
            if hits >= 2 {
                return true;
            }
        }
    }
    false
}

fn convert_roman_urdu_to_devanagari(text: &str) -> String {
    let mut out = Vec::new();
    for tok in text.split_whitespace() {
        let (lead, core, trail) = split_word_punct(tok);
        if core.is_empty() {
            out.push(tok.to_string());
            continue;
        }
        let low = core.to_ascii_lowercase();
        if let Some(dev) = roman_urdu_word_to_devanagari(&low) {
            out.push(format!("{lead}{dev}{trail}"));
        } else {
            out.push(tok.to_string());
        }
    }
    out.join(" ")
}

fn is_strong_roman_urdu_marker(w: &str) -> bool {
    matches!(
        w,
        "haan"
            | "han"
            | "nahi"
            | "nahin"
            | "bilkul"
            | "aap"
            | "kaise"
            | "kaisa"
            | "kaisi"
            | "hain"
            | "hoon"
            | "hum"
            | "theek"
            | "thik"
            | "acha"
            | "accha"
            | "chalo"
            | "chalein"
            | "chalen"
            | "shukriya"
            | "fikar"
            | "fikr"
            | "karo"
            | "karein"
            | "karen"
            | "karna"
            | "raha"
            | "rahi"
            | "rahe"
            | "batao"
            | "bataiye"
            | "batayein"
            | "samajh"
            | "kya"
            | "kyun"
            | "kyon"
            | "kahan"
            | "mera"
            | "meri"
            | "mere"
            | "hamara"
            | "hamari"
            | "hamare"
            | "apna"
            | "apni"
            | "apne"
            | "abhi"
            | "phir"
            | "lekin"
            | "magar"
            | "bahut"
            | "bohot"
            | "masla"
            | "kaam"
            | "waqt"
            | "zaroor"
            | "zaroori"
            | "waise"
            | "baat"
            | "baatein"
            | "suno"
            | "dekho"
            | "dekhein"
            | "sahi"
            | "assalam"
            | "alaikum"
            | "walekum"
            | "ji"
            | "yaar"
            | "janab"
    )
}

fn roman_urdu_word_to_devanagari(w: &str) -> Option<&'static str> {
    let res = match w {
        "assalam" | "assalamu" => "अस्सलामु",
        "alaikum" => "अलैकुम",
        "walekum" | "waalaikum" => "वालेकुम",
        "haan" | "han" => "हाँ",
        "ji" => "जी",
        "nahi" | "nahin" | "naheen" => "नहीं",
        "na" => "न",
        "mat" => "मत",
        "bilkul" => "बिल्कुल",
        "beshak" => "बेशक",
        "aap" => "आप",
        "aapka" => "आपका",
        "aapki" => "आपकी",
        "aapke" => "आपके",
        "tum" => "तुम",
        "hum" => "हम",
        "main" | "mein" => "मैं",
        "yeh" => "यह",
        "woh" => "वह",
        "kya" => "क्या",
        "kaise" => "कैसे",
        "kaisa" => "कैसा",
        "kaisi" => "कैसी",
        "kahan" => "कहाँ",
        "kab" => "कब",
        "kyun" | "kyon" => "क्यों",
        "kaun" => "कौन",
        "kitna" => "कितना",
        "kitni" => "कितनी",
        "kitne" => "कितने",
        "kuch" => "कुछ",
        "sab" => "सब",
        "hai" => "है",
        "hain" => "हैं",
        "hoon" => "हूँ",
        "tha" => "था",
        "thi" => "थी",
        "the" => "थे",
        "theek" | "thik" => "ठीक",
        "acha" | "accha" => "अच्छा",
        "achi" | "acchi" => "अच्छी",
        "ache" | "acche" => "अच्छे",
        "bahut" | "bohot" => "बहुत",
        "behtar" => "बेहतर",
        "behtareen" => "बेहतरीन",
        "shukriya" => "शुक्रिया",
        "meherbani" => "मेहरबानी",
        "maaf" => "माफ़",
        "fikar" | "fikr" => "फ़िक्र",
        "befikar" | "befikr" => "बेफ़िक्र",
        "masla" => "मसला",
        "zaroor" => "ज़रूर",
        "zaroori" => "ज़रूरी",
        "aaram" => "आराम",
        "jaldi" => "जल्दी",
        "asan" | "aasan" => "आसान",
        "asani" | "aasani" => "आसानी",
        "mushkil" => "मुश्किल",
        "samajh" => "समझ",
        "samjha" => "समझा",
        "samjhe" => "समझे",
        "batao" => "बताओ",
        "bataiye" | "batayein" => "बताएं",
        "batana" => "बताना",
        "suno" => "सुनो",
        "suniye" => "सुनिए",
        "dekho" => "देखो",
        "dekhein" | "dekhen" => "देखें",
        "karo" => "करो",
        "karein" | "karen" => "करें",
        "karna" => "करना",
        "karta" => "करता",
        "karti" => "करती",
        "karte" => "करते",
        "hona" => "होना",
        "hoga" => "होगा",
        "hogi" => "होगी",
        "honge" => "होंगे",
        "ho" => "हो",
        "gaya" => "गया",
        "gayi" | "gai" => "गई",
        "gaye" | "gae" => "गए",
        "raha" => "रहा",
        "rahi" => "रही",
        "rahe" => "रहे",
        "sakta" => "सकता",
        "sakti" => "सकती",
        "sakte" => "सकते",
        "chahiye" => "चाहिए",
        "chalo" => "चलो",
        "chalein" | "chalen" => "चलें",
        "milkar" => "मिलकर",
        "pehle" => "पहले",
        "baad" => "बाद",
        "abhi" => "अभी",
        "ab" => "अब",
        "phir" => "फिर",
        "lekin" => "लेकिन",
        "magar" => "मगर",
        "agar" => "अगर",
        "aur" => "और",
        "bhi" => "भी",
        "toh" => "तो",
        "bas" => "बस",
        "sirf" => "सिर्फ़",
        "saath" => "साथ",
        "paas" => "पास",
        "liye" => "लिए",
        "tak" => "तक",
        "par" => "पर",
        "se" => "से",
        "ko" => "को",
        "ka" => "का",
        "ki" => "की",
        "ke" => "के",
        "apna" => "अपना",
        "apni" => "अपनी",
        "apne" => "अपने",
        "mera" => "मेरा",
        "meri" => "मेरी",
        "mere" => "मेरे",
        "hamara" => "हमारा",
        "hamari" => "हमारी",
        "hamare" => "हमारे",
        "koi" => "कोई",
        "kisi" => "किसी",
        "kabhi" => "कभी",
        "hamesha" => "हमेशा",
        "yahan" => "यहाँ",
        "wahan" => "वहाँ",
        "aaj" => "आज",
        "kal" => "कल",
        "subah" => "सुबह",
        "shaam" => "शाम",
        "raat" => "रात",
        "ghar" => "घर",
        "dost" => "दोस्त",
        "yaar" => "यार",
        "janab" => "जनाब",
        "kaam" => "काम",
        "waqt" => "वक़्त",
        "baat" => "बात",
        "baatein" => "बातें",
        "madad" => "मदद",
        "sahi" => "सही",
        "galat" => "ग़लत",
        "waise" => "वैसे",
        "shuru" => "शुरू",
        "khatam" => "ख़त्म",
        "khush" => "ख़ुश",
        _ => return None,
    };
    Some(res)
}

fn urdu_word_to_devanagari(w: &str) -> Option<&'static str> {
    let clean: String = w
        .chars()
        .filter(|&c| !('\u{064B}'..='\u{0652}').contains(&c) && c != '\u{0670}' && c != '\u{0640}')
        .collect();
    let res = match clean.as_str() {
        "السلام" => "अस्सलाम",
        "سلام" => "सलाम",
        "علیکم" => "अलैकुम",
        "وعلیکم" => "वालेकुम",
        "انشاءاللہ" | "انشااللہ" => "इंशाअल्लाह",
        "ماشاءاللہ" => "माशाअल्लाह",
        "ہاں" => "हाँ",
        "جی" => "जी",
        "نہیں" => "नहीं",
        "مت" => "मत",
        "نہ" => "न",
        "بالکل" => "बिल्कुल",
        "بیشک" => "बेशक",
        "آپ" => "आप",
        "آپکا" => "आपका",
        "آپکی" => "आपकी",
        "آپکے" => "आपके",
        "تم" => "तुम",
        "ہم" => "हम",
        "میں" => "मैं",
        "یہ" => "यह",
        "وہ" => "वह",
        "کیا" => "क्या",
        "کیسے" => "कैसे",
        "کیسا" => "कैसा",
        "کیسی" => "कैसी",
        "کہاں" => "कहाँ",
        "کب" => "कब",
        "کیوں" => "क्यों",
        "کون" => "कौन",
        "کتنا" => "कितना",
        "کتنی" => "कितनी",
        "کتنے" => "कितने",
        "کچھ" => "कुछ",
        "سب" => "सब",
        "ہے" => "है",
        "ہیں" => "हैं",
        "ہوں" => "हूँ",
        "تھا" => "था",
        "تھی" => "थी",
        "تھے" => "थे",
        "ٹھیک" => "ठीक",
        "اچھا" => "अच्छा",
        "اچھی" => "अच्छी",
        "اچھے" => "अच्छे",
        "بہت" => "बहुत",
        "بہتر" => "बेहतर",
        "بہترین" => "बेहतरीन",
        "شکریہ" => "शुक्रिया",
        "مہربانی" => "मेहरबानी",
        "معاف" => "माफ़",
        "فکر" => "फ़िक्र",
        "بےفکر" => "बेफ़िक्र",
        "مسئلہ" => "मसला",
        "ضرور" => "ज़रूर",
        "ضروری" => "ज़रूरी",
        "آرام" => "आराम",
        "جلدی" => "जल्दी",
        "آسان" => "आसान",
        "آسانی" => "आसानी",
        "مشکل" => "मुश्किल",
        "سمجھ" => "समझ",
        "بتائیں" => "बताएं",
        "بتاؤ" => "बताओ",
        "بتانا" => "बताना",
        "سنیں" => "सुनें",
        "سنو" => "सुनो",
        "دیکھیں" => "देखें",
        "دیکھو" => "देखो",
        "دیکھ" => "देख",
        "کریں" => "करें",
        "کرو" => "करो",
        "کرنا" => "करना",
        "کرتا" => "करता",
        "کرتی" => "करती",
        "کرتے" => "करते",
        "کر" => "कर",
        "ہوتا" => "होता",
        "ہوتی" => "होती",
        "ہوتے" => "होते",
        "ہونا" => "होना",
        "ہوگا" => "होगा",
        "ہوگی" => "होगी",
        "ہوں گے" => "होंगे",
        "ہو" => "हो",
        "گیا" => "गया",
        "گئی" => "गई",
        "گئے" => "गए",
        "رہا" => "रहा",
        "رہی" => "रही",
        "رہے" => "रहे",
        "سکتا" => "सकता",
        "سکتی" => "सकती",
        "سکتے" => "सकते",
        "چاہیے" => "चाहिए",
        "چاہتا" => "चाहता",
        "چاہتی" => "चाहती",
        "چاہتے" => "चाहते",
        "چلیں" => "चलें",
        "چلو" => "चलो",
        "مل" => "मिल",
        "ملکر" => "मिलकर",
        "پہلے" => "पहले",
        "بعد" => "बाद",
        "ابھی" => "अभी",
        "اب" => "अब",
        "پھر" => "फिर",
        "لیکن" => "लेकिन",
        "مگر" => "मगर",
        "اگر" => "अगर",
        "کیونکہ" => "क्योंकि",
        "اس لیے" => "इसलिए",
        "یا" => "या",
        "اور" => "और",
        "بھی" => "भी",
        "تو" => "तो",
        "بس" => "बस",
        "صرف" => "सिर्फ़",
        "ساتھ" => "साथ",
        "پاس" => "पास",
        "لیے" | "لئے" => "लिए",
        "تک" => "तक",
        "پر" => "पर",
        "سے" => "से",
        "کو" => "को",
        "کا" => "का",
        "کی" => "की",
        "کے" => "के",
        "اس" => "इस",
        "ان" => "इन",
        "اپنا" => "अपना",
        "اپنی" => "अपनी",
        "اپنے" => "अपने",
        "میرا" => "मेरा",
        "میری" => "मेरी",
        "میرے" => "मेरे",
        "ہمارا" => "हमारा",
        "ہماری" => "हमारी",
        "ہمارے" => "हमारे",
        "تمہارا" => "तुम्हारा",
        "تمہاری" => "तुम्हारी",
        "تمہارے" => "तुम्हारे",
        "کوئی" => "कोई",
        "کسی" => "किसी",
        "کبھی" => "कभी",
        "ہمیشہ" => "हमेशा",
        "یہاں" => "यहाँ",
        "وہاں" => "वहाँ",
        "ادھر" => "इधर",
        "اُدھر" => "उधर",
        "آج" => "आज",
        "کل" => "कल",
        "صبح" => "सुबह",
        "شام" => "शाम",
        "رات" => "रात",
        "دن" => "दिन",
        "گھر" => "घर",
        "دوست" => "दोस्त",
        "انسان" => "इंसान",
        "انسانی" => "इंसानी",
        "آواز" => "आवाज़",
        "آوازیں" => "आवाज़ें",
        "مدد" => "मदद",
        "خیال" => "ख़याल",
        "خیر" => "ख़ैर",
        "خوش" => "ख़ुश",
        "طبیعت" => "तबीयत",
        "مزاج" => "मिज़ाज",
        "وقت" => "वक़्त",
        "بات" => "बात",
        "باتیں" => "बातें",
        "کام" => "काम",
        "پورا" => "पूरा",
        "پوری" => "पूरी",
        "پورے" => "पूरे",
        "شروع" => "शुरू",
        "ختم" => "ख़त्म",
        "صحیح" => "सही",
        "غلط" => "ग़लत",
        "پاکستان" => "पाकिस्तान",
        "اردو" => "उर्दू",
        "ہیلو" => "hello",
        "پلیز" => "please",
        "موبائل" => "mobile",
        "کمپیوٹر" => "computer",
        "انٹرنیٹ" => "internet",
        "وائس" => "voice",
        "ماڈل" => "model",
        "پروجیکٹ" => "project",
        "فائل" => "file",
        "کوڈ" => "code",
        "سافٹ" => "soft",
        "آف لائن" => "offline",
        "ایپ" => "app",
        _ => return None,
    };
    Some(res)
}

fn aspirate_devanagari(c: char) -> Option<&'static str> {
    let s = match c {
        'ب' => "भ",
        'پ' => "फ",
        'ت' => "थ",
        'ٹ' => "ठ",
        'ج' => "झ",
        'چ' => "छ",
        'د' => "ध",
        'ڈ' => "ढ",
        'ر' => "र",
        'ڑ' => "ढ़",
        'ک' => "ख",
        'گ' => "घ",
        'ل' => "ल्ह",
        'م' => "म्ह",
        'ن' => "न्ह",
        _ => return None,
    };
    Some(s)
}

fn base_consonant(c: char) -> Option<&'static str> {
    let s = match c {
        'ب' => "ब",
        'پ' => "प",
        'ت' | 'ط' | 'ۃ' => "त",
        'ٹ' => "ट",
        'ث' | 'س' | 'ص' => "स",
        'ج' => "ज",
        'چ' => "च",
        'ح' | 'ہ' | 'ھ' => "ह",
        'خ' => "ख़",
        'د' => "द",
        'ڈ' => "ड",
        'ذ' | 'ز' | 'ض' | 'ظ' => "ज़",
        'ر' => "र",
        'ڑ' => "ड़",
        'ژ' => "झ़",
        'ش' => "श",
        'ع' => "अ",
        'غ' => "ग़",
        'ف' => "फ़",
        'ق' => "क़",
        'ک' => "क",
        'گ' => "ग",
        'ل' => "ल",
        'م' => "म",
        'ن' => "न",
        'و' => "व",
        'ی' => "य",
        'ے' => "ए",
        _ => return None,
    };
    Some(s)
}

/// Rule-based fallback transliteration from Perso-Arabic Urdu to Devanagari.
pub fn transliterate_urdu_word(word: &str) -> String {
    let chars: Vec<char> = word
        .chars()
        .filter(|&c| {
            !('\u{064B}'..='\u{0650}').contains(&c)
                && c != '\u{0652}'
                && c != '\u{0670}'
                && c != '\u{0640}'
        })
        .collect();
    if chars.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(chars.len() * 3);
    let mut prev_consonant = false;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let is_first = i == 0;
        let is_last = i + 1 == chars.len();

        // Tashdid gemination: repeat previous consonant visually in Devanagari.
        if c == '\u{0651}' {
            i += 1;
            continue;
        }

        // Digraph aspiration with Do Chashmi He (ھ)
        if next == Some('ھ') {
            if let Some(asp) = aspirate_devanagari(c) {
                out.push_str(asp);
                prev_consonant = true;
                i += 2;
                continue;
            }
        }

        match c {
            'آ' => {
                out.push_str(if is_first { "आ" } else { "ा" });
                prev_consonant = false;
            }
            'ا' => {
                if is_first {
                    if next == Some('و') {
                        out.push('ओ');
                        i += 1;
                    } else if next == Some('ی') {
                        out.push('ई');
                        i += 1;
                    } else {
                        out.push('अ');
                    }
                } else if prev_consonant {
                    out.push('ा');
                } else {
                    out.push('आ');
                }
                prev_consonant = false;
            }
            'و' | 'ؤ' => {
                if is_first {
                    out.push('व');
                    prev_consonant = true;
                } else if prev_consonant {
                    out.push('ो');
                    prev_consonant = false;
                } else {
                    out.push('व');
                    prev_consonant = true;
                }
            }
            'ی' | 'ئ' => {
                if is_first {
                    out.push('य');
                    prev_consonant = true;
                } else if prev_consonant {
                    out.push('ी');
                    prev_consonant = false;
                } else {
                    out.push('य');
                    prev_consonant = true;
                }
            }
            'ے' => {
                if prev_consonant {
                    out.push('े');
                    prev_consonant = false;
                } else {
                    out.push('ए');
                    prev_consonant = false;
                }
            }
            'ں' => {
                out.push('ं');
                prev_consonant = false;
            }
            'ہ' | 'ۂ' => {
                if is_last && prev_consonant {
                    out.push('ा');
                    prev_consonant = false;
                } else {
                    out.push('ह');
                    prev_consonant = true;
                }
            }
            'ء' => {
                prev_consonant = false;
            }
            _ => {
                if let Some(cons) = base_consonant(c) {
                    out.push_str(cons);
                    prev_consonant = true;
                } else {
                    out.push(c);
                    prev_consonant = false;
                }
            }
        }
        i += 1;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_for_speech_strips_markdown_code_action_and_emoji() {
        let raw = "Sure **friend**, check [this guide](https://example.com) and `cargo test` 😊\n```rust\nlet x = 1;\n```\nACTION: open app Safari";
        let got = clean_for_speech(raw);
        assert_eq!(got, "Sure friend, check this guide and cargo test");
    }

    #[test]
    fn english_stays_en() {
        let (txt, lang) = prepare_for_supertonic("Hey there, let's keep things simple today!");
        assert_eq!(lang, "en");
        assert_eq!(txt, "Hey there, let's keep things simple today!");
    }

    #[test]
    fn urdu_script_maps_to_natural_devanagari() {
        let (txt, lang) = prepare_for_supertonic("السلام علیکم، آپ کیسے ہیں؟ میں بالکل ٹھیک ہوں۔");
        assert_eq!(lang, "hi");
        assert!(txt.contains("अस्सलाम अलैकुम"));
        assert!(txt.contains("आप कैसे हैं?"));
        assert!(txt.contains("मैं बिल्कुल ठीक हूँ."));
    }

    #[test]
    fn roman_urdu_detects_cleanly_without_breaking_english() {
        let (ur_txt, ur_lang) =
            prepare_for_supertonic("Haan bilkul, aaj hum yeh kaam aaram se kar lete hain");
        assert_eq!(ur_lang, "hi");
        assert!(ur_txt.contains("हाँ बिल्कुल"));
        assert!(ur_txt.contains("हम"));

        // Plain English mentioning "main" or "to" must stay English!
        let (en_txt, en_lang) = prepare_for_supertonic("Let us merge into main and start the app");
        assert_eq!(en_lang, "en");
        assert_eq!(en_txt, "Let us merge into main and start the app.");
    }
}
