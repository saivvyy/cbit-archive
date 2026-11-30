//! Unified trait interface for vision AI providers.
//!
//! Enforces provider identification, model configuration, availability checking,
//! and normalized metadata extraction without leaking provider-specific details.

use std::future::Future;
use std::pin::Pin;

use crate::vision::error::VisionError;
use crate::vision::types::{NormalizedMetadataResult, VisionImageInput};

/// Pinned, boxed future type for object-safe asynchronous provider methods.
pub type VisionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Common interface that all vision AI providers (Gemini, OpenAI, Anthropic, Custom, Mocks) must implement.
pub trait VisionProvider: Send + Sync {
    /// Returns the unique provider identifier (e.g. "openai", "gemini", "mock").
    fn id(&self) -> &str;

    /// Returns the model identifier configured for this provider (e.g. "gpt-4o", "gemini-1.5-pro").
    fn model(&self) -> &str;

    /// Returns whether this provider is currently enabled in configuration.
    fn is_enabled(&self) -> bool;

    /// Checks if the provider is currently available (accounting for cooldowns, circuit breakers, or health).
    fn is_available<'a>(&'a self) -> VisionFuture<'a, bool> {
        Box::pin(async move { self.is_enabled() })
    }

    /// Extracts normalized metadata from a page image.
    ///
    /// Provider-specific request serialization, HTTP calls, retries, and raw output parsing
    /// must be handled internally and mapped strictly into `NormalizedMetadataResult` or `VisionError`.
    fn extract_metadata<'a>(
        &'a self,
        image: &'a VisionImageInput,
    ) -> VisionFuture<'a, Result<NormalizedMetadataResult, VisionError>>;
}
