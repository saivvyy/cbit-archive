//! Z.AI / Zhipu GLM vision AI provider adapter for CBIT question paper metadata extraction.
//!
//! Provides a production-safe implementation of `VisionProvider` targeting the GLM multimodal
//! Chat Completions API (`/chat/completions`) with OpenAI-compatible data URL image inputs,
//! structured JSON output parsing, credential masking, and comprehensive error mapping.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::registry;
use crate::vision::config::SingleProviderConfig;
use crate::vision::error::VisionError;
use crate::vision::policy::is_model_zero_cost_allowed;
use crate::vision::provider::{VisionFuture, VisionProvider};
use crate::vision::types::{
    ExtractedField, NormalizedMetadataResult, ProviderExecutionMetadata, VisionImageInput,
};

/// Default Z.AI / Zhipu AI Chat Completions base endpoint.
/// Note: Regional endpoints like `https://open.bigmodel.cn/api/paas/v4` can be configured via `VISION_PROVIDER_GLM_BASE_URL`.
pub const DEFAULT_GLM_BASE_URL: &str = "https://api.z.ai/api/paas/v4";

/// Default verified $0 free-tier Z.AI vision model.
pub const DEFAULT_GLM_MODEL: &str = "glm-4.6v-flash";

/// Minimum confidence required before a field is flagged uncertain.
pub const CONFIDENCE_UNCERTAIN_THRESHOLD: f32 = 0.70;

/// Strict Z.AI account concurrency cap (max 1 in-flight request).
pub const DEFAULT_GLM_MAX_CONCURRENCY: usize = 1;

/// Maximum bounded waiters in the Z.AI request queue before failing fast.
pub const DEFAULT_GLM_MAX_QUEUED: usize = 8;

/// Differentiated cooldown policy bounds for Z.AI GLM health tracking.
#[derive(Debug, Clone, Copy)]
pub struct GlmCooldownPolicy {
    pub connection_base: Duration,
    pub connection_max: Duration,
    pub timeout_base: Duration,
    pub timeout_max: Duration,
    pub rate_limit_default: Duration,
    pub rate_limit_max: Duration,
    pub unavailable_base: Duration,
    pub unavailable_max: Duration,
    pub invalid_model: Duration,
}

impl Default for GlmCooldownPolicy {
    fn default() -> Self {
        Self {
            connection_base: Duration::from_secs(10),
            connection_max: Duration::from_secs(30),
            timeout_base: Duration::from_secs(20),
            timeout_max: Duration::from_secs(60),
            rate_limit_default: Duration::from_secs(15),
            rate_limit_max: Duration::from_secs(300),
            unavailable_base: Duration::from_secs(20),
            unavailable_max: Duration::from_secs(120),
            invalid_model: Duration::from_secs(1800),
        }
    }
}

/// Failure category tracked per Z.AI model for differentiated cooldowns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlmFailureKind {
    ConnectionFailure,
    Timeout,
    RateLimited,
    ServiceUnavailable,
    InvalidOrUnsupportedModel,
}

/// Runtime health snapshot for a Z.AI model.
#[derive(Debug, Clone, Default)]
pub struct GlmModelHealthEntry {
    pub last_succeeded_at: Option<Instant>,
    pub consecutive_failures: u32,
    pub cooldown_until: Option<Instant>,
    pub last_failure_kind: Option<GlmFailureKind>,
    pub last_error: Option<VisionError>,
    pub success_count: u64,
    pub failure_count: u64,
}

#[derive(Debug, Default)]
struct GlmHealthState {
    preferred_model: Option<String>,
    entries: HashMap<String, GlmModelHealthEntry>,
}

struct QueueSlotGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for QueueSlotGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

struct InFlightGuard {
    active: Arc<AtomicUsize>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::AcqRel);
    }
}

/// System prompt instructing GLM to extract metadata from CBIT Hyderabad question papers into structured JSON.
pub const GLM_EXTRACTION_PROMPT: &str = r#"You are an expert academic archivist for Chaitanya Bharathi Institute of Technology (CBIT), Hyderabad.
Analyze the provided image of the first page of an exam question paper and extract metadata into a single valid JSON object matching the exact schema below.

