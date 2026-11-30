//! Configuration management for the multi-provider vision system.
//!
//! Handles global toggles, provider priorities, model specifications, timeouts,
//! retries, and cooldowns from environment variables with strict secret protection.

use std::collections::HashMap;
use std::fmt;

/// Minimum and maximum safety bounds for vision configuration.
pub const MIN_TIMEOUT_SECS: u64 = 1;
pub const MAX_TIMEOUT_SECS: u64 = 120;
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;

pub const MIN_RETRIES: u32 = 0;
pub const MAX_RETRIES: u32 = 5;
pub const DEFAULT_MAX_RETRIES: u32 = 2;

pub const MIN_BACKOFF_MS: u64 = 50;
pub const MAX_BACKOFF_MS: u64 = 10000;
pub const DEFAULT_BACKOFF_MS: u64 = 500;

pub const MIN_COOLDOWN_SECS: u64 = 5;
pub const MAX_COOLDOWN_SECS: u64 = 86400; // 24 hours max
pub const DEFAULT_COOLDOWN_SECS: u64 = 60;

/// Standard intended vision providers for CBIT Archive in default priority order.
pub const STANDARD_PROVIDERS: &[&str] = &["gemini", "glm", "groq", "openrouter"];

/// Returns the default provider priority list.
pub fn default_provider_priority() -> Vec<String> {
    STANDARD_PROVIDERS.iter().map(|&s| s.to_string()).collect()
}

/// Individual provider configuration settings.
#[derive(Clone)]
pub struct SingleProviderConfig {
    /// Provider identifier (e.g. "openai", "gemini", "mock").
    pub provider_id: String,
    /// Whether this specific provider is enabled.
    pub enabled: bool,
    /// Model name or identifier to use with this provider.
    pub model: String,
    /// Sensitive API key or bearer token. Never printed or exposed.
    api_key: Option<String>,
    /// Optional custom base endpoint URL.
    pub base_url: Option<String>,
    /// Request timeout in seconds.
    pub timeout_secs: u64,
    /// Maximum attempts for retryable errors.
    pub max_retries: u32,
    /// Initial backoff delay between retries in milliseconds.
    pub retry_backoff_ms: u64,
    /// Cooldown period in seconds if provider encounters quota or persistent failures.
    pub cooldown_secs: u64,
}

impl SingleProviderConfig {
    /// Creates a new provider config with default parameters.
    pub fn new(provider_id: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider_id: provider_id.into(),
            enabled: true,
            model: model.into(),
            api_key: None,
            base_url: None,
            timeout_secs: 30,
            max_retries: 2,
            retry_backoff_ms: 500,
            cooldown_secs: 60,
        }
    }

    /// Sets the API key.
    pub fn with_api_key(mut self, key: impl Into<String>) -> Self {
        let key_str = key.into().trim().to_string();
        if !key_str.is_empty() {
            self.api_key = Some(key_str);
        }
        self
    }

    /// Sets an optional custom base URL.
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        let u = url.into().trim().to_string();
        if !u.is_empty() {
            self.base_url = Some(u);
        }
        self
    }

    /// Retrieves the secret API key if set.
    pub fn api_key(&self) -> Option<&str> {
        self.api_key.as_deref()
    }

    /// Returns true if an API key has been configured.
    pub fn has_api_key(&self) -> bool {
        self.api_key.is_some()
    }
}

impl fmt::Debug for SingleProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SingleProviderConfig")
            .field("provider_id", &self.provider_id)
            .field("enabled", &self.enabled)
            .field("model", &self.model)
            .field(
                "api_key",
                &self.api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("base_url", &self.base_url)
            .field("timeout_secs", &self.timeout_secs)
            .field("max_retries", &self.max_retries)
            .field("retry_backoff_ms", &self.retry_backoff_ms)
            .field("cooldown_secs", &self.cooldown_secs)
            .finish()
    }
}

/// Global configuration for the vision OCR subsystem.
#[derive(Debug, Clone)]
pub struct VisionSystemConfig {
    /// Global feature toggle for vision-based OCR.
    pub enabled: bool,
    /// Whether strict zero-cost mode is enforced (only verified free-tier models allowed).
    pub zero_cost_only: bool,
    /// Ordered list of provider identifiers representing execution priority.
    pub priority: Vec<String>,
    /// Global default timeout in seconds.
    pub default_timeout_secs: u64,
    /// Global default maximum retries.
    pub default_max_retries: u32,
    /// Global default retry backoff in milliseconds.
    pub default_retry_backoff_ms: u64,
    /// Global default cooldown period in seconds.
    pub default_cooldown_secs: u64,
    /// Preprocessing configuration for first-page rendering (DPI, max dimension).
    pub preprocessing: crate::vision::preprocessing::PreprocessingConfig,
    /// Per-provider configuration map.
    pub providers: HashMap<String, SingleProviderConfig>,
}

