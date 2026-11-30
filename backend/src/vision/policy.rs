//! Zero-cost policy and allowlist enforcement for vision providers.
//!
//! Enforces a strict, fail-closed zero-cost mode where only verified free-tier
//! vision AI models are permitted. Paid, decommissioned, unverified, and third-party
//! aggregator models are strictly rejected to prevent any accidental API billing.

use std::fmt;

/// Verified free vision models for Google Gemini (Google AI Studio free tier).
pub const GEMINI_ZERO_COST_MODELS: &[&str] = &[
    "gemini-3.5-flash-lite",
    "gemini-flash-lite-latest",
    "gemini-3.8-flash",
    "gemini-3.5-flash",
    "gemini-flash-latest",
    "gemini-2.5-flash",
    "gemini-2.0-flash",
    "gemini-2.0-flash-exp",
    "gemini-1.5-flash",
];

/// Verified free vision models for Z.AI / BigModel.
///
/// NOTE: `glm-4.6v-flash` is the verified $0 free-tier vision model on Z.AI (`https://api.z.ai/api/paas/v4`,
/// verified against official Z.AI documentation pricing: $0 input / $0 cached / $0 output).
/// `glm-4v-flash` is retained for legacy BigModel (`open.bigmodel.cn`) free-tier compatibility.
/// Paid models (`glm-4v-plus`, `glm-4.6v`, `glm-4.6v-flashx`, `glm-4.5v`, `glm-5.3-flash`)
/// are strictly NOT allowlisted.
pub const GLM_ZERO_COST_MODELS: &[&str] = &[
    "glm-4.6v-flash",
    "glm-4v-flash",
];

/// Verified active free vision models on GroqCloud.
///
/// NOTE: `llama-3.2-11b-vision-preview` was decommissioned on April 14, 2025
/// (returning HTTP 400 model_decommissioned) and is explicitly NOT allowlisted.
/// `qwen/qwen3.8-27b` is the active multimodal model on GroqCloud.
pub const GROQ_ZERO_COST_MODELS: &[&str] = &[
    "qwen/qwen3.8-27b",
];

/// OpenRouter models allowlisted in zero-cost mode.
///
/// In strict zero-cost mode, OpenRouter is completely DISABLED (empty allowlist).
/// Aggregator routing cannot guarantee zero-cost isolation, free model endpoints
/// frequently rotate or exhaust context, and fallback arrays can route to paid models.
pub const OPENROUTER_ZERO_COST_MODELS: &[&str] = &[];

/// Internal test mock models permitted in zero-cost test environments.
pub const MOCK_ZERO_COST_MODELS: &[&str] = &[
    "mock-vision-v1",
    "mock-model-v1",
    "mock-vision-v2",
    "mock-model",
    "record_mock",
];

/// Structured reasons for zero-cost policy disqualification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZeroCostDisqualificationReason {
    OpenRouterAggregatorRisk,
    PaidModel { provider: String, model: String },
    DecommissionedModel { provider: String, model: String },
    UnverifiedOrUnknownModel { provider: String, model: String },
    UnknownProvider { provider: String },
}

impl fmt::Display for ZeroCostDisqualificationReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenRouterAggregatorRisk => write!(
                f,
                "OpenRouter is disabled in zero-cost mode because third-party aggregator routing cannot guarantee strict zero-cost isolation or prevent paid model rollover."
            ),
            Self::PaidModel { provider, model } => write!(
                f,
                "Model '{}' on provider '{}' is a paid pay-as-you-go model and is not eligible in zero-cost mode.",
                model, provider
            ),
            Self::DecommissionedModel { provider, model } => write!(
                f,
                "Model '{}' on provider '{}' has been decommissioned by the provider and is not eligible.",
                model, provider
            ),
            Self::UnverifiedOrUnknownModel { provider, model } => write!(
                f,
                "Model '{}' on provider '{}' is not on the verified zero-cost allowlist.",
                model, provider
            ),
            Self::UnknownProvider { provider } => write!(
                f,
                "Provider '{}' is not recognized as an eligible zero-cost vision provider.",
                provider
            ),
        }
    }
}

/// Checks whether a specific provider and model pair is permitted under zero-cost policy.
pub fn is_model_zero_cost_allowed(provider_id: &str, model: &str) -> bool {
    check_zero_cost_eligibility(provider_id, model).is_ok()
}

/// Validates whether a specific provider and model pair satisfies the zero-cost policy.
///
/// Returns `Ok(())` if eligible, or `Err(ZeroCostDisqualificationReason)` with a precise explanation.
pub fn check_zero_cost_eligibility(
    provider_id: &str,
    model: &str,
) -> Result<(), ZeroCostDisqualificationReason> {
    let p_lower = provider_id.trim().to_lowercase();
    let m_trim = model.trim();

    // 1. OpenRouter is unconditionally blocked in zero-cost mode
    if p_lower.starts_with("openrouter") {
        return Err(ZeroCostDisqualificationReason::OpenRouterAggregatorRisk);
    }

    let provider_base = if p_lower.starts_with("gemini") {
        "gemini"
    } else if p_lower.starts_with("glm") {
        "glm"
    } else if p_lower.starts_with("groq") {
        "groq"
    } else if p_lower.starts_with("mock") || p_lower.contains("mock") {
        "mock"
    } else {
        p_lower.as_str()
    };

    // 2. Provider-specific checks
    match provider_base {
        "gemini" => {
            if GEMINI_ZERO_COST_MODELS.contains(&m_trim) {
                Ok(())
            } else if m_trim.contains("pro") || m_trim.contains("ultra") {
                Err(ZeroCostDisqualificationReason::PaidModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            } else {
                Err(ZeroCostDisqualificationReason::UnverifiedOrUnknownModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            }
        }
        "glm" => {
            if GLM_ZERO_COST_MODELS.contains(&m_trim) {
                Ok(())
            } else if m_trim == "glm-4v-plus"
                || m_trim == "glm-4v"
                || m_trim == "glm-4.6v"
                || m_trim == "glm-4.6v-flashx"
                || m_trim == "glm-4.5v"
                || m_trim == "glm-5.3-flash"
                || m_trim == "glm-5.3-flashx"
                || m_trim.contains("plus")
                || m_trim.contains("flashx")
            {
                Err(ZeroCostDisqualificationReason::PaidModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            } else {
                Err(ZeroCostDisqualificationReason::UnverifiedOrUnknownModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            }
        }
        "groq" => {
            if GROQ_ZERO_COST_MODELS.contains(&m_trim) {
                Ok(())
            } else if m_trim.contains("llama-3.2") && m_trim.contains("preview") {
                Err(ZeroCostDisqualificationReason::DecommissionedModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            } else {
                Err(ZeroCostDisqualificationReason::UnverifiedOrUnknownModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            }
        }
        "mock" => {
            if MOCK_ZERO_COST_MODELS.contains(&m_trim) {
                Ok(())
            } else {
                Err(ZeroCostDisqualificationReason::UnverifiedOrUnknownModel {
                    provider: p_lower,
                    model: m_trim.to_string(),
                })
            }
        }
        _ => Err(ZeroCostDisqualificationReason::UnknownProvider {
            provider: p_lower,
        }),
    }
}