JSON Schema format:
{
  "course_code": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "course_name": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "regulation": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "branch": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "semester": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "exam": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "year": { "value": integer or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "academic_year": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "session": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "exam_set": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "variant": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "note": { "value": string or null, "confidence": number (0.0-1.0), "evidence": string or null },
  "raw_text": string or null
}

Strict Archival Extraction Rules:
1. COURSE CODE: Look for labels like "Code No.:", "Course Code:", "Sub Code:", or alphanumeric codes like "22CHE20", "20CSC01", "22ITC01N", "18EGC01". Do NOT invent or guess codes.
2. COURSE NAME: Extract the exact course title (e.g. "Process Intensification", "Digital Logic and Computer Architecture", "Discrete Mathematics"). Distinguish course title from college name ("CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY"), instructions, section labels, or question text. Never use generic labels ("Question Paper", "Untitled"), college name, or alphanumeric hashes.
3. REGULATION (CRITICAL):
   - Inspect the entire first page including the header, top-left box, borders, and margins.
   - Look for boxed or bracketed marks like "[ R22 ]", "[ R-22 ]", "[ R 22A ]", "( R20 )", "(R18)", or text like "Regulation: R22", "Regulations: 2022", "Reg: R20", "Under Regulation: R22", "Scheme of Instruction & Examination R22", "2022 Regulations".
   - If printed as a 4-digit or 2-digit year under a regulation label (e.g. "Regulation: 2022" or "Regulation: 22"), canonicalize to standard R-code (e.g. "R22", "R20").
   - Accept standard and future autonomous regulations (e.g. R22, R22A, R20, R18, R16, R13, R25, AUTONOMOUS-2024).
   - NEVER assume regulation and examination year are the same.
   - NEVER infer or guess regulation from course code, semester, branch, year, or curriculum.
   - If regulation is absent or ambiguous, set value to null and confidence < 0.5.
4. BRANCH / DEPARTMENT: Extract branch/departments (e.g. "CHEM", "CSE", "IT", "ECE", "EEE", "CIVIL", "MECH", "AI&DS", "CSM", "CET", "BIOTECH"). If multiple branches are listed (e.g. "Common to CET, IT & AI&DS"), include all comma-separated (e.g. "CET, IT, AI&DS").
5. SEMESTER: Extract numeric degree semester (1 to 8). Normalize Roman numerals (I -> 1, II -> 2, III -> 3, IV -> 4, etc.). Do not confuse mid-semester exam numbers (e.g. Mid-Sem 1) with degree semesters.
6. EXAM CATEGORY: Map to canonical category: "mid1", "mid2", "see", or "supplementary" (e.g. Class Test 1 / CT-1 / CIE-1 / Mid 1 -> mid1, Class Test 2 / CT-2 / CIE-2 / Mid 2 -> mid2, Main / Semester End Examination / SEE / End Sem -> see, Supplementary / Backlog / Supply -> supplementary).
7. QUESTION PAPER YEAR (CRITICAL):
   - Extract the calendar year when the examination was conducted (e.g. 2024, 2025, 2026).
   - Inspect the entire page for:
     * Explicit markers: "Held in November 2024", "Conducted in May 2025", "Month & Year of Examination: Jan 2026", "Session: Nov/Dec 2024".
     * Full calendar dates: "Date: 25.11.2024", "12/11/2025", "05-11-2026", "12.11.25" -> expand 2-digit year to 2025.
     * Header month + year: "November 2024", "Nov-2026", "Nov-25" -> 2025, "MAY 2025".
   - CRITICAL DISAMBIGUATION:
     * Distinguish Examination Year from Academic Year (e.g. 2024-2025): If an exam took place in November of Academic Year 2024-2025, the examination year is 2024. If it took place in April/May, the examination year is 2025.
     * Distinguish Examination Year from Regulation Year: If a paper was held in 2025 under Regulation 2022, the examination year is 2025, NOT 2022.
     * NEVER confuse course code numbers (e.g. "22" in 22ITC01N), maximum marks (e.g. 60, 100), time limits (3 Hours), or question numbers with years.
     * NEVER infer paper year from current date, upload timestamp, or regulation.
     * If no sitting date or exam year is stated on the paper, set year to null and confidence < 0.5.
8. ACADEMIC YEAR: Extract academic cycle range ONLY if explicitly printed on the document (e.g. "2024-2025", "2023-2024"). Do not invent.
9. SESSION: "FN" (Forenoon/Morning) or "AN" (Afternoon/Evening) if explicitly specified.
10. EXAM SET: Set identifier like "A", "B", "C", "D", "1", "2" if present.
11. VARIANT / NOTE: Any special instructions or classification note (e.g. "Supplementary", "Slot A").

Rules:
- For every field, provide:
  - "value": extracted value or null if missing/uncertain
  - "confidence": number between 0.0 and 1.0 reflecting visual clarity and certainty
  - "evidence": exact visual snippet/text fragment from the document proving the value
- If any field is absent or not clearly readable with visual evidence, set value to null. Do NOT hallucinate.
Output ONLY the raw JSON object. Do not include markdown code blocks, explanations, or any conversational text."#;

/// Intermediate structure for field extraction returned in GLM JSON content.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct GlmFieldPayload<T> {
    pub value: Option<T>,
    pub confidence: Option<f32>,
    pub evidence: Option<String>,
}

/// Intermediate structured metadata payload returned in GLM JSON content.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct GlmMetadataPayload {
    pub course_code: Option<GlmFieldPayload<String>>,
    pub course_name: Option<GlmFieldPayload<String>>,
    pub regulation: Option<GlmFieldPayload<String>>,
    pub branch: Option<GlmFieldPayload<String>>,
    pub semester: Option<GlmFieldPayload<String>>,
    pub exam: Option<GlmFieldPayload<String>>,
    pub year: Option<GlmFieldPayload<i32>>,
    pub academic_year: Option<GlmFieldPayload<String>>,
    pub session: Option<GlmFieldPayload<String>>,
    pub exam_set: Option<GlmFieldPayload<String>>,
    pub variant: Option<GlmFieldPayload<String>>,
    pub note: Option<GlmFieldPayload<String>>,
    pub raw_text: Option<String>,
}

/// OpenAI-compatible chat completion message.
#[derive(Debug, Clone, Deserialize)]
pub struct GlmChatMessage {
    pub content: Option<String>,
    pub reasoning_content: Option<String>,
    pub role: Option<String>,
}

/// OpenAI-compatible chat completion choice.
#[derive(Debug, Clone, Deserialize)]
pub struct GlmChatChoice {
    pub message: Option<GlmChatMessage>,
    pub finish_reason: Option<String>,
}

/// OpenAI-compatible chat completion response envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct GlmChatCompletionResponse {
    pub choices: Option<Vec<GlmChatChoice>>,
}

/// Z.AI / Zhipu API error body.
#[derive(Debug, Clone, Deserialize)]
pub struct GlmErrorBody {
    pub code: Option<Value>,
    pub message: Option<String>,
}

/// Z.AI / Zhipu API error response envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct GlmErrorEnvelope {
    pub error: Option<GlmErrorBody>,
}