impl Default for VisionSystemConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            zero_cost_only: false,
            priority: default_provider_priority(),
            default_timeout_secs: DEFAULT_TIMEOUT_SECS,
            default_max_retries: DEFAULT_MAX_RETRIES,
            default_retry_backoff_ms: DEFAULT_BACKOFF_MS,
            default_cooldown_secs: DEFAULT_COOLDOWN_SECS,
            preprocessing: crate::vision::preprocessing::PreprocessingConfig::default(),
            providers: HashMap::new(),
        }
    }
}

impl VisionSystemConfig {
    /// Returns a zero-cost default configuration (zero_cost_only: true).
    pub fn zero_cost_default() -> Self {
        Self {
            zero_cost_only: true,
            ..Default::default()
        }
    }

    /// Toggles the strict zero-cost policy on this configuration.
    pub fn with_zero_cost_only(mut self, enabled: bool) -> Self {
        self.zero_cost_only = enabled;
        self
    }

    /// Validates whether a specific provider is eligible under the active zero-cost policy.
    pub fn is_provider_zero_cost_eligible(&self, provider_id: &str) -> bool {
        if !self.zero_cost_only {
            return true;
        }
        let p_lower = provider_id.to_lowercase();
        if p_lower.starts_with("openrouter") {
            return false;
        }
        if let Some(cfg) = self.get_provider_config(&p_lower) {
            crate::vision::policy::is_model_zero_cost_allowed(&p_lower, &cfg.model)
        } else {
            true
        }
    }

    /// Loads configuration from environment variables (defaults zero_cost_only: true).
    pub fn from_env() -> Self {
        let env_map: HashMap<String, String> = std::env::vars().collect();
        let mut extra_providers = Vec::new();
        for key in env_map.keys() {
            if let Some(rest) = key.strip_prefix("VISION_PROVIDER_") {
                if let Some((prov, _field)) = rest.split_once('_') {
                    let prov_lower = prov.to_lowercase();
                    if !extra_providers.contains(&prov_lower) {
                        extra_providers.push(prov_lower);
                    }
                }
            }
        }
        Self::from_lookup_internal(|k| env_map.get(k).cloned(), extra_providers, true)
    }

