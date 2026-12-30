use matrix_sdk::{
    ClientBuildError, HttpError,
    authentication::oauth::{
        OAuthError,
        error::{OAuthAuthorizationCodeError, OAuthClientRegistrationError, OAuthDiscoveryError},
    },
    encryption::{recovery::RecoveryError, secret_storage::SecretStorageError},
    ruma::api::error::ErrorKind,
};

/// Everything that can go wrong, worded for the person holding the phone.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Can’t reach the server. Check your connection and try again.")]
    Offline,
    #[error("There’s no Matrix server at that address.")]
    NoServer,
    #[error("That server’s connection isn’t secure, so it can’t be used.")]
    Insecure,
    #[error("Wrong username or password.")]
    WrongPassword,
    #[error("That account has been switched off by its server.")]
    Deactivated,
    #[error("Too many tries. Wait a minute, then try again.")]
    TooManyTries,
    #[error("That server only accepts apps it already knows. Ask its owner for a client ID.")]
    NeedsClientId,
    #[error("Sign-in was cancelled.")]
    Cancelled,
    #[error("Sign-in was interrupted. Please start again.")]
    Interrupted,
    #[error("You’ve been signed out. Please sign in again.")]
    SignedOut,
    #[error("Nobody has that name. Check the spelling.")]
    NoSuchPerson,
    #[error("They’re not on your list any more. Add them again to send photos.")]
    NotAFriend,
    #[error("That’s you.")]
    Yourself,
    #[error("That recovery key doesn’t match. Check it and try again.")]
    WrongRecoveryKey,
    #[error(
        "Another app has already set up recovery for this account. Enter that recovery key instead."
    )]
    RecoveryExists,
    #[error("This phone couldn’t save that. Check that it isn’t full.")]
    Storage(String),
    #[error("The server said no: {0}")]
    Server(String),
    #[error("Something went wrong. Please try again.")]
    Other(String),
}

impl Error {
    /// The technical cause, for logs. Never shown to people.
    pub fn detail(&self) -> String {
        match self {
            Self::Storage(cause) | Self::Other(cause) => format!("{self} ({cause})"),
            _ => self.to_string(),
        }
    }
}

impl From<HttpError> for Error {
    fn from(error: HttpError) -> Self {
        let Some(api) = error.as_client_api_error() else {
            return match error {
                // Either nothing answered, or something in between did: a hotel's sign-in page,
                // a proxy with its server down.
                HttpError::Reqwest(_) | HttpError::Api(_) => Self::Offline,
                HttpError::RefreshToken(_) => Self::SignedOut,
                HttpError::Cached(cause) => Self::Other(cause.to_string()),
                other => Self::Other(other.to_string()),
            };
        };
        match api.error_kind() {
            Some(ErrorKind::LimitExceeded(_)) => Self::TooManyTries,
            Some(ErrorKind::UserDeactivated) => Self::Deactivated,
            Some(ErrorKind::UnknownToken(_) | ErrorKind::MissingToken) => Self::SignedOut,
            _ if api.status_code.is_server_error() => Self::Offline,
            _ => Self::Server(server_words(api)),
        }
    }
}

fn server_words(error: &matrix_sdk::ruma::api::error::Error) -> String {
    use matrix_sdk::ruma::api::error::ErrorBody;
    match &error.body {
        ErrorBody::Standard(body) if !body.message.is_empty() => body.message.clone(),
        _ => error.status_code.to_string(),
    }
}

impl From<matrix_sdk::Error> for Error {
    fn from(error: matrix_sdk::Error) -> Self {
        match error {
            matrix_sdk::Error::Http(http) => (*http).into(),
            matrix_sdk::Error::OAuth(oauth) => (*oauth).into(),
            matrix_sdk::Error::Io(io) => Self::Storage(io.to_string()),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<ClientBuildError> for Error {
    fn from(error: ClientBuildError) -> Self {
        match error {
            ClientBuildError::Http(http) => http.into(),
            ClientBuildError::SqliteStore(store) => Self::Storage(store.to_string()),
            ClientBuildError::Url(_)
            | ClientBuildError::InvalidServerName
            | ClientBuildError::AutoDiscovery(_) => Self::NoServer,
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<OAuthError> for Error {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::ClientRegistration(OAuthClientRegistrationError::NotSupported)
            | OAuthError::NotRegistered => Self::NeedsClientId,
            OAuthError::AuthorizationCode(OAuthAuthorizationCodeError::Cancelled) => {
                Self::Cancelled
            }
            OAuthError::AuthorizationCode(OAuthAuthorizationCodeError::InvalidState) => {
                Self::Interrupted
            }
            OAuthError::Discovery(OAuthDiscoveryError::Http(http)) => http.into(),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<RecoveryError> for Error {
    fn from(error: RecoveryError) -> Self {
        match error {
            RecoveryError::BackupExistsOnServer => Self::RecoveryExists,
            RecoveryError::Sdk(sdk) => sdk.into(),
            RecoveryError::SecretStorage(SecretStorageError::SecretStorageKey(_)) => {
                Self::WrongRecoveryKey
            }
            RecoveryError::SecretStorage(SecretStorageError::Sdk(sdk)) => sdk.into(),
            other => Self::Other(other.to_string()),
        }
    }
}

/// Whether trying the same thing again later could work.
pub(crate) fn is_temporary(error: &Error) -> bool {
    matches!(
        error,
        Error::Offline | Error::TooManyTries | Error::SignedOut | Error::Storage(_)
    )
}