/// Production Z.AI / Zhipu GLM vision provider implementation.
///
/// Enforces strict concurrency = 1 with a bounded queue, shared health/cooldown tracking,
/// zero-cost allowlist validation, and credential redaction.
pub struct GlmVisionProvider {
    config: SingleProviderConfig,
    base_url: String,
    client: reqwest::Client,
    zero_cost_only: bool,
    cooldown_policy: GlmCooldownPolicy,
    health_state: Arc<std::sync::RwLock<GlmHealthState>>,
    semaphore: Arc<tokio::sync::Semaphore>,
    queued_or_active: Arc<AtomicUsize>,
    active_in_flight: Arc<AtomicUsize>,
    max_concurrent_observed: Arc<AtomicUsize>,
    max_queued: usize,
    queue_wait_timeout: Option<Duration>,
}

impl GlmVisionProvider {
    /// Creates a new `GlmVisionProvider` from configuration.
    pub fn new(config: SingleProviderConfig) -> Self {
        let base_url = config
            .base_url
            .clone()
            .unwrap_or_else(|| DEFAULT_GLM_BASE_URL.to_string());

        let timeout = Duration::from_secs(config.timeout_secs.max(1));
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_default();

        Self {
            config,
            base_url,
            client,
            zero_cost_only: false,
            cooldown_policy: GlmCooldownPolicy::default(),
            health_state: Arc::new(std::sync::RwLock::new(GlmHealthState::default())),
            semaphore: Arc::new(tokio::sync::Semaphore::new(DEFAULT_GLM_MAX_CONCURRENCY)),
            queued_or_active: Arc::new(AtomicUsize::new(0)),
            active_in_flight: Arc::new(AtomicUsize::new(0)),
            max_concurrent_observed: Arc::new(AtomicUsize::new(0)),
            max_queued: DEFAULT_GLM_MAX_QUEUED,
            queue_wait_timeout: None,
        }
    }

