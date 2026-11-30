//! Central provider manager orchestrating priority-based provider selection,
//! retries, cooldowns, execution tracking, and cascading failover.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::RwLock;

use crate::vision::config::VisionSystemConfig;
use crate::vision::error::{VisionError, VisionFailoverError};
use crate::vision::provider::VisionProvider;
use crate::vision::types::{NormalizedMetadataResult, ProviderExecutionMetadata, VisionImageInput};

/// Central manager that registers, selects, and executes vision AI providers with failover.
pub struct VisionProviderManager {
    config: VisionSystemConfig,
    providers: HashMap<String, Arc<dyn VisionProvider>>,
    cooldowns: Arc<RwLock<HashMap<String, Instant>>>,
}

impl VisionProviderManager {
    /// Creates a new `VisionProviderManager` with the provided configuration.
    pub fn new(config: VisionSystemConfig) -> Self {
        Self {
            config,
            providers: HashMap::new(),
            cooldowns: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Creates a `VisionProviderManager` auto-registering standard configured providers (e.g. Gemini).
    pub fn from_config(config: VisionSystemConfig) -> Self {
        let mut manager = Self::new(config.clone());
        if let Some(gemini_cfg) = config.get_provider_config("gemini") {
            if config.zero_cost_only && !config.is_provider_zero_cost_eligible("gemini") {
                let reason = crate::vision::policy::check_zero_cost_eligibility("gemini", &gemini_cfg.model);
                tracing::warn!(
                    model = %gemini_cfg.model,
                    reason = ?reason,
                    "[ZERO-COST POLICY] Gemini provider blocked by zero-cost policy"
                );
            } else if gemini_cfg.enabled && gemini_cfg.has_api_key() {
                manager.register_provider(Arc::new(
                    crate::vision::gemini::GeminiVisionProvider::new(gemini_cfg.clone())
                        .with_zero_cost_only(config.zero_cost_only),
                ));
            } else {
                tracing::debug!("Gemini provider not auto-registered: disabled or missing API key");
            }
        }
        if let Some(glm_cfg) = config.get_provider_config("glm") {
            if config.zero_cost_only && !config.is_provider_zero_cost_eligible("glm") {
                let reason = crate::vision::policy::check_zero_cost_eligibility("glm", &glm_cfg.model);
                tracing::warn!(
                    model = %glm_cfg.model,
                    reason = ?reason,
                    "[ZERO-COST POLICY] GLM provider blocked by zero-cost policy"
                );
            } else if glm_cfg.enabled && glm_cfg.has_api_key() {
                manager.register_provider(Arc::new(
                    crate::vision::glm::GlmVisionProvider::new(glm_cfg.clone())
                        .with_zero_cost_only(config.zero_cost_only),
                ));
            } else {
                tracing::debug!("GLM provider not auto-registered: disabled or missing API key");
            }
        }
        if let Some(groq_cfg) = config.get_provider_config("groq") {
            if config.zero_cost_only && !config.is_provider_zero_cost_eligible("groq") {
                let reason = crate::vision::policy::check_zero_cost_eligibility("groq", &groq_cfg.model);
                tracing::warn!(
                    model = %groq_cfg.model,
                    reason = ?reason,
                    "[ZERO-COST POLICY] Groq provider blocked by zero-cost policy"
                );
            } else if groq_cfg.enabled && groq_cfg.has_api_key() {
                manager.register_provider(Arc::new(
                    crate::vision::groq::GroqVisionProvider::new(groq_cfg.clone()),
                ));
            } else {
                tracing::debug!("Groq provider not auto-registered: disabled or missing API key");
            }
        }
        if let Some(openrouter_cfg) = config.get_provider_config("openrouter") {
            if config.zero_cost_only && !config.is_provider_zero_cost_eligible("openrouter") {
                let reason = crate::vision::policy::check_zero_cost_eligibility("openrouter", &openrouter_cfg.model);
                tracing::warn!(
                    model = %openrouter_cfg.model,
                    reason = ?reason,
                    "[ZERO-COST POLICY] OpenRouter provider blocked by zero-cost policy"
                );
            } else if openrouter_cfg.enabled && openrouter_cfg.has_api_key() {
                manager.register_provider(Arc::new(
                    crate::vision::openrouter::OpenRouterVisionProvider::new(openrouter_cfg.clone()),
                ));
            } else {
                tracing::debug!("OpenRouter provider not auto-registered: disabled or missing API key");
            }
        }
        manager
    }

    /// Registers a vision provider implementation.
    pub fn register_provider(&mut self, provider: Arc<dyn VisionProvider>) {
        let id = provider.id().to_lowercase();
        tracing::debug!(provider = %id, model = %provider.model(), "Registered vision provider");
        self.providers.insert(id, provider);
    }

    /// Returns a registered provider by its identifier.
    pub fn get_provider(&self, provider_id: &str) -> Option<Arc<dyn VisionProvider>> {
        self.providers.get(&provider_id.to_lowercase()).cloned()
    }

    /// Returns true if a provider is registered.
    pub fn is_provider_registered(&self, provider_id: &str) -> bool {
        self.providers.contains_key(&provider_id.to_lowercase())
    }

    /// Returns the system configuration reference.
    pub fn config(&self) -> &VisionSystemConfig {
        &self.config
    }

    /// Updates the system configuration.
    pub fn set_config(&mut self, config: VisionSystemConfig) {
        self.config = config;
    }

    /// Checks if a provider is currently under an active cooldown period.
    pub async fn is_in_cooldown(&self, provider_id: &str) -> bool {
        let key = provider_id.to_lowercase();
        {
            let cooldowns = self.cooldowns.read().await;
            if let Some(until) = cooldowns.get(&key) {
                if Instant::now() < *until {
                    return true;
                }
            } else {
                return false;
            }
        }
        let mut cooldowns = self.cooldowns.write().await;
        if let Some(until) = cooldowns.get(&key) {
            if Instant::now() >= *until {
                cooldowns.remove(&key);
                return false;
            } else {
                return true;
            }
        }
        false
    }

    /// Triggers a temporary cooldown for a provider.
    pub async fn trigger_cooldown(&self, provider_id: &str, duration: Duration) {
        let key = provider_id.to_lowercase();
        let until = Instant::now() + duration;
        tracing::warn!(
            provider = %key,
            cooldown_secs = duration.as_secs(),
            "Placing vision provider into temporary cooldown"
        );
        let mut cooldowns = self.cooldowns.write().await;
        cooldowns.insert(key, until);
    }

    /// Clears any active cooldown for a provider.
    pub async fn clear_cooldown(&self, provider_id: &str) {
        let key = provider_id.to_lowercase();
        let mut cooldowns = self.cooldowns.write().await;
        cooldowns.remove(&key);
    }

    /// Resolves enabled candidate providers in configured priority order, excluding providers on cooldown.
    pub async fn select_candidate_providers(&self) -> Vec<Arc<dyn VisionProvider>> {
        let priority_ids = self.config.get_active_providers_in_priority_order();
        let mut candidates = Vec::new();

        for id in priority_ids {
            match self.providers.get(&id) {
                Some(provider) => {
                    if self.config.zero_cost_only
                        && !crate::vision::policy::is_model_zero_cost_allowed(provider.id(), provider.model())
                    {
                        tracing::warn!(
                            provider = %id,
                            model = %provider.model(),
                            "[ZERO-COST POLICY] Skipping provider because its model violates zero-cost policy"
                        );
                        continue;
                    }
                    if !provider.is_enabled() {
                        tracing::debug!(provider = %id, "Skipping provider because it is disabled on provider instance");
                        continue;
                    }
                    if !provider.is_available().await {
                        tracing::debug!(provider = %id, "Skipping provider because it reported unavailable");
                        continue;
                    }
                    if self.is_in_cooldown(&id).await {
                        tracing::info!(provider = %id, "Skipping provider because it is currently in cooldown");
                        continue;
                    }
                    candidates.push(provider.clone());
                }
                None => {
                    tracing::debug!(provider = %id, "Configured provider is not registered in manager, skipping");
                }
            }
        }

        let candidate_names: Vec<&str> = candidates.iter().map(|p| p.id()).collect();
        tracing::info!(
            candidates = ?candidate_names,
            "Selected vision providers in priority order"
        );

        candidates
    }

    /// Executes metadata extraction on an image with automatic retry and provider failover.
    ///
    /// Never panics on provider failures; cascades through configured candidates.
    pub async fn extract_metadata(
        &self,
        image: &VisionImageInput,
    ) -> Result<NormalizedMetadataResult, VisionFailoverError> {
        let candidates = self.select_candidate_providers().await;
        if candidates.is_empty() {
            let msg = if !self.config.enabled {
                "Vision OCR is disabled by configuration".to_string()
            } else if self.config.zero_cost_only {
                "No active or available vision providers configured (zero-cost policy enforced)".to_string()
            } else {
                "No active or available vision providers configured".to_string()
            };
            tracing::warn!(reason = %msg, "Aborting vision extraction");
            return Err(VisionFailoverError {
                attempts: Vec::new(),
                message: msg,
            });
        }

        let mut failed_attempts = Vec::new();

        for provider in candidates {
            let provider_id = provider.id().to_lowercase();
            let model_name = provider.model().to_string();

            let provider_cfg = self
                .config
                .get_provider_config(&provider_id)
                .cloned()
                .unwrap_or_else(|| {
                    crate::vision::config::SingleProviderConfig::new(&provider_id, &model_name)
                });

            let timeout_duration = Duration::from_secs(provider_cfg.timeout_secs.max(1));
            let max_retries = provider_cfg.max_retries;
            let mut backoff = Duration::from_millis(provider_cfg.retry_backoff_ms.max(50));

            let mut attempt = 0;
            let mut last_error = None;

            while attempt <= max_retries {
                attempt += 1;
                let start_time = Instant::now();

                tracing::info!(
                    provider = %provider_id,
                    model = %model_name,
                    attempt = attempt,
                    max_attempts = max_retries + 1,
                    page = image.page_number,
                    "Attempting vision metadata extraction"
                );

                let extract_future = provider.extract_metadata(image);
                let execution_result = tokio::time::timeout(timeout_duration, extract_future).await;
                let elapsed_ms = start_time.elapsed().as_millis() as u64;

                match execution_result {
                    Ok(Ok(mut result)) => {
                        let effective_model = result
                            .provider_metadata
                            .as_ref()
                            .map(|m| m.model_name.clone())
                            .unwrap_or_else(|| model_name.clone());

                        tracing::info!(
                            provider = %provider_id,
                            configured_model = %model_name,
                            model = %effective_model,
                            duration_ms = elapsed_ms,
                            attempts = attempt,
                            "Vision metadata extraction succeeded"
                        );

                        // Clear any active cooldown on successful execution
                        self.clear_cooldown(&provider_id).await;

                        result.provider_metadata = Some(ProviderExecutionMetadata {
                            provider_id: provider_id.clone(),
                            model_name: effective_model,
                            duration_ms: elapsed_ms,
                            attempts: attempt,
                        });

                        return Ok(result);
                    }
                    Ok(Err(err)) => {
                        let category = err.category();
                        let is_retryable = err.is_retryable();

                        tracing::warn!(
                            provider = %provider_id,
                            model = %model_name,
                            category = %category,
                            is_retryable = is_retryable,
                            duration_ms = elapsed_ms,
                            attempt = attempt,
                            error = %err,
                            "Vision metadata extraction attempt failed"
                        );

                        // If non-retryable fatal error, trigger cooldown immediately
                        if !is_retryable && err.should_trigger_cooldown() {
                            let cooldown_dur = match &err {
                                VisionError::RateLimited { retry_after_secs: Some(secs), .. } => {
                                    Duration::from_secs((*secs).clamp(1, 300))
                                }
                                _ => Duration::from_secs(provider_cfg.cooldown_secs),
                            };
                            self.trigger_cooldown(&provider_id, cooldown_dur).await;
                        }

                        last_error = Some(err);

                        if is_retryable && attempt <= max_retries {
                            tracing::info!(
                                provider = %provider_id,
                                backoff_ms = backoff.as_millis(),
                                "Retrying provider after backoff"
                            );
                            tokio::time::sleep(backoff).await;
                            backoff = (backoff * 2).min(Duration::from_secs(10));
                        } else {
                            // If all retries exhausted on a retryable error that warrants cooldown
                            if let Some(ref final_err) = last_error {
                                if final_err.should_trigger_cooldown() {
                                    let cooldown_dur = match final_err {
                                        VisionError::RateLimited { retry_after_secs: Some(secs), .. } => {
                                            Duration::from_secs((*secs).clamp(1, 300))
                                        }
                                        _ => Duration::from_secs(provider_cfg.cooldown_secs),
                                    };
                                    self.trigger_cooldown(&provider_id, cooldown_dur).await;
                                }
                            }
                            break;
                        }
                    }
                    Err(_elapsed) => {
                        let timeout_err = VisionError::Timeout {
                            provider: provider_id.clone(),
                            timeout_secs: provider_cfg.timeout_secs,
                            message: format!(
                                "Extraction timed out after {}s",
                                provider_cfg.timeout_secs
                            ),
                        };

                        tracing::warn!(
                            provider = %provider_id,
                            model = %model_name,
                            timeout_secs = provider_cfg.timeout_secs,
                            attempt = attempt,
                            "Vision metadata extraction timed out"
                        );

                        last_error = Some(timeout_err);

                        if attempt <= max_retries {
                            tracing::info!(
                                provider = %provider_id,
                                backoff_ms = backoff.as_millis(),
                                "Retrying after timeout"
                            );
                            tokio::time::sleep(backoff).await;
                            backoff = (backoff * 2).min(Duration::from_secs(10));
                        } else {
                            // All attempts timed out. Trigger cooldown so other requests don't hang
                            self.trigger_cooldown(
                                &provider_id,
                                Duration::from_secs(provider_cfg.cooldown_secs),
                            )
                            .await;
                            break;
                        }
                    }
                }
            }

            if let Some(err) = last_error {
                failed_attempts.push(err);
                tracing::info!(
                    provider = %provider_id,
                    "Failing over to next vision provider"
                );
            }
        }

        tracing::error!(
            failed_providers_count = failed_attempts.len(),
            "All vision extraction providers failed"
        );

        Err(VisionFailoverError {
            attempts: failed_attempts,
            message: "All configured vision providers failed or were exhausted".into(),
        })
    }
}
