use super::*;

impl From<crate::Account> for AccountInfo {
    fn from(item: crate::Account) -> Self {
        AccountInfo {
            id: item.id,
            email: item.email,
        }
    }
}

impl From<crate::MFATicket> for MFATicket {
    fn from(value: crate::MFATicket) -> Self {
        MFATicket {
            id: value.id,
            account_id: value.account_id,
            token: value.token,
            validated: value.validated,
            authorised: value.authorised,
            last_totp_code: value.last_totp_code,
        }
    }
}

impl From<crate::MultiFactorAuthentication> for MultiFactorStatus {
    fn from(item: crate::MultiFactorAuthentication) -> Self {
        MultiFactorStatus {
            // email_otp: item.enable_email_otp,
            // trusted_handover: item.enable_trusted_handover,
            // email_mfa: item.enable_email_mfa,
            totp_mfa: !item.totp_token.is_disabled(),
            // security_key_mfa: item.security_key_token.is_some(),
            recovery_active: !item.recovery_codes.is_empty(),
            ..Default::default()
        }
    }
}

impl From<crate::MFAMethod> for MFAMethod {
    fn from(value: crate::MFAMethod) -> Self {
        match value {
            crate::MFAMethod::Password => MFAMethod::Password,
            crate::MFAMethod::Recovery => MFAMethod::Recovery,
            crate::MFAMethod::Totp => MFAMethod::Totp,
        }
    }
}

impl From<crate::Session> for SessionInfo {
    fn from(item: crate::Session) -> Self {
        SessionInfo {
            id: item.id,
            name: item.name,
        }
    }
}

impl From<crate::Session> for Session {
    fn from(value: crate::Session) -> Self {
        Session {
            id: value.id,
            user_id: value.user_id,
            token: value.token,
            name: value.name,
            last_seen: value.last_seen,
            origin: value.origin,
            subscription: value.subscription.map(Into::into),
        }
    }
}

impl From<crate::WebPushSubscription> for WebPushSubscription {
    fn from(value: crate::WebPushSubscription) -> Self {
        WebPushSubscription {
            endpoint: value.endpoint,
            p256dh: value.p256dh,
            auth: value.auth,
        }
    }
}

impl From<WebPushSubscription> for crate::WebPushSubscription {
    fn from(value: WebPushSubscription) -> Self {
        crate::WebPushSubscription {
            endpoint: value.endpoint,
            p256dh: value.p256dh,
            auth: value.auth,
        }
    }
}