    /// Sets a custom endpoint base URL (useful for testing and regional configuration).
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into().trim().trim_end_matches('/').to_string();
        self
    }

    /// Sets a custom `reqwest::Client` (useful for mock testing).
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    /// Enforces or relaxes strict zero-cost model validation on this provider instance.
    pub fn with_zero_cost_only(mut self, enabled: bool) -> Self {
        self.zero_cost_only = enabled;
        self
    }

    /// Sets maximum number of requests allowed to wait in queue (excluding the 1 active request).
    pub fn with_max_queued_requests(mut self, max_queued: usize) -> Self {
        self.max_queued = max_queued;
        self
    }

    /// Overrides the maximum duration a request may wait in the Z.AI queue.
    pub fn with_queue_wait_timeout(mut self, timeout: Duration) -> Self {
        self.queue_wait_timeout = Some(timeout);
        self
    }

    /// Overrides cooldown policy bounds (primarily useful for deterministic unit testing).
    pub fn with_cooldown_policy(mut self, policy: GlmCooldownPolicy) -> Self {
        self.cooldown_policy = policy;
        self
    }

    /// Returns the learned working Z.AI model if valid under active zero-cost policy and healthy.
    pub fn preferred_model(&self) -> Option<String> {
        let now = Instant::now();
        let guard = self.health_state.read().ok()?;
        let pref = guard.preferred_model.as_deref()?;
        if self.zero_cost_only && !is_model_zero_cost_allowed("glm", pref) {
            return None;
        }
        let in_cooldown = guard
            .entries
            .get(pref)
            .and_then(|e| e.cooldown_until)
            .is_some_and(|until| now < until);
        if in_cooldown {
            None
        } else {
            Some(pref.to_string())
        }
    }

    /// Returns the health entry for a given Z.AI model ID.
    pub fn model_health(&self, model: &str) -> Option<GlmModelHealthEntry> {
        self.health_state
            .read()
            .ok()
            .and_then(|g| g.entries.get(model).cloned())
    }

    /// Returns the number of currently executing HTTP requests against Z.AI (never > 1).
    pub fn active_requests(&self) -> usize {
        self.active_in_flight.load(Ordering::Acquire)
    }

    /// Returns total queued + active requests waiting on or executing Z.AI calls.
    pub fn queued_or_active_requests(&self) -> usize {
        self.queued_or_active.load(Ordering::Acquire)
    }

    /// Returns peak concurrent Z.AI HTTP requests observed over this provider's lifetime.
    pub fn max_concurrent_observed(&self) -> usize {
        self.max_concurrent_observed.load(Ordering::Acquire)
    }

    fn reserve_queue_slot(&self) -> Result<QueueSlotGuard, VisionError> {
        let max_total = 1usize.saturating_add(self.max_queued);
        loop {
            let current = self.queued_or_active.load(Ordering::Acquire);
            if current >= max_total {
                tracing::warn!(
                    provider = "glm",
                    queued_or_active = current,
                    max_queued = self.max_queued,
                    "Z.AI request queue is full (concurrency limit = 1); rejecting overflow request"
                );
                return Err(VisionError::RateLimited {
                    provider: "glm".into(),
                    retry_after_secs: Some(2),
                    message: "Z.AI queue capacity reached (concurrency limit = 1)".into(),
                });
            }
            if self
                .queued_or_active
                .compare_exchange_weak(current, current + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Ok(QueueSlotGuard {
                    counter: self.queued_or_active.clone(),
                });
            }
        }
    }

    fn check_cooldown_error(&self, model: &str, now: Instant) -> Option<VisionError> {
        let guard = self.health_state.read().ok()?;
        let entry = guard.entries.get(model)?;
        let until = entry.cooldown_until?;
        if now < until {
            let remaining = (until - now).as_secs_f64();
            tracing::info!(
                provider = "glm",
                model = %model,
                remaining_cooldown_secs = format!("{:.2}", remaining),
                failure_kind = ?entry.last_failure_kind,
                "Skipping Z.AI request because model is in active cooldown"
            );
            Some(entry.last_error.clone().unwrap_or_else(|| {
                VisionError::ProviderUnavailable {
                    provider: "glm".into(),
                    status_code: None,
                    message: format!("Z.AI model {} is in temporary cooldown", model),
                }
            }))
        } else {
            None
        }
    }

    fn compute_cooldown_duration(
        &self,
        kind: GlmFailureKind,
        consecutive_failures: u32,
        retry_after_secs: Option<u64>,
    ) -> Duration {
        let exp_shift = consecutive_failures.saturating_sub(1).min(4);
        let factor = 1u32.checked_shl(exp_shift).unwrap_or(16);

        match kind {
            GlmFailureKind::ConnectionFailure => self
                .cooldown_policy
                .connection_base
                .saturating_mul(factor)
                .min(self.cooldown_policy.connection_max),
            GlmFailureKind::Timeout => self
                .cooldown_policy
                .timeout_base
                .saturating_mul(factor)
                .min(self.cooldown_policy.timeout_max),
            GlmFailureKind::RateLimited => {
                if let Some(secs) = retry_after_secs {
                    Duration::from_secs(secs.max(1)).min(
                        self.cooldown_policy
                            .rate_limit_max
                            .max(Duration::from_secs(1)),
                    )
                } else {
                    self.cooldown_policy
                        .rate_limit_default
                        .saturating_mul(factor)
                        .min(self.cooldown_policy.rate_limit_max)
                }
            }
            GlmFailureKind::ServiceUnavailable => self
                .cooldown_policy
                .unavailable_base
                .saturating_mul(factor)
                .min(self.cooldown_policy.unavailable_max),
            GlmFailureKind::InvalidOrUnsupportedModel => self.cooldown_policy.invalid_model,
        }
    }

    fn record_success(&self, model: &str, now: Instant) {
        if self.zero_cost_only && !is_model_zero_cost_allowed("glm", model) {
            return;
        }
        if let Ok(mut guard) = self.health_state.write() {
            let entry = guard.entries.entry(model.to_string()).or_default();
            entry.last_succeeded_at = Some(now);
            entry.consecutive_failures = 0;
            entry.cooldown_until = None;
            entry.last_failure_kind = None;
            entry.last_error = None;
            entry.success_count = entry.success_count.saturating_add(1);
            guard.preferred_model = Some(model.to_string());
        }
    }

    fn record_failure(
        &self,
        model: &str,
        kind: GlmFailureKind,
        retry_after_secs: Option<u64>,
        err: &VisionError,
        now: Instant,
    ) -> Duration {
        let mut applied = Duration::ZERO;
        if let Ok(mut guard) = self.health_state.write() {
            let next_failures = {
                let entry = guard.entries.entry(model.to_string()).or_default();
                entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                entry.failure_count = entry.failure_count.saturating_add(1);
                entry.last_failure_kind = Some(kind);
                entry.last_error = Some(err.clone());
                entry.consecutive_failures
            };

            let cooldown = self.compute_cooldown_duration(kind, next_failures, retry_after_secs);
            applied = cooldown;
            let new_until = now + cooldown;

            if let Some(entry) = guard.entries.get_mut(model) {
                entry.cooldown_until = Some(match entry.cooldown_until {
                    Some(existing) if existing > new_until => existing,
                    _ => new_until,
                });
            }

            if guard.preferred_model.as_deref() == Some(model) {
                guard.preferred_model = None;
            }
        }
        applied
    }

    /// Resolves the full URL for chat completions.
    pub fn chat_completions_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        if base.ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{}/chat/completions", base)
        }
    }

    /// Builds the OpenAI-compatible chat completions request body with data URL image input.
    pub fn build_request_body(&self, image: &VisionImageInput) -> Value {
        let data_url = image.as_data_url();

        let mut payload = json!({
            "model": self.config.model,
            "messages": [
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "image_url",
                            "image_url": {
                                "url": data_url
                            }
                        },
                        {
                            "type": "text",
                            "text": GLM_EXTRACTION_PROMPT
                        }
                    ]
                }
            ],
            "temperature": 0.1
        });

        // On Z.AI GLM-4.6V series, explicitly disable slow chain-of-thought reasoning
        // so structured JSON is returned directly in `choices[0].message.content`.
        if self.config.model.to_lowercase().contains("4.6v") {
            payload["thinking"] = json!({ "type": "disabled" });
        }

        payload
    }

    /// Parses GLM error response and categorizes it into a `VisionError`.
    pub fn parse_error_response(&self, status: reqwest::StatusCode, body: &str) -> VisionError {
        self.parse_error_response_with_retry_after(status, body, None)
    }

    /// Parses GLM error response with optional `Retry-After` seconds hint.
    pub fn parse_error_response_with_retry_after(
        &self,
        status: reqwest::StatusCode,
        body: &str,
        retry_after_secs: Option<u64>,
    ) -> VisionError {
        let configured_key = self.config.api_key().map(str::trim);
        let redact = |s: &str| sanitize_error_message_with_key(s, configured_key);

        let envelope: Result<GlmErrorEnvelope, _> = serde_json::from_str(body);
        let (raw_code_str, message) = if let Ok(env) = envelope {
            if let Some(err) = env.error {
                let code_str = match err.code {
                    Some(Value::String(s)) => s,
                    Some(Value::Number(n)) => n.to_string(),
                    _ => status.as_u16().to_string(),
                };
                (code_str, err.message.unwrap_or_else(|| body.to_string()))
            } else {
                (status.as_u16().to_string(), body.to_string())
            }
        } else {
            (status.as_u16().to_string(), body.to_string())
        };

        let msg_lower = message.to_lowercase();
        let code_clean = raw_code_str.trim();

        // 1. Z.AI specific business error codes take highest precedence:
        // 1113: Balance depleted / in arrears (欠费), 1310: Quota limit reached (上限)
        if code_clean == "1113"
            || code_clean == "1310"
            || msg_lower.contains("quota")
            || msg_lower.contains("balance")
            || message.contains("欠费")
            || message.contains("上限")
        {
            return VisionError::QuotaExhausted {
                provider: "glm".into(),
                message: redact(&message),
            };
        }

        // 1302: Rate limit / concurrency limit reached (速率限制)
        if code_clean == "1302"
            || message.contains("速率限制")
            || msg_lower.contains("rate limit")
            || msg_lower.contains("concurrency")
        {
            return VisionError::RateLimited {
                provider: "glm".into(),
                retry_after_secs,
                message: redact(&message),
            };
        }

        // 1001: Missing auth header, 1002: Token parse error, 1003: Token expired, 1004: Invalid token
        if code_clean == "1001"
            || code_clean == "1002"
            || code_clean == "1003"
            || code_clean == "1004"
            || msg_lower.contains("authentication")
            || msg_lower.contains("token")
            || msg_lower.contains("unauthorized")
        {
            return VisionError::AuthenticationError {
                provider: "glm".into(),
                message: redact(&message),
            };
        }

        // 1305: Server overloaded (访问量过大)
        if code_clean == "1305" || message.contains("访问量过大") {
            return VisionError::ProviderUnavailable {
                provider: "glm".into(),
                status_code: Some(status.as_u16()),
                message: redact(&message),
            };
        }

        // 1301: Content moderation / safety filter triggered
        if code_clean == "1301" || message.contains("不安全") {
            return VisionError::ExtractionFailed {
                provider: "glm".into(),
                reason: redact(&message),
            };
        }

        // 1210, 1211 (Model does not exist), 1214: Bad request / invalid or unsupported model
        if code_clean == "1210" || code_clean == "1211" || code_clean == "1214" {
            return VisionError::ConfigurationError {
                provider: "glm".into(),
                message: redact(&message),
            };
        }

        // 2. HTTP Status Code fallbacks when specific error codes are absent:
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return VisionError::AuthenticationError {
                provider: "glm".into(),
                message: redact(&message),
            };
        }

        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return VisionError::RateLimited {
                provider: "glm".into(),
                retry_after_secs,
                message: redact(&message),
            };
        }

        if status.is_server_error() {
            return VisionError::ProviderUnavailable {
                provider: "glm".into(),
                status_code: Some(status.as_u16()),
                message: redact(&message),
            };
        }

        if status == reqwest::StatusCode::BAD_REQUEST || status == reqwest::StatusCode::NOT_FOUND {
            return VisionError::ConfigurationError {
                provider: "glm".into(),
                message: redact(&message),
            };
        }

        // Fallback
        VisionError::InvalidResponse {
            provider: "glm".into(),
            details: format!("HTTP {}: {}", status, redact(&message)),
        }
    }

    /// Normalizes raw parsed GLM metadata payload into strongly-validated `NormalizedMetadataResult`.
    pub fn normalize_payload(&self, payload: GlmMetadataPayload) -> NormalizedMetadataResult {
        let mut result = NormalizedMetadataResult::empty();

        // 1. Course Code
        if let Some(f) = payload.course_code {
            result.course_code = normalize_course_code(f);
        }

        // 2. Course Name
        if let Some(f) = payload.course_name {
            result.course_name = normalize_course_name(f);
        }

        // 3. Regulation
        if let Some(f) = payload.regulation {
            result.regulation = normalize_regulation(f);
        }

        // 4. Branch
        if let Some(f) = payload.branch {
            result.branch = normalize_branch(f);
        }

        // 5. Semester
        if let Some(f) = payload.semester {
            result.semester = normalize_semester(f);
        }

        // 6. Exam
        if let Some(f) = payload.exam {
            result.exam = normalize_exam(f);
        }

        // 7. Year
        if let Some(f) = payload.year {
            result.year = normalize_year(f);
        }

        // 8. Academic Year
        if let Some(f) = payload.academic_year {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    result.academic_year = build_extracted_field(trimmed, f.confidence, f.evidence);
                }
            }
        }

        // 9. Session (FN / AN)
        if let Some(f) = payload.session {
            if let Some(val) = f.value {
                let lower = val.trim().to_lowercase();
                let canonical_session = match lower.as_str() {
                    "fn" | "forenoon" => Some("FN".to_string()),
                    "an" | "afternoon" => Some("AN".to_string()),
                    _ => None,
                };
                if let Some(s) = canonical_session {
                    result.session = build_extracted_field(s, f.confidence, f.evidence);
                }
            }
        }

        // 10. Exam Set
        if let Some(f) = payload.exam_set {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_uppercase();
                if !trimmed.is_empty() && trimmed.len() <= 10 {
                    result.exam_set = build_extracted_field(trimmed, f.confidence, f.evidence);
                }
            }
        }

        // 11. Variant & Note
        if let Some(f) = payload.variant {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    result.variant = build_extracted_field(trimmed, f.confidence, f.evidence);
                }
            }
        }

        if let Some(f) = payload.note {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    result.note = build_extracted_field(trimmed, f.confidence, f.evidence);
                }
            }
        }

        result.raw_text = payload.raw_text;

        result
    }
}

