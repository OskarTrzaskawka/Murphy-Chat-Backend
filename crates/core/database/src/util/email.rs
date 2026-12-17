use std::{collections::HashSet, sync::LazyLock};

use lettre::{
    transport::smtp::{authentication::Credentials, client::Tls},
    SmtpTransport,
};
use regex::Regex;
use murphy_config::{config, ApiSmtp};
use murphy_result::Result;

static SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new("([^@]+)(@.+)").unwrap());
static SYMBOL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new("\\+.+|\\.").unwrap());
static HANDLEBARS: LazyLock<handlebars::Handlebars<'static>> =
    LazyLock::new(handlebars::Handlebars::new);
static MURPHY_SOURCE_LIST: LazyLock<HashSet<String>> = LazyLock::new(|| {
    include_str!("../../assets/murphy_source_list.txt")
        .split('\n')
        .map(|x| x.into())
        .collect()
});

/// Strip special characters and aliases from emails
pub fn normalise_email(original: String) -> String {
    let split = SPLIT.captures(&original).unwrap();
    let mut clean = SYMBOL_RE
        .replace_all(split.get(1).unwrap().as_str(), "")
        .to_string();

    clean.push_str(split.get(2).unwrap().as_str());
    clean.to_lowercase()
}

/// Language of the emails that someone gets
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmailLanguage {
    #[default]
    English,
    Polish,
}

impl EmailLanguage {
    /// Pick a language like the website does, from what the browser asks for
    pub fn from_header(accept_language: &str) -> EmailLanguage {
        accept_language
            .split(',')
            .filter_map(|entry| {
                match entry.trim().split(['-', ';']).next()?.to_lowercase().as_str() {
                    "en" => Some(EmailLanguage::English),
                    "pl" => Some(EmailLanguage::Polish),
                    _ => None,
                }
            })
            .next()
            .unwrap_or_default()
    }
}

#[cfg(feature = "rocket-impl")]
#[async_trait]
impl<'r> rocket::request::FromRequest<'r> for EmailLanguage {
    type Error = std::convert::Infallible;

    async fn from_request(
        request: &'r rocket::Request<'_>,
    ) -> rocket::request::Outcome<Self, Self::Error> {
        rocket::request::Outcome::Success(
            request
                .headers()
                .get_one("accept-language")
                .map(EmailLanguage::from_header)
                .unwrap_or_default(),
        )
    }
}

#[cfg(feature = "rocket-impl")]
impl<'r> revolt_rocket_okapi::request::OpenApiFromRequest<'r> for EmailLanguage {
    fn from_request_input(
        _gen: &mut revolt_rocket_okapi::r#gen::OpenApiGenerator,
        _name: String,
        _required: bool,
    ) -> revolt_rocket_okapi::Result<revolt_rocket_okapi::request::RequestHeaderInput> {
        Ok(revolt_rocket_okapi::request::RequestHeaderInput::None)
    }
}

/// Email template
#[derive(Clone)]
pub struct Template {
    /// Title of the email
    pub title: String,
    /// Plain text version of this email
    pub text: String,
    /// HTML version of this email
    pub html: Option<String>,
    /// URL to redirect people to from the email
    ///
    /// Use `{{url}}` to fill this field.
    ///
    /// Any given URL will be suffixed with a unique token if applicable.
    ///
    /// e.g. `https://example.com?t=` becomes `https://example.com?t=UNIQUE_CODE`
    pub url: String,
}

/// Email templates
#[derive(Clone)]
pub struct Templates {
    /// Template with the code that verifies a new account
    pub verify: Template,
    /// Template with the link that confirms a new address
    pub change_email: Template,
    /// Template for password reset
    pub reset: Template,
    /// Template for password reset when the account already exists on creation
    pub reset_existing: Template,
    /// Template for account deletion
    pub deletion: Template,
    /// Template for suspention
    pub suspension: Template,
}

