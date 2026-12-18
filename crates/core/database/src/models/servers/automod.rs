use std::collections::HashSet;

use murphy_models::v0::{AutomodRule, ServerAutomod};
use once_cell::sync::Lazy;
use regex::Regex;

static LINK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:https?://|www\.)([^\s/?#<>\[\]()|*]+)(/[^\s<>\[\]()|*]*)?").unwrap());
static DISCORD: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\bdiscord(?:\.gg|(?:app)?\.com/invite)/\w").unwrap());
static MENTION: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[@%]([0-9A-Z]{26})>").unwrap());

/// Letters that people swap to get a word through
fn plain(text: &str) -> String {
    let letters: Vec<char> = text
        .chars()
        // characters that nobody can see
        .filter(|c| {
            !matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
        })
        .flat_map(char::to_lowercase)
        .collect();
    let is_letter = |index: Option<usize>| {
        index
            .and_then(|index| letters.get(index))
            .is_some_and(|c| c.is_alphanumeric())
    };

    letters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            // at the end of a word these are what they look like
            let inside = is_letter(i.checked_sub(1)) && is_letter(Some(i + 1));
            match c {
                '!' | '|' if inside => 'i',
                '@' if inside => 'a',
                '$' if inside => 's',
                '0' => 'o',
                '1' => 'i',
                '3' => 'e',
                '4' => 'a',
                '5' => 's',
                '7' => 't',
                'ą' => 'a',
                'ć' => 'c',
                'ę' => 'e',
                'ł' => 'l',
                'ń' => 'n',
                'ó' => 'o',
                'ś' => 's',
                'ź' | 'ż' => 'z',
                _ => *c,
            }
        })
        .collect()
}

/// Words of a text with one space around each of them
fn spaced(text: &str) -> String {
    let mut result = String::from(" ");
    for word in plain(text).split(|c: char| !c.is_alphanumeric()) {
        if !word.is_empty() {
            result.push_str(word);
            result.push(' ');
        }
    }
    result
}

/// Whether a text has a word in it, `*` at an end of the word stands for anything
fn has_word(spaced_text: &str, word: &str) -> bool {
    let word = word.trim();
    let (start, end) = (word.starts_with('*'), word.ends_with('*'));
    let inner = spaced(word);
    let inner = inner.trim();
    if inner.is_empty() {
        return false;
    }

    let pattern = format!(
        "{}{inner}{}",
        if start { "" } else { " " },
        if end { "" } else { " " }
    );
    spaced_text.contains(&pattern)
}

/// Whether a host is one of these websites or a part of them
fn is_allowed(host: &str, allowed: &[String]) -> bool {
    // "youtube.com@evil.example" leads to the second one
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host).to_lowercase();
    let host = host.trim_end_matches('.').trim_start_matches("www.");
    allowed.iter().any(|website| {
        let website = website
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.")
            .trim_end_matches('/')
            .to_lowercase();
        !website.is_empty() && (host == website || host.ends_with(&format!(".{website}")))
    })
}

/// Find out whether a text may be sent
///
/// `own_host` is the address of this website, links to it are fine unless
/// they are invites.
pub fn check_text(rules: &ServerAutomod, text: &str, own_host: &str) -> Option<AutomodRule> {
    if rules.mentions > 0 {
        let mentioned: HashSet<&str> = MENTION
            .captures_iter(text)
            .filter_map(|found| found.get(1).map(|id| id.as_str()))
            .collect();
        if mentioned.len() > rules.mentions as usize {
            return Some(AutomodRule::Mentions);
        }
    }

    if rules.invites || rules.links {
        for found in LINK.captures_iter(text) {
            let host = found.get(1).map_or("", |host| host.as_str());
            let path = found.get(2).map_or("", |path| path.as_str());
            let is_own = is_allowed(host, &[own_host.to_string()]);

            if rules.invites && is_own && path.starts_with("/invite/") {
                return Some(AutomodRule::Invites);
            }
            if rules.links && !is_own && !is_allowed(host, &rules.allowed_links) {
                return Some(AutomodRule::Links);
            }
        }
    }

    if rules.invites && DISCORD.is_match(text) {
        return Some(AutomodRule::Invites);
    }

    if !rules.words.is_empty() {
        let text = spaced(text);
        if rules.words.iter().any(|word| has_word(&text, word)) {
            return Some(AutomodRule::Words);
        }
    }

    None
}

#[cfg(test)]
mod test {
    use super::*;

    const HOST: &str = "chat.example";

    #[test]
    fn finds_words_but_not_parts_of_others() {
        let rules = ServerAutomod {
            words: vec!["kot".into(), "pies*".into(), "zla rzecz".into(), "*".into()],
            ..Default::default()
        };
        for bad in [
            "Kot!",
            "to jest K0T",
            "k\u{200b}ot",
            "pieski dwa",
            "bardzo zła   rzecz.",
            "(kot)",
            "@kot",
            "p!es",
        ] {
            assert_eq!(check_text(&rules, bad, HOST), Some(AutomodRule::Words), "{bad}");
        }
        for fine in ["kotlet", "k o t", "zła, ale dobra rzecz", "", "!!!"] {
            assert_eq!(check_text(&rules, fine, HOST), None, "{fine}");
        }
    }

    #[test]
    fn tells_links_apart() {
        let rules = ServerAutomod {
            links: true,
            allowed_links: vec!["https://www.youtube.com/".into()],
            ..Default::default()
        };
        for fine in [
            "https://youtube.com/watch?v=1",
            "http://m.youtube.com",
            "https://chat.example/channel/1",
            "no link, just 3.5 and a.b",
        ] {
            assert_eq!(check_text(&rules, fine, HOST), None, "{fine}");
        }
        for bad in [
            "https://evil.example/youtube.com",
            "see www.evil.example",
            "https://youtube.com@evil.example",
            "https://notyoutube.com",
            "[text](https://evil.example)",
        ] {
            assert_eq!(check_text(&rules, bad, HOST), Some(AutomodRule::Links), "{bad}");
        }
    }

    #[test]
    fn finds_invites_and_many_mentions() {
        let rules = ServerAutomod {
            invites: true,
            mentions: 2,
            ..Default::default()
        };
        for bad in [
            "https://chat.example/invite/abc",
            "discord.gg/abc",
            "https://discord.com/invite/abc",
        ] {
            assert_eq!(check_text(&rules, bad, HOST), Some(AutomodRule::Invites), "{bad}");
        }
        assert_eq!(check_text(&rules, "https://other.example", HOST), None);

        let id = |c: char| format!("<@{}>", c.to_string().repeat(26));
        assert_eq!(check_text(&rules, &id('A').repeat(5), HOST), None);
        assert_eq!(
            check_text(&rules, &format!("{}{}{}", id('A'), id('B'), id('C')), HOST),
            Some(AutomodRule::Mentions)
        );
    }
}