impl fmt::Debug for GlmVisionProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GlmVisionProvider")
            .field("provider_id", &"glm")
            .field("model", &self.config.model)
            .field("enabled", &self.config.enabled)
            .field("has_api_key", &self.config.has_api_key())
            .field("zero_cost_only", &self.zero_cost_only)
            .field("base_url", &self.base_url)
            .field("timeout_secs", &self.config.timeout_secs)
            .field("max_concurrency", &DEFAULT_GLM_MAX_CONCURRENCY)
            .finish()
    }
}

impl VisionProvider for GlmVisionProvider {
    fn id(&self) -> &str {
        "glm"
    }

    fn model(&self) -> &str {
        &self.config.model
    }

    fn is_enabled(&self) -> bool {
        self.config.enabled && self.config.has_api_key()
    }

    fn is_available<'a>(&'a self) -> VisionFuture<'a, bool> {
        Box::pin(async move {
            if !self.is_enabled() {
                return false;
            }
            if self.zero_cost_only && !is_model_zero_cost_allowed("glm", &self.config.model) {
                return false;
            }
            self.check_cooldown_error(&self.config.model, Instant::now())
                .is_none()
        })
    }

    fn extract_metadata<'a>(
        &'a self,
        image: &'a VisionImageInput,
    ) -> VisionFuture<'a, Result<NormalizedMetadataResult, VisionError>> {
        Box::pin(async move {
            let extraction_started = Instant::now();
            let api_key = match self.config.api_key() {
                Some(k) if !k.trim().is_empty() => k,
                _ => {
                    return Err(VisionError::ConfigurationError {
                        provider: "glm".into(),
                        message: "GLM API key is missing or empty".into(),
                    });
                }
            };

            let model_name = self.config.model.trim().to_string();

            // Strict zero-cost enforcement before entering queue or touching network
            if self.zero_cost_only && !is_model_zero_cost_allowed("glm", &model_name) {
                tracing::warn!(
                    provider = "glm",
                    model = %model_name,
                    "[ZERO-COST POLICY] Refusing Z.AI request for unallowlisted or paid model"
                );
                return Err(VisionError::ConfigurationError {
                    provider: "glm".into(),
                    message: format!(
                        "Model '{}' is not allowed when VISION_ZERO_COST_ONLY=true",
                        model_name
                    ),
                });
            }

            // Skip known-unavailable/cooldown model immediately before waiting in queue
            if let Some(cached_err) = self.check_cooldown_error(&model_name, Instant::now()) {
                return Err(cached_err);
            }

            // Bounded FIFO queue reservation + strict concurrency = 1 gate for Z.AI
            let _queue_guard = self.reserve_queue_slot()?;
            let wait_budget = self
                .queue_wait_timeout
                .unwrap_or_else(|| Duration::from_secs(self.config.timeout_secs.max(1)));

            let _permit = match tokio::time::timeout(wait_budget, self.semaphore.clone().acquire_owned()).await {
                Ok(Ok(permit)) => permit,
                Ok(Err(_closed)) => {
                    return Err(VisionError::ProviderUnavailable {
                        provider: "glm".into(),
                        status_code: None,
                        message: "Z.AI concurrency semaphore closed".into(),
                    });
                }
                Err(_elapsed) => {
                    tracing::warn!(
                        provider = "glm",
                        model = %model_name,
                        wait_secs = wait_budget.as_secs(),
                        "Timed out waiting in Z.AI concurrency=1 queue"
                    );
                    return Err(VisionError::Timeout {
                        provider: "glm".into(),
                        timeout_secs: wait_budget.as_secs(),
                        message: format!(
                            "Timed out after {}s waiting for Z.AI concurrency=1 slot",
                            wait_budget.as_secs()
                        ),
                    });
                }
            };

            // Re-check shared cooldown AFTER waking from queue so queued requests never hammer Z.AI
            // after the leading request encountered a 429/503/404/connection failure.
            if let Some(cached_err) = self.check_cooldown_error(&model_name, Instant::now()) {
                return Err(cached_err);
            }

            let now_active = self.active_in_flight.fetch_add(1, Ordering::AcqRel) + 1;
            let _in_flight_guard = InFlightGuard {
                active: self.active_in_flight.clone(),
            };
            self.max_concurrent_observed
                .fetch_max(now_active, Ordering::AcqRel);

            let request_url = self.chat_completions_url();
            let request_body = self.build_request_body(image);

            tracing::info!(
                provider = "glm",
                model = %model_name,
                bytes = image.bytes.len(),
                page = image.page_number,
                active_in_flight = now_active,
                "Dispatching vision metadata extraction request to Z.AI GLM API"
            );

            // Execute HTTP request using Bearer authorization header
            let response_result = self
                .client
                .post(&request_url)
                .header("Authorization", format!("Bearer {}", api_key))
                .header("Content-Type", "application/json")
                .json(&request_body)
                .send()
                .await;

            let response = match response_result {
                Ok(resp) => resp,
                Err(err) => {
                    let redacted_msg = sanitize_error_message_with_key(
                        &err.to_string(),
                        Some(api_key.trim()),
                    );
                    let (kind, vision_err) = if err.is_timeout() {
                        (
                            GlmFailureKind::Timeout,
                            VisionError::Timeout {
                                provider: "glm".into(),
                                timeout_secs: self.config.timeout_secs,
                                message: format!("GLM request timed out: {}", redacted_msg),
                            },
                        )
                    } else {
                        (
                            GlmFailureKind::ConnectionFailure,
                            VisionError::ProviderUnavailable {
                                provider: "glm".into(),
                                status_code: None,
                                message: format!("GLM connection failure: {}", redacted_msg),
                            },
                        )
                    };
                    let cd = self.record_failure(&model_name, kind, None, &vision_err, Instant::now());
                    tracing::warn!(
                        provider = "glm",
                        model = %model_name,
                        failure_kind = ?kind,
                        cooldown_secs = format!("{:.2}", cd.as_secs_f64()),
                        "Z.AI request failed; recorded model cooldown"
                    );
                    return Err(vision_err);
                }
            };

            let status = response.status();
            let retry_after_secs = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            let body_text = response.text().await.unwrap_or_default();

            if !status.is_success() {
                let vision_err =
                    self.parse_error_response_with_retry_after(status, &body_text, retry_after_secs);
                let failure_kind = match &vision_err {
                    VisionError::RateLimited { .. } => Some(GlmFailureKind::RateLimited),
                    VisionError::ProviderUnavailable { .. } => {
                        Some(GlmFailureKind::ServiceUnavailable)
                    }
                    VisionError::ConfigurationError { .. } => {
                        Some(GlmFailureKind::InvalidOrUnsupportedModel)
                    }
                    VisionError::Timeout { .. } => Some(GlmFailureKind::Timeout),
                    _ => None,
                };
                if let Some(kind) = failure_kind {
                    let cd = self.record_failure(
                        &model_name,
                        kind,
                        retry_after_secs,
                        &vision_err,
                        Instant::now(),
                    );
                    tracing::warn!(
                        provider = "glm",
                        model = %model_name,
                        status = status.as_u16(),
                        failure_kind = ?kind,
                        retry_after_secs = ?retry_after_secs,
                        cooldown_secs = format!("{:.2}", cd.as_secs_f64()),
                        error = %vision_err,
                        "Z.AI API returned error; recorded model cooldown"
                    );
                } else {
                    tracing::warn!(
                        provider = "glm",
                        model = %model_name,
                        status = status.as_u16(),
                        error = %vision_err,
                        "Z.AI API returned error response"
                    );
                }
                return Err(vision_err);
            }

            // Parse Chat Completions envelope
            let response_json: GlmChatCompletionResponse = match serde_json::from_str(&body_text) {
                Ok(parsed) => parsed,
                Err(err) => {
                    return Err(VisionError::InvalidResponse {
                        provider: "glm".into(),
                        details: format!("Failed to parse GLM envelope JSON: {}", err),
                    });
                }
            };

            let choice = response_json
                .choices
                .and_then(|mut c| c.pop())
                .ok_or_else(|| VisionError::ExtractionFailed {
                    provider: "glm".into(),
                    reason: "GLM response contained no completion choices".into(),
                })?;

            let content_text = choice
                .message
                .and_then(|m| m.content)
                .ok_or_else(|| VisionError::ExtractionFailed {
                    provider: "glm".into(),
                    reason: "GLM choice contained no message content".into(),
                })?;

            if content_text.trim().is_empty() {
                return Err(VisionError::ExtractionFailed {
                    provider: "glm".into(),
                    reason: "GLM returned empty content".into(),
                });
            }

            // Strip optional markdown fencing if present
            let clean_json = strip_json_fences(&content_text);

            let payload: GlmMetadataPayload = match serde_json::from_str(clean_json) {
                Ok(p) => p,
                Err(err) => {
                    return Err(VisionError::InvalidResponse {
                        provider: "glm".into(),
                        details: format!("Failed to parse GLM structured JSON text: {}", err),
                    });
                }
            };

            self.record_success(&model_name, Instant::now());
            let mut normalized = self.normalize_payload(payload);
            normalized.provider_metadata = Some(ProviderExecutionMetadata {
                provider_id: "glm".to_string(),
                model_name,
                duration_ms: extraction_started.elapsed().as_millis() as u64,
                attempts: 1,
            });
            Ok(normalized)
        })
    }
}

