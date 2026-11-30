//! OpenRouter vision AI provider adapter for CBIT question paper metadata extraction.
//!
//! Provides a production-safe implementation of `VisionProvider` targeting the OpenRouter multimodal
//! Chat Completions API (`/chat/completions`) with OpenAI-compatible data URL image inputs,
//! `response_format: {"type": "json_object"}` structured output parsing, credential masking,
//! and comprehensive error mapping.

use std::fmt;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::registry;
use crate::vision::config::SingleProviderConfig;
use crate::vision::error::VisionError;
use crate::vision::provider::{VisionFuture, VisionProvider};
use crate::vision::types::{ExtractedField, NormalizedMetadataResult, VisionImageInput};

/// Default OpenRouter Chat Completions base endpoint.
pub const DEFAULT_OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Default OpenRouter vision model.
/// Note: Other vision models (such as `google/gemini-2.0-flash-001` or `qwen/qwen-2.5-vl-72b-instruct`)
/// can be configured via `VISION_PROVIDER_OPENROUTER_MODEL`.
pub const DEFAULT_OPENROUTER_MODEL: &str = "meta-llama/llama-3.2-11b-vision-instruct";

/// System prompt instructing OpenRouter models to extract metadata from CBIT Hyderabad question papers into structured JSON.
pub const OPENROUTER_EXTRACTION_PROMPT: &str = r#"You are an expert academic archivist for Chaitanya Bharathi Institute of Technology (CBIT), Hyderabad.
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

/// Intermediate structure for field extraction returned in OpenRouter JSON content.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct OpenRouterFieldPayload<T> {
    pub value: Option<T>,
    pub confidence: Option<f32>,
    pub evidence: Option<String>,
}

/// Intermediate structured metadata payload returned in OpenRouter JSON content.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct OpenRouterMetadataPayload {
    pub course_code: Option<OpenRouterFieldPayload<String>>,
    pub course_name: Option<OpenRouterFieldPayload<String>>,
    pub regulation: Option<OpenRouterFieldPayload<String>>,
    pub branch: Option<OpenRouterFieldPayload<String>>,
    pub semester: Option<OpenRouterFieldPayload<String>>,
    pub exam: Option<OpenRouterFieldPayload<String>>,
    pub year: Option<OpenRouterFieldPayload<i32>>,
    pub academic_year: Option<OpenRouterFieldPayload<String>>,
    pub session: Option<OpenRouterFieldPayload<String>>,
    pub exam_set: Option<OpenRouterFieldPayload<String>>,
    pub variant: Option<OpenRouterFieldPayload<String>>,
    pub note: Option<OpenRouterFieldPayload<String>>,
    pub raw_text: Option<String>,
}

/// OpenAI-compatible chat completion message.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenRouterMessage {
    pub role: Option<String>,
    pub content: Option<String>,
}

/// OpenAI-compatible choice object.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenRouterChoice {
    pub index: Option<u32>,
    pub message: Option<OpenRouterMessage>,
    pub finish_reason: Option<String>,
}

/// OpenAI-compatible chat completion response envelope returned by OpenRouter.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenRouterChatCompletionResponse {
    pub id: Option<String>,
    pub choices: Option<Vec<OpenRouterChoice>>,
    pub model: Option<String>,
}

/// OpenRouter error detail object inside an error envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenRouterErrorDetail {
    pub message: Option<String>,
    pub code: Option<Value>,
    pub metadata: Option<Value>,
}

/// OpenRouter error response envelope.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenRouterErrorEnvelope {
    pub error: Option<OpenRouterErrorDetail>,
}

/// OpenRouter vision provider adapter.
#[derive(Clone)]
pub struct OpenRouterVisionProvider {
    config: SingleProviderConfig,
    client: reqwest::Client,
    base_url: String,
}

