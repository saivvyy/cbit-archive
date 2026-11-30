//! Vision-based multi-provider metadata extraction and failover foundation.
//!
//! Provides a provider-agnostic architecture for vision AI models with normalized metadata results,
//! structured error categorization, priority-based failover, and credential-safe observability.

pub mod config;
pub mod error;
pub mod gemini;
pub mod glm;
pub mod groq;
pub mod manager;
pub mod mock;
pub mod openrouter;
pub mod policy;
pub mod preprocessing;
pub mod provider;
pub mod types;

pub use config::{SingleProviderConfig, VisionSystemConfig};
pub use error::{VisionError, VisionErrorCategory, VisionFailoverError};
pub use gemini::GeminiVisionProvider;
pub use glm::GlmVisionProvider;
pub use groq::GroqVisionProvider;
pub use manager::VisionProviderManager;
pub use mock::{MockOutcome, MockVisionProvider};
pub use openrouter::OpenRouterVisionProvider;
pub use policy::{check_zero_cost_eligibility, is_model_zero_cost_allowed, ZeroCostDisqualificationReason};
pub use preprocessing::{
    extract_metadata_from_pdf, generate_local_fallback_result, render_first_page_to_image,
    PreprocessingConfig, PreprocessingError,
};
pub use provider::{VisionFuture, VisionProvider};
pub use types::{
    ExtractedField, NormalizedMetadataResult, ProviderExecutionMetadata, VisionImageInput,
};