// ============================================================================
// Field Validation and Normalization Helpers
// ============================================================================

fn build_extracted_field<T>(
    value: T,
    confidence: Option<f32>,
    evidence: Option<String>,
) -> ExtractedField<T> {
    let mut field = ExtractedField::with_value(value);
    if let Some(c) = confidence {
        field = field.with_confidence(c);
        if c < CONFIDENCE_UNCERTAIN_THRESHOLD {
            field = field.mark_uncertain();
        }
    }
    if let Some(ev) = evidence {
        if !ev.trim().is_empty() {
            field = field.with_evidence(ev);
        }
    }
    field
}

fn sanitize_error_message_with_key(msg: &str, configured_key: Option<&str>) -> String {
    let mut sanitized = msg.to_string();
    if let Some(key) = configured_key {
        if !key.is_empty() {
            sanitized = sanitized.replace(key, "[REDACTED]");
        }
    }
    // Redact any `Bearer <token>` substring completely up to delimiter
    let mut search_from = 0;
    while let Some(rel) = sanitized[search_from..].find("Bearer ") {
        let start = search_from + rel + "Bearer ".len();
        let token_len = sanitized[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ':' | ')'))
            .unwrap_or(sanitized.len() - start);
        if token_len > 0 {
            sanitized.replace_range(start..start + token_len, "[REDACTED]");
        }
        search_from = (start + "[REDACTED]".len()).min(sanitized.len());
    }
    // Redact Z.AI composite API key pattern (<32 hex chars>.<alnum>) if present
    let bytes = sanitized.as_bytes();
    let mut i = 0;
    while i + 34 <= bytes.len() {
        if bytes[i..i + 32].iter().all(|b| b.is_ascii_hexdigit()) && bytes[i + 32] == b'.' {
            let mut end = i + 33;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'-') {
                end += 1;
            }
            if end > i + 33 {
                sanitized.replace_range(i..end, "[REDACTED]");
                break;
            }
        }
        i += 1;
    }
    sanitized
}