pub async fn email_templates(language: EmailLanguage) -> Templates {
    let config = config().await;

    if std::env::var("TEST_DB").is_ok() {
        Templates {
            verify: Template {
                title: "verify".into(),
                text: "[[{{code}}]]".into(),
                url: "".into(),
                html: None,
            },
            change_email: Template {
                title: "change_email".into(),
                text: "[[{{url}}]]".into(),
                url: "".into(),
                html: None,
            },
            reset: Template {
                title: "reset".into(),
                text: "[[{{url}}]]".into(),
                url: "".into(),
                html: None,
            },
            reset_existing: Template {
                title: "reset_existing".into(),
                text: "[[{{url}}]]".into(),
                url: "".into(),
                html: None,
            },
            deletion: Template {
                title: "deletion".into(),
                text: "[[{{url}}]]".into(),
                url: "".into(),
                html: None,
            },
            suspension: Template {
                title: "suspension".into(),
                text: "[[dummy]]".into(),
                url: "".into(),
                html: None,
            },
        }
    } else {
        // Text and web version of a template, in the right language
        macro_rules! template {
            ($name:literal) => {
                match language {
                    EmailLanguage::English => (
                        include_str!(concat!("../../templates/", $name, ".txt")),
                        include_str!(concat!("../../templates/", $name, ".html")),
                    ),
                    EmailLanguage::Polish => (
                        include_str!(concat!("../../templates/pl/", $name, ".txt")),
                        include_str!(concat!("../../templates/pl/", $name, ".html")),
                    ),
                }
            };
        }
        let title = |english: &str, polish: &str| {
            match language {
                EmailLanguage::English => english,
                EmailLanguage::Polish => polish,
            }
            .to_string()
        };

        let verify = template!("verify");
        let change_email = template!("change-email");
        let reset = template!("reset");
        let reset_existing = template!("reset-existing");
        let deletion = template!("deletion");

        // Pictures in emails come from the website
        let html = |template: &str| Some(template.replace("{{app}}", &config.hosts.app));

        Templates {
            verify: Template {
                title: title("Your Murphy Chat code", "Twój kod do Murphy Chat"),
                text: verify.0.into(),
                url: Default::default(),
                html: html(verify.1),
            },
            change_email: Template {
                title: title("Confirm your new email for Murphy Chat", "Potwierdź nowy adres e-mail w Murphy Chat"),
                text: change_email.0.into(),
                url: format!("{}/login/verify/", config.hosts.app),
                html: html(change_email.1),
            },
            reset: Template {
                title: title("Set a new Murphy Chat password", "Ustaw nowe hasło do Murphy Chat"),
                text: reset.0.into(),
                url: format!("{}/login/reset/", config.hosts.app),
                html: html(reset.1),
            },
            reset_existing: Template {
                title: title("You already have a Murphy Chat account", "Masz już konto w Murphy Chat"),
                text: reset_existing.0.into(),
                url: format!("{}/login/reset/", config.hosts.app),
                html: html(reset_existing.1),
            },
            deletion: Template {
                title: title("Confirm that you want to delete your account", "Potwierdź usunięcie konta"),
                text: deletion.0.into(),
                url: format!("{}/login/delete/", config.hosts.app),
                html: html(deletion.1),
            },
            suspension: Template {
                title: "Your Murphy Chat account is suspended".to_string(),
                html: html(include_str!("../../templates/suspension.html")),
                text: include_str!("../../templates/suspension.txt").to_owned(),
                url: Default::default(),
            },
        }
    }
}

/// Create SMTP transport
pub fn create_transport(smtp: &ApiSmtp) -> SmtpTransport {
    let relay = if smtp.use_starttls == Some(true) {
        SmtpTransport::starttls_relay(&smtp.host).unwrap()
    } else {
        SmtpTransport::relay(&smtp.host).unwrap()
    };

    let relay = if let Some(port) = smtp.port {
        relay.port(port.try_into().unwrap())
    } else {
        relay
    };

    let relay = if smtp.use_tls == Some(false) {
        relay.tls(Tls::None)
    } else {
        relay
    };

    relay
        .credentials(Credentials::new(
            smtp.username.clone(),
            smtp.password.clone(),
        ))
        .build()
}

/// Render an email template
fn render_template(text: &str, variables: &handlebars::JsonValue) -> Result<String> {
    HANDLEBARS
        .render_template(text, variables)
        .map_err(|_| create_error!(RenderFail))
}

/// Send an email
pub fn send_email(
    smtp: &ApiSmtp,
    address: String,
    template: &Template,
    variables: handlebars::JsonValue,
) -> Result<()> {
    let m = lettre::Message::builder()
        .from(smtp.from_address.parse().expect("valid `smtp_from`"))
        .to(address.parse().expect("valid `smtp_to`"))
        .subject(template.title.clone());

    let m = if let Some(reply_to) = &smtp.reply_to {
        m.reply_to(reply_to.parse().expect("valid `smtp_reply_to`"))
    } else {
        m
    };

    let text = render_template(&template.text, &variables).expect("valid `template`");

    let m = if let Some(html) = &template.html {
        m.multipart(lettre::message::MultiPart::alternative_plain_html(
            text,
            render_template(html, &variables).expect("valid `template`"),
        ))
    } else {
        m.body(text)
    }
    .expect("valid `message`");

    use lettre::Transport;
    let sender = create_transport(smtp);

    match sender.send(&m) {
        Ok(_) => Ok(()),
        Err(error) => {
            error!(
                "Failed to send email to {}!\nlettre error: {}",
                address, error
            );

            murphy_config::capture_error(&error);

            Err(create_error!(EmailFailed))
        }
    }
}

pub fn validate_email(email: &str) -> Result<()> {
    // Make sure this is an actual email
    if !validator::validate_email(email) {
        return Err(create_error!(IncorrectData {
            with: "email".to_string()
        }));
    }

    // Check if the email is blacklisted
    if let Some(domain) = email.split('@').next_back() {
        if MURPHY_SOURCE_LIST.contains(&domain.to_string()) {
            return Err(create_error!(Blacklisted));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::EmailLanguage;

    #[test]
    fn email_language() {
        for (header, language) in [
            ("pl-PL,pl;q=0.9,en-US;q=0.8", EmailLanguage::Polish),
            ("en-GB,en;q=0.9,pl;q=0.8", EmailLanguage::English),
            ("de-DE,de;q=0.9,pl;q=0.5", EmailLanguage::Polish),
            ("PL", EmailLanguage::Polish),
            ("ja", EmailLanguage::English),
            ("*", EmailLanguage::English),
            ("", EmailLanguage::English),
        ] {
            assert_eq!(EmailLanguage::from_header(header), language, "{header}");
        }
    }
}