    /// Loads configuration using a custom key-lookup function (useful for tests).
    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        Self::from_lookup_internal(lookup, Vec::new(), false)
    }

    /// Loads configuration enforcing zero_cost_only by default.
    pub fn from_lookup_zero_cost<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        Self::from_lookup_internal(lookup, Vec::new(), true)
    }

    fn from_lookup_internal<F>(
        lookup: F,
        extra_discovered_providers: Vec<String>,
        zero_cost_default: bool,
    ) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let enabled = lookup("VISION_OCR_ENABLED")
            .or_else(|| lookup("VISION_ENABLED"))
            .map(|v| v.trim().eq_ignore_ascii_case("true") || v.trim() == "1")
            .unwrap_or(false);

        let zero_cost_only = lookup("VISION_ZERO_COST_ONLY")
            .map(|v| v.trim().eq_ignore_ascii_case("true") || v.trim() == "1")
            .unwrap_or(zero_cost_default);

        let default_timeout_secs = lookup("VISION_DEFAULT_TIMEOUT_SECS")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_TIMEOUT_SECS)
            .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS);

        let default_max_retries = lookup("VISION_DEFAULT_MAX_RETRIES")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_MAX_RETRIES)
            .clamp(MIN_RETRIES, MAX_RETRIES);

        let default_retry_backoff_ms = lookup("VISION_DEFAULT_RETRY_BACKOFF_MS")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_BACKOFF_MS)
            .clamp(MIN_BACKOFF_MS, MAX_BACKOFF_MS);

        let default_cooldown_secs = lookup("VISION_DEFAULT_COOLDOWN_SECS")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_COOLDOWN_SECS)
            .clamp(MIN_COOLDOWN_SECS, MAX_COOLDOWN_SECS);

        let priority: Vec<String> = lookup("VISION_PROVIDER_PRIORITY")
            .map(|s| {
                let mut seen = std::collections::HashSet::new();
                let mut list = Vec::new();
                for p in s.split(',') {
                    let clean = p.trim().to_lowercase();
                    if !clean.is_empty() && seen.insert(clean.clone()) {
                        list.push(clean);
                    }
                }
                list
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(default_provider_priority);

        let mut providers = HashMap::new();

        // Discover configured providers: priority list + standard providers + extra discovered
        let mut provider_keys = priority.clone();
        for &standard in STANDARD_PROVIDERS {
            let s = standard.to_string();
            if !provider_keys.contains(&s) {
                provider_keys.push(s);
            }
        }
        if !provider_keys.contains(&"mock".to_string()) {
            provider_keys.push("mock".to_string());
        }
        for extra in extra_discovered_providers {
            if !provider_keys.contains(&extra) {
                provider_keys.push(extra);
            }
        }

        for provider_id in provider_keys {
            let prefix = format!("VISION_PROVIDER_{}_", provider_id.to_uppercase());

            let p_enabled = lookup(&format!("{}ENABLED", prefix))
                .map(|v| v.trim().eq_ignore_ascii_case("true") || v.trim() == "1")
                .unwrap_or(true);

            let default_model = if zero_cost_only {
                match provider_id.as_str() {
                    "gemini" => "gemini-3.5-flash",
                    "glm" => "glm-4.6v-flash",
                    "groq" => "qwen/qwen3.8-27b",
                    "openrouter" => "",
                    "mock" => "mock-vision-v1",
                    _ => "",
                }
            } else {
                match provider_id.as_str() {
                    "gemini" => "gemini-3.5-flash",
                    "glm" => "glm-4v-plus",
                    "groq" => "llama-3.2-11b-vision-preview",
                    "openrouter" => "meta-llama/llama-3.2-11b-vision-instruct",
                    "mock" => "mock-vision-v1",
                    _ => "",
                }
            };

            let p_model = lookup(&format!("{}MODEL", prefix))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| {
                    if !default_model.is_empty() {
                        default_model.to_string()
                    } else {
                        format!("{}-default", provider_id)
                    }
                });

            let p_api_key = lookup(&format!("{}API_KEY", prefix))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());

            let p_base_url = lookup(&format!("{}BASE_URL", prefix))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());

            let p_timeout = lookup(&format!("{}TIMEOUT_SECS", prefix))
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default_timeout_secs)
                .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS);

            let p_retries = lookup(&format!("{}MAX_RETRIES", prefix))
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default_max_retries)
                .clamp(MIN_RETRIES, MAX_RETRIES);

            let p_backoff = lookup(&format!("{}RETRY_BACKOFF_MS", prefix))
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default_retry_backoff_ms)
                .clamp(MIN_BACKOFF_MS, MAX_BACKOFF_MS);

            let p_cooldown = lookup(&format!("{}COOLDOWN_SECS", prefix))
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default_cooldown_secs)
                .clamp(MIN_COOLDOWN_SECS, MAX_COOLDOWN_SECS);

            let mut config = SingleProviderConfig::new(&provider_id, p_model);
            config.enabled = p_enabled;
            config.timeout_secs = p_timeout;
            config.max_retries = p_retries;
            config.retry_backoff_ms = p_backoff;
            config.cooldown_secs = p_cooldown;
            if let Some(key) = p_api_key {
                config = config.with_api_key(key);
            }
            if let Some(url) = p_base_url {
                config = config.with_base_url(url);
            }

            providers.insert(provider_id, config);
        }

        Self {
            enabled,
            zero_cost_only,
            priority,
            default_timeout_secs,
            default_max_retries,
            default_retry_backoff_ms,
            default_cooldown_secs,
            preprocessing: crate::vision::preprocessing::PreprocessingConfig::from_env(),
            providers,
        }
    }

    /// Returns the provider configuration for a specific provider ID.
    pub fn get_provider_config(&self, provider_id: &str) -> Option<&SingleProviderConfig> {
        self.providers.get(&provider_id.to_lowercase())
    }

    /// Returns ordered list of active (enabled) provider IDs in configured priority sequence.
    ///
    /// If `zero_cost_only` is true, providers that fail zero-cost eligibility are excluded.
    pub fn get_active_providers_in_priority_order(&self) -> Vec<String> {
        let mut active = Vec::new();
        for p in &self.priority {
            let p_lower = p.to_lowercase();
            let is_enabled = self
                .providers
                .get(&p_lower)
                .map(|cfg| cfg.enabled)
                .unwrap_or(true);
            if is_enabled {
                if self.zero_cost_only && !self.is_provider_zero_cost_eligible(&p_lower) {
                    tracing::info!(
                        provider = %p_lower,
                        "Excluding provider from active priority: disqualified under zero-cost policy"
                    );
                    continue;
                }
                if !active.contains(&p_lower) {
                    active.push(p_lower);
                }
            }
        }
        active
    }
}
