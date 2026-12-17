//! Sites that hide their previews behind a login

use super::*;

/// Whether an embed contains usable image or video media
pub(super) fn has_embed_media(embed: &Embed) -> bool {
    matches!(
        embed,
        Embed::Website(meta) if meta.image.is_some() || meta.video.is_some()
    )
}

/// Whether a direct Instagram embed result is empty/unusable and should fall back to a proxy
pub(super) fn needs_instagram_fallback(url: &str, embed: &Embed) -> bool {
    if !RE_URL_INSTAGRAM.is_match(url) {
        return false;
    }

    match embed {
        Embed::None => true,
        Embed::Website(_) => !has_embed_media(embed),
        _ => false,
    }
}

/// Try generating an Instagram embed via the configured fallback proxies in order
pub(super) async fn try_instagram_proxy_fallback(url: &str) -> Option<Embed> {
    let captures = RE_URL_INSTAGRAM.captures(url)?;
    let proxies = config().await.january.instagram_embed_proxies.clone();
    if proxies.is_empty() {
        return None;
    }

    let parsed_url = Url::parse(url).ok();
    let path = &captures[1];
    let mut best_fallback: Option<Embed> = None;

    for proxy_base in proxies {
        let proxy_base = proxy_base.trim();
        if proxy_base.is_empty() {
            continue;
        }

        // Avoid hitting the same proxy host twice if the user already linked a proxy URL
        if let (Some(parsed_url), Ok(parsed_proxy)) = (&parsed_url, Url::parse(proxy_base))
            && let (Some(url_host), Some(proxy_host)) =
                (parsed_url.host_str(), parsed_proxy.host_str())
            && url_host
                .trim_start_matches("www.")
                .eq_ignore_ascii_case(proxy_host.trim_start_matches("www."))
        {
            continue;
        }

        match specialty::SpecialtySitesGenerator::instagram(url, path, proxy_base).await {
            Ok(embed) if has_embed_media(&embed) => return Some(embed),
            Ok(embed) if !matches!(embed, Embed::None) => {
                tracing::debug!(
                    %url,
                    %proxy_base,
                    "Instagram proxy returned embed without media, trying next proxy"
                );
                if best_fallback.is_none() {
                    best_fallback = Some(embed);
                }
            }
            Ok(_) => {
                tracing::debug!(%url, %proxy_base, "Instagram proxy returned empty embed");
            }
            Err(err) => {
                tracing::debug!(?err, %url, %proxy_base, "Instagram proxy fallback failed");
            }
        }
    }

    best_fallback
}

pub(super) fn is_login_path(path: &str) -> bool {
    let normalized = path.trim_end_matches('/');
    normalized.eq_ignore_ascii_case("/login") || normalized.eq_ignore_ascii_case("/register")
}

/// Whether fetching a Reddit URL redirected to a login/registration wall
pub(super) fn is_reddit_login_redirect(requested_url: &str, final_url: &Url) -> bool {
    let requested_is_login = Url::parse(requested_url)
        .ok()
        .is_some_and(|u| is_login_path(u.path()));
    !requested_is_login && is_login_path(final_url.path())
}

/// Restore user-facing URLs on an embed fetched via old.reddit.com so clicking it doesn't hit the login wall
pub(super) fn restore_reddit_embed_urls(embed: &mut Embed, original_url: &str) {
    if let Embed::Website(meta) = embed {
        meta.original_url = Some(original_url.to_owned());
        if meta.url.as_deref().is_none_or(|u| {
            Url::parse(u)
                .ok()
                .and_then(|parsed| {
                    parsed
                        .host_str()
                        .map(|h| h.eq_ignore_ascii_case("old.reddit.com"))
                })
                .unwrap_or(true)
        }) {
            meta.url = Some(original_url.to_owned());
        }
    }
}