fn strip_json_fences(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(stripped) = trimmed.strip_prefix("```json") {
        if let Some(inner) = stripped.strip_suffix("```") {
            return inner.trim();
        }
    } else if let Some(stripped) = trimmed.strip_prefix("```") {
        if let Some(inner) = stripped.strip_suffix("```") {
            return inner.trim();
        }
    }
    trimmed
}

fn is_meaningless_label(s: &str) -> bool {
    let lower = s.to_lowercase();
    let trimmed = lower.trim();

    if trimmed.is_empty()
        || trimmed == "unknown"
        || trimmed == "unknown course"
        || trimmed == "no code"
        || trimmed == "null"
        || trimmed == "none"
        || trimmed == "untitled"
        || trimmed == "document"
    {
        return true;
    }

    // Check UUID pattern
    if trimmed.len() >= 32
        && trimmed
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return true;
    }

    false
}

fn normalize_course_code(f: GlmFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim().to_uppercase();
        if !is_meaningless_label(&trimmed) && trimmed.len() >= 3 && trimmed.len() <= 20 {
            return build_extracted_field(trimmed, f.confidence, f.evidence);
        }
    }
    ExtractedField::empty()
}

fn normalize_course_name(f: GlmFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim().to_string();
        let lower = trimmed.to_lowercase();

        // Reject college header or generic labels
        if !is_meaningless_label(&trimmed)
            && !lower.contains("chaitanya bharathi institute")
            && !lower.contains("code no.")
            && !lower.contains("hall ticket")
            && trimmed.len() >= 3
        {
            return build_extracted_field(trimmed, f.confidence, f.evidence);
        }
    }
    ExtractedField::empty()
}

