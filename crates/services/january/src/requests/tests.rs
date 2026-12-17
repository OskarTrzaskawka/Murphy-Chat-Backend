use super::*;
use murphy_models::v0::WebsiteMetadata;

#[test]
fn private_addresses_are_not_public() {
    for ip in [
        "127.0.0.1",
        "10.0.0.1",
        "172.18.0.1",
        "169.254.169.254",
        "::1",
        "::ffff:127.0.0.1",
        "fd00::1",
    ] {
        assert!(!is_public(ip.parse().unwrap()), "{ip}");
    }
    assert!(is_public("1.1.1.1".parse().unwrap()));
    assert!(is_public("2606:4700::1111".parse().unwrap()));
}

fn empty_website_metadata() -> WebsiteMetadata {
    WebsiteMetadata {
        url: None,
        original_url: None,
        special: None,
        title: None,
        description: None,
        image: None,
        video: None,
        site_name: None,
        icon_url: None,
        colour: None,
    }
}

#[test]
fn detects_reddit_login_redirect() {
    let login_url = Url::parse("https://old.reddit.com/login/?reason=lor2&dest=foo").unwrap();
    assert!(is_reddit_login_redirect(
        "https://old.reddit.com/r/rust/",
        &login_url
    ));

    let post_url = Url::parse("https://old.reddit.com/r/rust/comments/abc/title/").unwrap();
    assert!(!is_reddit_login_redirect(
        "https://old.reddit.com/r/rust/comments/abc/",
        &post_url
    ));

    assert!(!is_reddit_login_redirect(
        "https://old.reddit.com/login/",
        &login_url
    ));
}

#[test]
fn restores_old_reddit_embed_urls_to_original() {
    let mut embed = Embed::Website(WebsiteMetadata {
        url: Some("https://old.reddit.com/r/rust/".to_string()),
        original_url: Some("https://old.reddit.com/r/rust/".to_string()),
        ..empty_website_metadata()
    });

    restore_reddit_embed_urls(&mut embed, "https://www.reddit.com/r/rust/");

    match embed {
        Embed::Website(meta) => {
            assert_eq!(meta.url.as_deref(), Some("https://www.reddit.com/r/rust/"));
            assert_eq!(
                meta.original_url.as_deref(),
                Some("https://www.reddit.com/r/rust/")
            );
        }
        _ => panic!("expected website embed"),
    }
}

#[test]
fn preserves_canonical_www_reddit_url_when_restoring() {
    let mut embed = Embed::Website(WebsiteMetadata {
        url: Some("https://www.reddit.com/r/rust/comments/abc/slug/".to_string()),
        original_url: Some("https://old.reddit.com/r/rust/comments/abc/".to_string()),
        ..empty_website_metadata()
    });

    restore_reddit_embed_urls(&mut embed, "https://reddit.com/r/rust/comments/abc/");

    match embed {
        Embed::Website(meta) => {
            assert_eq!(
                meta.url.as_deref(),
                Some("https://www.reddit.com/r/rust/comments/abc/slug/")
            );
            assert_eq!(
                meta.original_url.as_deref(),
                Some("https://reddit.com/r/rust/comments/abc/")
            );
        }
        _ => panic!("expected website embed"),
    }
}

#[test]
fn checks_embed_media_for_instagram_fallback() {
    let url = "https://www.instagram.com/p/BsOGulcndj-/";
    let no_media = Embed::Website(WebsiteMetadata {
        title: Some("Instagram".to_string()),
        ..empty_website_metadata()
    });
    let with_image = Embed::Website(WebsiteMetadata {
        image: Some(Image {
            url: "https://example.com/a.jpg".to_string(),
            width: 100,
            height: 100,
            size: ImageSize::Large,
            animated: false,
        }),
        ..empty_website_metadata()
    });

    assert!(needs_instagram_fallback(url, &Embed::None));
    assert!(needs_instagram_fallback(url, &no_media));
    assert!(!needs_instagram_fallback(url, &with_image));
    assert!(!has_embed_media(&no_media));
    assert!(has_embed_media(&with_image));
}
