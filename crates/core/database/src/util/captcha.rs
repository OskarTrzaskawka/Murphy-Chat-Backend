use reqwest::Client;
use murphy_config::config;
use murphy_result::Result;
use std::sync::LazyLock;

static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);

#[derive(Serialize, Deserialize)]
struct CaptchaResponse {
    success: bool,
}

pub async fn check_captcha(token: Option<&str>) -> Result<()> {
    let config = config().await;

    if !config.api.security.captcha.turnstile_key.is_empty() {
        let Some(token) = token else {
            return Err(create_error!(CaptchaFailed));
        };

        let response = CLIENT
            .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
            .form(&[
                ("secret", config.api.security.captcha.turnstile_key.as_str()),
                ("response", token),
            ])
            .send()
            .await
            .map_err(|_| create_error!(CaptchaFailed))?
            .json::<CaptchaResponse>()
            .await
            .map_err(|_| create_error!(CaptchaFailed))?;

        if response.success {
            Ok(())
        } else {
            Err(create_error!(CaptchaFailed))
        }
    } else {
        Ok(())
    }
}
