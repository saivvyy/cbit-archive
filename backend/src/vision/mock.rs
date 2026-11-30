//! Mock vision provider implementation for testing and development.
//!
//! Allows simulating extraction outcomes, retries, latency, and specific error categories
//! without network dependencies or external credentials.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use crate::vision::error::VisionError;
use crate::vision::provider::{VisionFuture, VisionProvider};
use crate::vision::types::{NormalizedMetadataResult, VisionImageInput};

/// Behavioral outcome configured for a mock provider.
#[derive(Clone)]
pub enum MockOutcome {
    /// Return a predefined successful extraction result.
    Success(NormalizedMetadataResult),
    /// Return a specific error.
    Failure(VisionError),
    /// Sequence of outcomes consumed on successive attempts (useful for simulating retry then success).
    Sequence(Vec<Result<NormalizedMetadataResult, VisionError>>),
}

/// A configurable mock provider implementing `VisionProvider`.
pub struct MockVisionProvider {
    id: String,
    model: String,
    enabled: bool,
    latency: Duration,
    outcome: Arc<Mutex<MockOutcome>>,
    invocations: Arc<AtomicUsize>,
}

impl MockVisionProvider {
    /// Creates a mock provider with an initial outcome.
    pub fn new(id: impl Into<String>, model: impl Into<String>, outcome: MockOutcome) -> Self {
        Self {
            id: id.into(),
            model: model.into(),
            enabled: true,
            latency: Duration::from_millis(0),
            outcome: Arc::new(Mutex::new(outcome)),
            invocations: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Sets the enabled state.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Adds simulated execution latency.
    pub fn with_latency(mut self, latency: Duration) -> Self {
        self.latency = latency;
        self
    }

    /// Returns the number of times this provider was invoked.
    pub fn invocation_count(&self) -> usize {
        self.invocations.load(Ordering::SeqCst)
    }

    /// Resets the invocation counter.
    pub fn reset_invocation_count(&self) {
        self.invocations.store(0, Ordering::SeqCst);
    }
}

impl VisionProvider for MockVisionProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn extract_metadata<'a>(
        &'a self,
        _image: &'a VisionImageInput,
    ) -> VisionFuture<'a, Result<NormalizedMetadataResult, VisionError>> {
        Box::pin(async move {
            self.invocations.fetch_add(1, Ordering::SeqCst);

            if self.latency > Duration::ZERO {
                tokio::time::sleep(self.latency).await;
            }

            let mut outcome_guard = self.outcome.lock().await;
            match &mut *outcome_guard {
                MockOutcome::Success(res) => Ok(res.clone()),
                MockOutcome::Failure(err) => Err(err.clone()),
                MockOutcome::Sequence(seq) => {
                    if !seq.is_empty() {
                        seq.remove(0)
                    } else {
                        Err(VisionError::ExtractionFailed {
                            provider: self.id.clone(),
                            reason: "Mock outcome sequence exhausted".into(),
                        })
                    }
                }
            }
        })
    }
}
