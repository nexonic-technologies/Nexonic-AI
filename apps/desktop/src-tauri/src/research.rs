//! Research helper (M107): `TOOL: research <question>`.
//!
//! A specialist step for questions that need more than one page: it searches the
//! web, reads the top three results side by side (in parallel), keeps the parts
//! of each page that answer the question, and hands Nexo the passages with their
//! sources so the reply can compare them and cite where each fact came from.

/// Result links (`   https://…` lines) from a web search listing.
pub fn result_links(listing: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in listing.lines() {
        let t = l.trim();
        if (t.starts_with("https://") || t.starts_with("http://"))
            && !t.contains(' ')
            && !out.iter().any(|u| u == t)
        {
            out.push(t.to_string());
            if out.len() >= max {
                break;
            }
        }
    }
    out
}

pub fn research(question: &str) -> Result<(String, String), String> {
    let q = question.trim();
    if q.is_empty() {
        return Err("What should I research?".into());
    }
    let listing = crate::context::web_search_sync(q)?;
    let links = result_links(&listing.text, 3);
    if links.is_empty() {
        return Ok((format!("Research · {q}"), listing.text));
    }
    let handles: Vec<_> = links
        .iter()
        .cloned()
        .map(|url| {
            let q = q.to_string();
            std::thread::spawn(move || {
                crate::context::fetch_whole_website_sync(&url)
                    .map(|c| crate::context::focus_on_question(c, &q))
                    .map(|c| (url, c.text))
            })
        })
        .collect();
    let mut parts = Vec::new();
    for h in handles {
        if let Ok(Ok((url, text))) = h.join() {
            let text: String = text.chars().take(3_500).collect();
            if !text.trim().is_empty() {
                parts.push(format!("Source: {url}\n{text}"));
            }
        }
    }
    let body = if parts.is_empty() {
        format!(
            "The pages could not be read; search results:\n{}",
            listing.text
        )
    } else {
        format!(
            "{}\n\n(Compare the sources; cite the one each fact comes from.)",
            parts.join("\n\n---\n\n")
        )
    };
    Ok((format!("Research · {q} · {} sources", parts.len()), body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_unique_result_links() {
        let l = "1. A\n   https://a.example/x\n   snippet with https://inline.example in text\n2. B\n   https://b.example/\n3. A again\n   https://a.example/x\n4. C\n   http://c.example";
        assert_eq!(
            result_links(l, 3),
            vec![
                "https://a.example/x",
                "https://b.example/",
                "http://c.example"
            ]
        );
        assert_eq!(result_links(l, 1).len(), 1);
    }
}
