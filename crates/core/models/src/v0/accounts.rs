auto_derived!(
    /// # Change Email Data
    pub struct DataChangeEmail {
        /// Valid email address
        pub email: String,
        /// Current password
        pub current_password: String,
    }

    /// # Change Data
    pub struct DataChangePassword {
        /// New password
        pub password: String,
        /// Current password
        pub current_password: String,
    }

    /// # Account Deletion Token
    pub struct DataAccountDeletion {
        /// Deletion token
        pub token: String,
    }

    /// # Account Data
    pub struct DataCreateAccount {
        /// Valid email address
        pub email: String,
        /// Password
        pub password: String,
        /// Username to use once the email is verified
        pub username: Option<String>,
        /// Invite code
        pub invite: Option<String>,
        /// Captcha verification code
        pub captcha: Option<String>,
    }

    /// # Email Code
    pub struct DataVerifyCode {
        /// Email address used to sign up
        pub email: String,
        /// Code from the email
        pub code: String,
    }

    /// # External Login
    pub struct DataExternalLogin {
        /// Account that the other service has linked before
        pub account_id: Option<String>,
        /// Verified email address, used to create an account
        pub email: Option<String>,
        /// Username to use if it is free
        pub username: Option<String>,
        /// Display name for a new account
        pub display_name: Option<String>,
        /// Name of the session
        pub friendly_name: Option<String>,
    }

    /// # Username Availability
    pub struct UsernameAvailability {
        /// Whether nobody uses this name
        pub available: bool,
        /// Similar names that are free, only filled if this one is taken
        pub suggestions: Vec<String>,
    }

    pub struct AccountInfo {
        #[serde(rename = "_id")]
        pub id: String,
        pub email: String,
    }

    /// # Password Reset
    pub struct DataPasswordReset {
        /// Reset token
        pub token: String,

        /// New password
        pub password: String,

        /// Whether to logout all sessions
        #[serde(default)]
        pub remove_sessions: bool,
    }

    /// # Resend Information
    pub struct DataResendVerification {
        /// Email associated with the account
        pub email: String,
        /// Captcha verification code
        pub captcha: Option<String>,
    }

    /// # Reset Information
    pub struct DataSendPasswordReset {
        /// Email associated with the account
        pub email: String,
        /// Captcha verification code
        pub captcha: Option<String>,
    }
);