impl OpenRouterVisionProvider {
    /// Creates a new `OpenRouterVisionProvider` from configuration.
    pub fn new(config: SingleProviderConfig) -> Self {
        let base_url = config
            .base_url
            .clone()
            .unwrap_or_else(|| DEFAULT_OPENROUTER_BASE_URL.to_string());

        let timeout_secs = config.timeout_secs.max(1);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            config,
            client,
            base_url,
        }
    }

    /// Sets a custom `reqwest::Client` (useful for mock testing).
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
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

    /// Builds the OpenAI-compatible chat completions request body with data URL image input
    /// and `response_format: {"type": "json_object"}`.
    pub fn build_request_body(&self, image: &VisionImageInput) -> Value {
        let data_url = image.as_data_url();

        json!({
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
                            "text": OPENROUTER_EXTRACTION_PROMPT
                        }
                    ]
                }
            ],
            "response_format": {
                "type": "json_object"
            },
            "temperature": 0.1
        })
    }

    /// Parses OpenRouter error response and categorizes it into a `VisionError`.
    pub fn parse_error_response(&self, status: reqwest::StatusCode, body: &str) -> VisionError {
        let envelope: Result<OpenRouterErrorEnvelope, _> = serde_json::from_str(body);
        let (raw_code_str, message) = if let Ok(env) = envelope {
            if let Some(err) = env.error {
                let code_str = match err.code {
                    Some(Value::String(s)) => s,
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let msg = err.message.unwrap_or_else(|| body.to_string());
                (code_str, msg)
            } else {
                (String::new(), body.to_string())
            }
        } else {
            (String::new(), body.to_string())
        };

        let msg_lower = message.to_lowercase();
        let code_clean = raw_code_str.trim().to_lowercase();

        // 1. Quota / Credits Exhaustion (HTTP 402 Payment Required or code 402 or message indicating insufficient credits)
        if status == reqwest::StatusCode::PAYMENT_REQUIRED
            || code_clean == "402"
            || code_clean == "insufficient_quota"
            || code_clean == "insufficient_credits"
            || msg_lower.contains("insufficient credits")
            || msg_lower.contains("requires more credits")
            || msg_lower.contains("credit balance")
            || msg_lower.contains("exceeded your current quota")
        {
            return VisionError::QuotaExhausted {
                provider: "openrouter".into(),
                message: sanitize_error_message(&message),
            };
        }

        // 2. Authentication Failures (HTTP 401 Unauthorized or code 401 or user not found / invalid key)
        if status == reqwest::StatusCode::UNAUTHORIZED
            || status == reqwest::StatusCode::FORBIDDEN
            || code_clean == "401"
            || code_clean == "403"
            || code_clean == "invalid_api_key"
            || msg_lower.contains("user not found")
            || msg_lower.contains("no auth credentials found")
            || msg_lower.contains("invalid api key")
            || msg_lower.contains("unauthorized")
            || msg_lower.contains("authentication")
        {
            return VisionError::AuthenticationError {
                provider: "openrouter".into(),
                message: sanitize_error_message(&message),
            };
        }

        // 3. Rate Limiting (HTTP 429 Too Many Requests or code 429)
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || code_clean == "429"
            || code_clean == "rate_limit_exceeded"
            || msg_lower.contains("rate limit")
            || msg_lower.contains("rate limited")
        {
            return VisionError::RateLimited {
                provider: "openrouter".into(),
                retry_after_secs: None,
                message: sanitize_error_message(&message),
            };
        }

        // 4. Server Overload & 5xx (500 Internal Server Error, 502 Bad Gateway, 503 Service Unavailable)
        if status.is_server_error()
            || code_clean == "500"
            || code_clean == "502"
            || code_clean == "503"
            || code_clean == "504"
            || msg_lower.contains("server is overloaded")
            || msg_lower.contains("upstream provider")
            || msg_lower.contains("provider unavailable")
        {
            return VisionError::ProviderUnavailable {
                provider: "openrouter".into(),
                status_code: Some(status.as_u16()),
                message: sanitize_error_message(&message),
            };
        }

        // 5. Configuration Error (HTTP 400 Bad Request, model does not exist or decommissioned)
        if status == reqwest::StatusCode::BAD_REQUEST
            || status == reqwest::StatusCode::NOT_FOUND
            || code_clean == "400"
            || code_clean == "404"
            || code_clean == "model_not_found"
            || msg_lower.contains("model") && msg_lower.contains("not found")
            || msg_lower.contains("does not exist")
            || msg_lower.contains("decommissioned")
            || msg_lower.contains("unsupported parameter")
        {
            return VisionError::ConfigurationError {
                provider: "openrouter".into(),
                message: sanitize_error_message(&message),
            };
        }

        // Fallback
        VisionError::InvalidResponse {
            provider: "openrouter".into(),
            details: format!("HTTP {}: {}", status, sanitize_error_message(&message)),
        }
    }

    /// Normalizes raw parsed OpenRouter metadata payload into strongly-validated `NormalizedMetadataResult`.
    pub fn normalize_payload(&self, payload: OpenRouterMetadataPayload) -> NormalizedMetadataResult {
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
                    result.academic_year = ExtractedField::with_value(trimmed)
                        .with_evidence(f.evidence.unwrap_or_default());
                    if let Some(c) = f.confidence {
                        result.academic_year = result.academic_year.with_confidence(c);
                    }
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
                    result.session = ExtractedField::with_value(s)
                        .with_evidence(f.evidence.unwrap_or_default());
                    if let Some(c) = f.confidence {
                        result.session = result.session.with_confidence(c);
                    }
                }
            }
        }

        // 10. Exam Set
        if let Some(f) = payload.exam_set {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_uppercase();
                if !trimmed.is_empty() && trimmed.len() <= 10 {
                    result.exam_set = ExtractedField::with_value(trimmed)
                        .with_evidence(f.evidence.unwrap_or_default());
                    if let Some(c) = f.confidence {
                        result.exam_set = result.exam_set.with_confidence(c);
                    }
                }
            }
        }

        // 11. Variant & Note
        if let Some(f) = payload.variant {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    result.variant = ExtractedField::with_value(trimmed)
                        .with_evidence(f.evidence.unwrap_or_default());
                }
            }
        }

        if let Some(f) = payload.note {
            if let Some(val) = f.value {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    result.note = ExtractedField::with_value(trimmed)
                        .with_evidence(f.evidence.unwrap_or_default());
                }
            }
        }

        result.raw_text = payload.raw_text;

        result
    }
}

