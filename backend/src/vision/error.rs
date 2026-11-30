//! Error definitions and categorization for multi-provider vision operations.
//!
//! Categorizes errors to support intelligent failover, backoff retry, and provider cooldown decisions.

use std::fmt;

/// Distinct error categories for vision provider execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VisionErrorCategory {
    /// Rate limit reached on provider API (429 Too Many Requests).
    RateLimited,
    /// Account or project quota completely exhausted (e.g. 403/429 Quota Exceeded).
    QuotaExhausted,
    /// Provider backend is unavailable, crashed, or down (e.g. HTTP 500, 502, 503, 504).
    ProviderUnavailable,
    /// Request timed out waiting for provider response.
    Timeout,
    /// Invalid API key, unauthorized scope, or missing credentials (e.g. HTTP 401, 403).
    AuthenticationError,
    /// Provider configuration error (e.g. invalid model name, unsupported parameters).
    ConfigurationError,
    /// Model returned an unparseable response, malformed JSON, or unexpected schema.
    InvalidResponse,
    /// Model responded successfully but could not extract valid metadata from the image.
    ExtractionFailed,
}

impl fmt::Display for VisionErrorCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RateLimited => write!(f, "RateLimited"),
            Self::QuotaExhausted => write!(f, "QuotaExhausted"),
            Self::ProviderUnavailable => write!(f, "ProviderUnavailable"),
            Self::Timeout => write!(f, "Timeout"),
            Self::AuthenticationError => write!(f, "AuthenticationError"),
            Self::ConfigurationError => write!(f, "ConfigurationError"),
            Self::InvalidResponse => write!(f, "InvalidResponse"),
            Self::ExtractionFailed => write!(f, "ExtractionFailed"),
        }
    }
}

/// Structured error produced by a vision provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisionError {
    /// Rate limit exceeded.
    RateLimited {
        provider: String,
        retry_after_secs: Option<u64>,
        message: String,
    },
    /// Billing or project quota exhausted.
    QuotaExhausted {
        provider: String,
        message: String,
    },
    /// Upstream provider service unavailable or network error.
    ProviderUnavailable {
        provider: String,
        status_code: Option<u16>,
        message: String,
    },
    /// Execution timed out.
    Timeout {
        provider: String,
        timeout_secs: u64,
        message: String,
    },
    /// Authentication or credential error.
    AuthenticationError {
        provider: String,
        message: String,
    },
    /// Misconfiguration error.
    ConfigurationError {
        provider: String,
        message: String,
    },
    /// Malformed or unexpected response from provider.
    InvalidResponse {
        provider: String,
        details: String,
    },
    /// Model failed to extract or recognize any valid metadata.
    ExtractionFailed {
        provider: String,
        reason: String,
    },
}

impl VisionError {
    /// Returns the general error category for this error.
    pub fn category(&self) -> VisionErrorCategory {
        match self {
            Self::RateLimited { .. } => VisionErrorCategory::RateLimited,
            Self::QuotaExhausted { .. } => VisionErrorCategory::QuotaExhausted,
            Self::ProviderUnavailable { .. } => VisionErrorCategory::ProviderUnavailable,
            Self::Timeout { .. } => VisionErrorCategory::Timeout,
            Self::AuthenticationError { .. } => VisionErrorCategory::AuthenticationError,
            Self::ConfigurationError { .. } => VisionErrorCategory::ConfigurationError,
            Self::InvalidResponse { .. } => VisionErrorCategory::InvalidResponse,
            Self::ExtractionFailed { .. } => VisionErrorCategory::ExtractionFailed,
        }
    }

    /// Returns the provider identifier associated with this error.
    pub fn provider(&self) -> &str {
        match self {
            Self::RateLimited { provider, .. }
            | Self::QuotaExhausted { provider, .. }
            | Self::ProviderUnavailable { provider, .. }
            | Self::Timeout { provider, .. }
            | Self::AuthenticationError { provider, .. }
            | Self::ConfigurationError { provider, .. }
            | Self::InvalidResponse { provider, .. }
            | Self::ExtractionFailed { provider, .. } => provider,
        }
    }

    /// Determines if this error is retryable on the same provider.
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::RateLimited { retry_after_secs, .. } => {
                // If retry_after is specified and exceeds 10s, failover immediately instead of hanging
                retry_after_secs.map_or(true, |secs| secs <= 10)
            }
            Self::Timeout { .. } => true,
            Self::ProviderUnavailable { .. } => true,
            // Authentication, configuration, and quota exhaustion should fail over, not retry the same provider
            Self::AuthenticationError { .. } => false,
            Self::ConfigurationError { .. } => false,
            Self::QuotaExhausted { .. } => false,
            Self::InvalidResponse { .. } => false,
            Self::ExtractionFailed { .. } => false,
        }
    }

    /// Determines if failover to the next configured provider should occur.
    pub fn is_failover_eligible(&self) -> bool {
        // All provider-level failures are eligible for failover to another provider
        true
    }

    /// Determines if this error warrants placing the provider into a temporary cooldown state.
    pub fn should_trigger_cooldown(&self) -> bool {
        match self {
            Self::QuotaExhausted { .. } => true,
            Self::AuthenticationError { .. } => true,
            Self::ConfigurationError { .. } => true,
            Self::RateLimited { .. } => true,
            Self::ProviderUnavailable { .. } => true,
            Self::Timeout { .. } => false,
            Self::InvalidResponse { .. } => false,
            Self::ExtractionFailed { .. } => false,
        }
    }
}

impl fmt::Display for VisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RateLimited { provider, retry_after_secs, message } => {
                write!(f, "[{}] Rate limited (retry after {:?}s): {}", provider, retry_after_secs, message)
            }
            Self::QuotaExhausted { provider, message } => {
                write!(f, "[{}] Quota exhausted: {}", provider, message)
            }
            Self::ProviderUnavailable { provider, status_code, message } => {
                write!(f, "[{}] Provider unavailable (status: {:?}): {}", provider, status_code, message)
            }
            Self::Timeout { provider, timeout_secs, message } => {
                write!(f, "[{}] Timed out after {}s: {}", provider, timeout_secs, message)
            }
            Self::AuthenticationError { provider, message } => {
                write!(f, "[{}] Authentication error: {}", provider, message)
            }
            Self::ConfigurationError { provider, message } => {
                write!(f, "[{}] Configuration error: {}", provider, message)
            }
            Self::InvalidResponse { provider, details } => {
                write!(f, "[{}] Invalid response: {}", provider, details)
            }
            Self::ExtractionFailed { provider, reason } => {
                write!(f, "[{}] Extraction failed: {}", provider, reason)
            }
        }
    }
}

impl std::error::Error for VisionError {}

/// Represents an aggregated failure when all configured providers failed or were unavailable.
#[derive(Debug, Clone)]
pub struct VisionFailoverError {
    /// Ordered list of attempts and their errors.
    pub attempts: Vec<VisionError>,
    /// Summary error message.
    pub message: String,
}

impl fmt::Display for VisionFailoverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Vision extraction failed across all {} provider attempt(s): {}",
            self.attempts.len(),
            self.message
        )
    }
}

impl std::error::Error for VisionFailoverError {}
