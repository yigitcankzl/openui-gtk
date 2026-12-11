//! Structured errors returned by the SDK. The SDK never panics on bad model output or on a
//! call that is not supported yet; it returns an [`Error`] with a machine-readable [`ErrorKind`].

use std::fmt;

/// What went wrong, for programmatic handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The feature is part of the frozen API but not implemented in this release.
    NotImplemented,
    /// The `LibrarySpec` JSON could not be read.
    InvalidLibrary,
    /// An argument was rejected (empty name, bad value).
    InvalidArgument,
    /// The call is not valid in the view's current lifecycle state (e.g. `push` after `finish`).
    InvalidState,
    /// A configured limit was exceeded (source bytes, nesting, ...).
    LimitExceeded,
    /// The view was dropped or reset; the request belongs to an older generation.
    Stale,
}

/// An SDK error: a kind plus an English message for logs and diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    message: String,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    /// Shorthand for an [`ErrorKind::NotImplemented`] error naming the feature.
    pub fn not_implemented(feature: &str) -> Self {
        Self::new(ErrorKind::NotImplemented, format!("{feature} is not implemented yet"))
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Error {}

/// `Result` with the SDK [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