fn normalize_regulation(f: GlmFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim().to_uppercase();
        let cleaned = trimmed
            .trim_matches(|c| c == '[' || c == ']' || c == '(' || c == ')' || c == ' ' || c == '"' || c == '\'')
            .to_uppercase();

        let norm_input = if let Some(stripped) = cleaned.strip_prefix("20").filter(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_digit())) {
            format!("R{}", stripped)
        } else if cleaned.len() == 2 && cleaned.chars().all(|c| c.is_ascii_digit()) {
            format!("R{}", cleaned)
        } else if let Some(stripped) = cleaned.strip_prefix('B').or_else(|| cleaned.strip_prefix('P')).or_else(|| cleaned.strip_prefix('E')) {
            if stripped.len() >= 2 && stripped[..2].chars().all(|c| c.is_ascii_digit()) {
                format!("R{}", stripped)
            } else {
                cleaned
            }
        } else {
            cleaned
        };

        let canonical = registry::canonicalize_regulation(&norm_input);
        if !canonical.is_empty() && (canonical.starts_with('R') || canonical.starts_with('r') || canonical.starts_with("AUTO") || canonical.starts_with("CBCS")) {
            return build_extracted_field(canonical, f.confidence, f.evidence);
        }
    }
    ExtractedField::empty()
}

fn normalize_branch(f: GlmFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim();
        if !is_meaningless_label(trimmed) {
            let canonical_branches = crate::qp::parse_branches(trimmed);

            if !canonical_branches.is_empty() {
                let joined = canonical_branches.join(", ");
                return build_extracted_field(joined, f.confidence, f.evidence);
            }
        }
    }
    ExtractedField::empty()
}

fn normalize_semester(f: GlmFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let upper = val.trim().to_uppercase();
        let exact = match upper.as_str() {
            "1" | "I" | "SEM 1" | "SEM I" | "1 SEM" | "I SEM" | "1ST SEM" | "1ST SEMESTER" => Some("1"),
            "2" | "II" | "SEM 2" | "SEM II" | "2 SEM" | "II SEM" | "2ND SEM" | "2ND SEMESTER" => Some("2"),
            "3" | "III" | "SEM 3" | "SEM III" | "3 SEM" | "III SEM" | "3RD SEM" | "3RD SEMESTER" => Some("3"),
            "4" | "IV" | "SEM 4" | "SEM IV" | "4 SEM" | "IV SEM" | "4TH SEM" | "4TH SEMESTER" => Some("4"),
            "5" | "V" | "SEM 5" | "SEM V" | "5 SEM" | "V SEM" | "5TH SEM" | "5TH SEMESTER" => Some("5"),
            "6" | "VI" | "SEM 6" | "SEM VI" | "6 SEM" | "VI SEM" | "6TH SEM" | "6TH SEMESTER" => Some("6"),
            "7" | "VII" | "SEM 7" | "SEM VII" | "7 SEM" | "VII SEM" | "7TH SEM" | "7TH SEMESTER" => Some("7"),
            "8" | "VIII" | "SEM 8" | "SEM VIII" | "8 SEM" | "VIII SEM" | "8TH SEM" | "8TH SEMESTER" => Some("8"),
            _ => None,
        };

        let resolved = exact.or_else(|| {
            let tokens: Vec<String> = upper
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|t| !t.is_empty())
                .map(|t| t.to_string())
                .collect();
            for (idx, tok) in tokens.iter().enumerate() {
                if tok == "SEM" || tok == "SEMESTER" {
                    let prev = idx.checked_sub(1).and_then(|i| tokens.get(i)).map(String::as_str);
                    let next = tokens.get(idx + 1).map(String::as_str);
                    for candidate in [prev, next].into_iter().flatten() {
                        match candidate {
                            "1" | "I" | "1ST" => return Some("1"),
                            "2" | "II" | "2ND" => return Some("2"),
                            "3" | "III" | "3RD" => return Some("3"),
                            "4" | "IV" | "4TH" => return Some("4"),
                            "5" | "V" | "5TH" => return Some("5"),
                            "6" | "VI" | "6TH" => return Some("6"),
                            "7" | "VII" | "7TH" => return Some("7"),
                            "8" | "VIII" | "8TH" => return Some("8"),
                            _ => {}
                        }
                    }
                }
            }
            None
        });

        if let Some(d) = resolved {
            return build_extracted_field(d.to_string(), f.confidence, f.evidence);
        }
    }
    ExtractedField::empty()
}

fn normalize_exam(f: GlmFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        if let Some(canonical) = crate::qp::normalize_exam_category(&val) {
            return build_extracted_field(canonical.to_string(), f.confidence, f.evidence);
        }
    }
    ExtractedField::empty()
}

fn normalize_year(f: GlmFieldPayload<i32>) -> ExtractedField<i32> {
    if let Some(val) = f.value {
        let resolved_year = if (1979..=2050).contains(&val) {
            Some(val)
        } else if (10..=50).contains(&val) {
            Some(2000 + val)
        } else if (70..=99).contains(&val) {
            Some(1900 + val)
        } else {
            None
        };

        if let Some(yr) = resolved_year {
            return build_extracted_field(yr, f.confidence, f.evidence);
        }
    }
    ExtractedField::empty()
}