impl fmt::Debug for OpenRouterVisionProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenRouterVisionProvider")
            .field("provider_id", &"openrouter")
            .field("model", &self.config.model)
            .field("enabled", &self.config.enabled)
            .field("has_api_key", &self.config.has_api_key())
            .field("base_url", &self.base_url)
            .field("timeout_secs", &self.config.timeout_secs)
            .finish()
    }
}

impl VisionProvider for OpenRouterVisionProvider {
    fn id(&self) -> &str {
        "openrouter"
    }

    fn model(&self) -> &str {
        &self.config.model
    }

    fn is_enabled(&self) -> bool {
        self.config.enabled && self.config.has_api_key()
    }

    fn is_available<'a>(&'a self) -> VisionFuture<'a, bool> {
        Box::pin(async move { self.is_enabled() })
    }

    fn extract_metadata<'a>(
        &'a self,
        image: &'a VisionImageInput,
    ) -> VisionFuture<'a, Result<NormalizedMetadataResult, VisionError>> {
        Box::pin(async move {
            let api_key = match self.config.api_key() {
                Some(k) if !k.trim().is_empty() => k,
                _ => {
                    return Err(VisionError::ConfigurationError {
                        provider: "openrouter".into(),
                        message: "OpenRouter API key is missing or empty".into(),
                    });
                }
            };

            let request_url = self.chat_completions_url();
            let request_body = self.build_request_body(image);

            tracing::info!(
                provider = "openrouter",
                model = %self.config.model,
                bytes = image.bytes.len(),
                page = image.page_number,
                "Dispatching vision metadata extraction request to OpenRouter API"
            );

            // Execute HTTP request using Bearer authorization header
            let response_result = self
                .client
                .post(&request_url)
                .header("Authorization", format!("Bearer {}", api_key))
                .header("Content-Type", "application/json")
                .header("HTTP-Referer", "https://cbit-archive.local")
                .header("X-Title", "CBIT Archive Vision OCR")
                .json(&request_body)
                .send()
                .await;

            let response = match response_result {
                Ok(resp) => resp,
                Err(err) => {
                    if err.is_timeout() {
                        return Err(VisionError::Timeout {
                            provider: "openrouter".into(),
                            timeout_secs: self.config.timeout_secs,
                            message: format!("OpenRouter request timed out: {}", err),
                        });
                    }
                    return Err(VisionError::ProviderUnavailable {
                        provider: "openrouter".into(),
                        status_code: None,
                        message: format!("OpenRouter connection failure: {}", err),
                    });
                }
            };

            let status = response.status();
            let body_text = response.text().await.unwrap_or_default();

            if !status.is_success() {
                let vision_err = self.parse_error_response(status, &body_text);
                tracing::warn!(
                    provider = "openrouter",
                    status = status.as_u16(),
                    error = %vision_err,
                    "OpenRouter API returned an error response"
                );
                return Err(vision_err);
            }

            // Parse Chat Completions envelope
            let response_json: OpenRouterChatCompletionResponse = match serde_json::from_str(&body_text) {
                Ok(parsed) => parsed,
                Err(err) => {
                    return Err(VisionError::InvalidResponse {
                        provider: "openrouter".into(),
                        details: format!("Failed to parse OpenRouter envelope JSON: {}", err),
                    });
                }
            };

            let choice = response_json
                .choices
                .and_then(|mut c| c.pop())
                .ok_or_else(|| VisionError::ExtractionFailed {
                    provider: "openrouter".into(),
                    reason: "OpenRouter response contained no completion choices".into(),
                })?;

            let content_text = choice
                .message
                .and_then(|m| m.content)
                .ok_or_else(|| VisionError::ExtractionFailed {
                    provider: "openrouter".into(),
                    reason: "OpenRouter choice contained no message content".into(),
                })?;

            if content_text.trim().is_empty() {
                return Err(VisionError::ExtractionFailed {
                    provider: "openrouter".into(),
                    reason: "OpenRouter returned empty content".into(),
                })?;
            }

            // Strip optional markdown fencing if present
            let clean_json = strip_json_fences(&content_text);

            let payload: OpenRouterMetadataPayload = match serde_json::from_str(clean_json) {
                Ok(p) => p,
                Err(err) => {
                    return Err(VisionError::InvalidResponse {
                        provider: "openrouter".into(),
                        details: format!("Failed to parse OpenRouter structured JSON text: {}", err),
                    });
                }
            };

            let normalized = self.normalize_payload(payload);
            Ok(normalized)
        })
    }
}

