use std::time::Duration;

use murphy_models::v0::TranslatedMessage;
use murphy_result::{create_error, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

/// Address of our own LibreTranslate, such as `http://translate:5000`
static URL: Lazy<Option<String>> = Lazy::new(|| {
    std::env::var("TRANSLATE_URL")
        .ok()
        .filter(|url| !url.is_empty())
});

static CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .expect("client")
});

/// Mentions, emoji, links and code must stay as they are
static FIXED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?s)```.*?```|`[^`]*`|<(?:@|#|%|t:)[^>\s]+>|:[0-9A-Z]{26}:|https?://\S+|\n+")
        .expect("regex")
});

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    translated_text: Vec<String>,
    detected_language: Vec<Detected>,
}

#[derive(Deserialize)]
struct Detected {
    confidence: f64,
    language: String,
}

/// Whether messages can be translated here
pub fn is_available() -> bool {
    URL.is_some()
}

/// Parts of a text, with whether they can be translated
fn split(text: &str) -> Vec<(bool, &str)> {
    let mut parts = vec![];
    let mut end = 0;
    for found in FIXED.find_iter(text) {
        parts.push((true, &text[end..found.start()]));
        parts.push((false, found.as_str()));
        end = found.end();
    }
    parts.push((true, &text[end..]));
    parts
        .into_iter()
        .filter(|(_, part)| !part.is_empty())
        .map(|(words, part)| (words && part.chars().any(char::is_alphabetic), part))
        .collect()
}

pub async fn translate(text: &str, to: &str) -> Result<TranslatedMessage> {
    let Some(url) = URL.as_deref() else {
        return Err(create_error!(FeatureDisabled {
            feature: "translate".to_string()
        }));
    };
    if to.len() > 10 || !to.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(create_error!(InvalidProperty));
    }

    let parts = split(text);
    let words: Vec<&str> = parts
        .iter()
        .filter(|(words, _)| *words)
        .map(|(_, part)| part.trim())
        .collect();
    if words.is_empty() {
        return Err(create_error!(NoEffect));
    }

    let answer: Answer = CLIENT
        .post(format!("{}/translate", url.trim_end_matches('/')))
        .json(&json!({ "q": words, "source": "auto", "target": to, "format": "text" }))
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|_| create_error!(InternalError))?
        .json()
        .await
        .map_err(|_| create_error!(InternalError))?;
    if answer.translated_text.len() != words.len() {
        return Err(create_error!(InternalError));
    }

    // long parts say more about the language than a single word does
    let from = answer
        .detected_language
        .iter()
        .zip(&words)
        .max_by(|(a, x), (b, y)| {
            let sure = |detected: &Detected, text: &str| detected.confidence * text.len() as f64;
            sure(a, x).total_cmp(&sure(b, y))
        })
        .map(|(detected, _)| detected.language.clone())
        .unwrap_or_default();

    let mut translated = answer.translated_text.into_iter();
    let text = parts
        .into_iter()
        .map(|(words, part)| {
            if !words {
                return part.to_string();
            }
            // spaces around a mention belong to the sentence
            let start = &part[..part.len() - part.trim_start().len()];
            let end = &part[part.trim_end().len()..];
            format!("{start}{}{end}", translated.next().unwrap_or_default())
        })
        .collect();
    Ok(TranslatedMessage { text, from })
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn keeps_what_is_not_language() {
        let text = "Hello <@01FHGJ3NPP7XANQQH8C2BE44ZY>, look at https://example.com/a-b\nBye `code here` :)";
        let parts = split(text);
        assert_eq!(
            parts.iter().map(|(_, part)| *part).collect::<String>(),
            text
        );
        let words: Vec<&str> = parts
            .iter()
            .filter(|(words, _)| *words)
            .map(|(_, part)| *part)
            .collect();
        assert_eq!(words, ["Hello ", ", look at ", "Bye "]);
    }
}