// ============================================================================
// Field Validation and Normalization Helpers
// ============================================================================

fn sanitize_error_message(msg: &str) -> String {
    let mut sanitized = msg.to_string();
    // Redact Bearer tokens
    if let Some(pos) = sanitized.find("Bearer ") {
        let end = (pos + 40).min(sanitized.len());
        sanitized.replace_range(pos..end, "Bearer [REDACTED]");
    }
    // Redact OpenRouter API key patterns (sk-or-v1-...)
    if let Some(pos) = sanitized.find("sk-or-v1-") {
        let end = (pos + 40).min(sanitized.len());
        sanitized.replace_range(pos..end, "sk-or-v1-[REDACTED]");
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

fn normalize_course_code(f: OpenRouterFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim().to_uppercase();
        if !is_meaningless_label(&trimmed) && trimmed.len() >= 3 && trimmed.len() <= 20 {
            let mut field = ExtractedField::with_value(trimmed);
            if let Some(c) = f.confidence {
                field = field.with_confidence(c);
            }
            if let Some(ev) = f.evidence {
                field = field.with_evidence(ev);
            }
            return field;
        }
    }
    ExtractedField::empty()
}

fn normalize_course_name(f: OpenRouterFieldPayload<String>) -> ExtractedField<String> {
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
            let mut field = ExtractedField::with_value(trimmed);
            if let Some(c) = f.confidence {
                field = field.with_confidence(c);
            }
            if let Some(ev) = f.evidence {
                field = field.with_evidence(ev);
            }
            return field;
        }
    }
    ExtractedField::empty()
}

fn normalize_regulation(f: OpenRouterFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim().to_uppercase();
        // Regulation must have visual evidence and match regulation format (e.g. R22, R22A, R20, R18, R16)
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
            let mut field = ExtractedField::with_value(canonical);
            if let Some(c) = f.confidence {
                field = field.with_confidence(c);
            }
            if let Some(ev) = f.evidence {
                field = field.with_evidence(ev);
            }
            return field;
        }
    }
    ExtractedField::empty()
}

fn normalize_branch(f: OpenRouterFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim();
        if !is_meaningless_label(trimmed) {
            let canonical_branches = crate::qp::parse_branches(trimmed);

            if !canonical_branches.is_empty() {
                let joined = canonical_branches.join(", ");
                let mut field = ExtractedField::with_value(joined);
                if let Some(c) = f.confidence {
                    field = field.with_confidence(c);
                }
                if let Some(ev) = f.evidence {
                    field = field.with_evidence(ev);
                }
                return field;
            }
        }
    }
    ExtractedField::empty()
}

fn normalize_semester(f: OpenRouterFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        let trimmed = val.trim();
        let digit_str = match trimmed {
            "1" | "I" | "i" => Some("1"),
            "2" | "II" | "ii" => Some("2"),
            "3" | "III" | "iii" => Some("3"),
            "4" | "IV" | "iv" => Some("4"),
            "5" | "V" | "v" => Some("5"),
            "6" | "VI" | "vi" => Some("6"),
            "7" | "VII" | "vii" => Some("7"),
            "8" | "VIII" | "viii" => Some("8"),
            _ => None,
        };

        if let Some(d) = digit_str {
            let mut field = ExtractedField::with_value(d.to_string());
            if let Some(c) = f.confidence {
                field = field.with_confidence(c);
            }
            if let Some(ev) = f.evidence {
                field = field.with_evidence(ev);
            }
            return field;
        }
    }
    ExtractedField::empty()
}

fn normalize_exam(f: OpenRouterFieldPayload<String>) -> ExtractedField<String> {
    if let Some(val) = f.value {
        if let Some(canonical) = crate::qp::normalize_exam_category(&val) {
            let mut field = ExtractedField::with_value(canonical.to_string());
            if let Some(c) = f.confidence {
                field = field.with_confidence(c);
            }
            if let Some(ev) = f.evidence {
                field = field.with_evidence(ev);
            }
            return field;
        }
    }
    ExtractedField::empty()
}

fn normalize_year(f: OpenRouterFieldPayload<i32>) -> ExtractedField<i32> {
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
            let mut field = ExtractedField::with_value(yr);
            if let Some(c) = f.confidence {
                field = field.with_confidence(c);
            }
            if let Some(ev) = f.evidence {
                field = field.with_evidence(ev);
            }
            return field;
        }
    }
    ExtractedField::empty()
}
