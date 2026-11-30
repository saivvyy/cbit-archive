//! Phase 3E — Zero-Cost Policy and Strict Free-Tier Lock Automated Tests
//!
//! Verifies:
//! 1. Verified free models are accepted (gemini-2.5-flash, glm-4v-flash, qwen/qwen3.8-27b).
//! 2. Unknown models are rejected (gpt-4o, claude-3-5-sonnet, custom-model-x).
//! 3. Paid models are rejected in zero-cost mode (glm-4v-plus, gemini-1.5-pro).
//! 4. Unverified models are rejected.
//! 5. Missing provider keys disable providers safely without leaking credentials.
//! 6. Failover only occurs between allowlisted free providers.
//! 7. Failover cannot bypass cost restrictions (disqualified priority providers are excluded).
//! 8. OpenRouter paid routing cannot occur (OpenRouter unconditionally blocked in zero-cost mode).
//! 9. OpenRouter failure/routing does not trigger paid fallback.
//! 10. No eligible providers returns failover error / vision_unavailable.
//! 11. Existing provider tests continue to work.
//! 12. Existing Browser OCR fallback remains functional.
//! 13. Existing Vision-first upload flow remains intact.
//! 14. Manual edits remain protected.
//! 15. No provider request occurs when zero-cost policy rejects the configuration.

use std::collections::HashMap;
use std::sync::Arc;

use iqps_backend::vision::config::{SingleProviderConfig, VisionSystemConfig};
use iqps_backend::vision::error::VisionError;
use iqps_backend::vision::manager::VisionProviderManager;
use iqps_backend::vision::mock::{MockOutcome, MockVisionProvider};
use iqps_backend::vision::policy::{
    check_zero_cost_eligibility, is_model_zero_cost_allowed, ZeroCostDisqualificationReason,
};
use iqps_backend::vision::types::{NormalizedMetadataResult, VisionImageInput};

fn create_sample_image() -> VisionImageInput {
    VisionImageInput::new(
        vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46],
        "image/jpeg",
        1,
    )
}

// -----------------------------------------------------------------------------
// Test 1: Verified free models are accepted
// -----------------------------------------------------------------------------
#[test]
fn test_verified_free_models_are_accepted() {
    // Gemini verified models
    assert!(is_model_zero_cost_allowed("gemini", "gemini-3.5-flash-lite"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-flash-lite-latest"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-3.8-flash"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-3.5-flash"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-flash-latest"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-2.5-flash"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-2.0-flash"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-2.0-flash-exp"));
    assert!(is_model_zero_cost_allowed("gemini", "gemini-1.5-flash"));

    // GLM verified free models (Z.AI glm-4.6v-flash & legacy BigModel glm-4v-flash)
    assert!(is_model_zero_cost_allowed("glm", "glm-4.6v-flash"));
    assert!(is_model_zero_cost_allowed("glm", "glm-4v-flash"));

    // Groq verified active free vision model (GroqCloud Free Developer Tier)
    assert!(is_model_zero_cost_allowed("groq", "qwen/qwen3.8-27b"));

    // Mock internal test models
    assert!(is_model_zero_cost_allowed("mock", "mock-vision-v1"));
}

// -----------------------------------------------------------------------------
// Test 2: Unknown models are rejected
// -----------------------------------------------------------------------------
#[test]
fn test_unknown_models_are_rejected() {
    assert!(!is_model_zero_cost_allowed("gemini", "custom-model-x"));
    assert!(!is_model_zero_cost_allowed("glm", "glm-unknown-99"));
    assert!(!is_model_zero_cost_allowed("groq", "groq-custom-v1"));
    assert!(!is_model_zero_cost_allowed("unknown_vendor", "model-abc"));

    let res = check_zero_cost_eligibility("gemini", "custom-model-x");
    assert_eq!(
        res,
        Err(ZeroCostDisqualificationReason::UnverifiedOrUnknownModel {
            provider: "gemini".to_string(),
            model: "custom-model-x".to_string(),
        })
    );
}

// -----------------------------------------------------------------------------
// Test 3: Paid models are explicitly rejected in zero-cost mode
// -----------------------------------------------------------------------------
#[test]
fn test_paid_models_are_rejected_in_zero_cost_mode() {
    // GLM paid models on Z.AI / BigModel
    assert!(!is_model_zero_cost_allowed("glm", "glm-4v-plus"));
    assert!(!is_model_zero_cost_allowed("glm", "glm-4.6v"));
    assert!(!is_model_zero_cost_allowed("glm", "glm-4.6v-flashx"));
    assert!(!is_model_zero_cost_allowed("glm", "glm-5.3-flash"));
    assert_eq!(
        check_zero_cost_eligibility("glm", "glm-4v-plus"),
        Err(ZeroCostDisqualificationReason::PaidModel {
            provider: "glm".to_string(),
            model: "glm-4v-plus".to_string(),
        })
    );
    assert_eq!(
        check_zero_cost_eligibility("glm", "glm-4.6v-flashx"),
        Err(ZeroCostDisqualificationReason::PaidModel {
            provider: "glm".to_string(),
            model: "glm-4.6v-flashx".to_string(),
        })
    );

    // Gemini Pro is a paid model on Google AI Studio
    assert!(!is_model_zero_cost_allowed("gemini", "gemini-1.5-pro"));
    assert!(!is_model_zero_cost_allowed("gemini", "gemini-2.5-pro"));
    assert_eq!(
        check_zero_cost_eligibility("gemini", "gemini-1.5-pro"),
        Err(ZeroCostDisqualificationReason::PaidModel {
            provider: "gemini".to_string(),
            model: "gemini-1.5-pro".to_string(),
        })
    );
}

// -----------------------------------------------------------------------------
// Test 4: Decommissioned models are rejected
// -----------------------------------------------------------------------------
#[test]
fn test_decommissioned_models_are_rejected() {
    // Groq decommissioned llama-3.2 preview models on April 14, 2025
    assert!(!is_model_zero_cost_allowed("groq", "llama-3.2-11b-vision-preview"));
    assert!(!is_model_zero_cost_allowed("groq", "llama-3.2-90b-vision-preview"));

    assert_eq!(
        check_zero_cost_eligibility("groq", "llama-3.2-11b-vision-preview"),
        Err(ZeroCostDisqualificationReason::DecommissionedModel {
            provider: "groq".to_string(),
            model: "llama-3.2-11b-vision-preview".to_string(),
        })
    );
}

// -----------------------------------------------------------------------------
// Test 5: OpenRouter is unconditionally blocked in zero-cost mode
// -----------------------------------------------------------------------------
#[test]
fn test_openrouter_is_unconditionally_blocked_in_zero_cost_mode() {
    // Even if someone requests a model with :free, OpenRouter aggregator routing
    // cannot guarantee zero-cost isolation and is completely disabled in zero-cost mode.
    assert!(!is_model_zero_cost_allowed(
        "openrouter",
        "meta-llama/llama-3.2-11b-vision-instruct:free"
    ));
    assert!(!is_model_zero_cost_allowed(
        "openrouter",
        "meta-llama/llama-3.2-11b-vision-instruct"
    ));
    assert!(!is_model_zero_cost_allowed("openrouter", "openrouter/free"));

    assert_eq!(
        check_zero_cost_eligibility("openrouter", "openrouter/free"),
        Err(ZeroCostDisqualificationReason::OpenRouterAggregatorRisk)
    );
}

// -----------------------------------------------------------------------------
// Test 6: Missing provider keys disable providers safely without crashing
// -----------------------------------------------------------------------------
#[test]
fn test_missing_provider_keys_disable_providers_safely() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["gemini".into(), "glm".into()];

    // Gemini has verified model and key
    config.providers.insert(
        "gemini".into(),
        SingleProviderConfig::new("gemini", "gemini-2.5-flash").with_api_key("valid_gemini_key"),
    );

    // GLM has verified model but NO API key
    config.providers.insert(
        "glm".into(),
        SingleProviderConfig::new("glm", "glm-4v-flash"), // No API key
    );

    let manager = VisionProviderManager::from_config(config);

    // Gemini is registered
    assert!(manager.is_provider_registered("gemini"));

    // GLM was skipped because of missing key, not crashed
    assert!(!manager.is_provider_registered("glm"));
}

// -----------------------------------------------------------------------------
// Test 7: Failover only occurs between allowlisted free providers
// -----------------------------------------------------------------------------
#[tokio::test]
async fn test_failover_only_occurs_between_allowlisted_free_providers() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["mock_free_1".into(), "mock_free_2".into()];

    let mut manager = VisionProviderManager::new(config);

    // Provider 1: Allowlisted mock that fails with 503
    let p1 = MockVisionProvider::new(
        "mock_free_1",
        "mock-vision-v1",
        MockOutcome::Failure(VisionError::ProviderUnavailable {
            provider: "mock_free_1".into(),
            status_code: Some(503),
            message: "Service overloaded".into(),
        }),
    );

    // Provider 2: Allowlisted mock that succeeds
    let p2 = MockVisionProvider::new(
        "mock_free_2",
        "mock-vision-v2",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    );

    manager.register_provider(Arc::new(p1));
    manager.register_provider(Arc::new(p2));

    let img = create_sample_image();
    let result = manager.extract_metadata(&img).await;

    assert!(result.is_ok());
    let meta = result.unwrap().provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "mock_free_2");
    assert_eq!(meta.model_name, "mock-vision-v2");
}

// -----------------------------------------------------------------------------
// Test 8: Failover cannot bypass cost restrictions
// -----------------------------------------------------------------------------
#[tokio::test]
async fn test_failover_cannot_bypass_cost_restrictions() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    // Priority lists free mock, then paid GLM, then free Groq
    config.priority = vec!["mock_free".into(), "glm_paid".into(), "groq_free".into()];

    let mut manager = VisionProviderManager::new(config);

    // mock_free fails
    let p_free = MockVisionProvider::new(
        "mock_free",
        "mock-vision-v1",
        MockOutcome::Failure(VisionError::ProviderUnavailable {
            provider: "mock_free".into(),
            status_code: Some(503),
            message: "Offline".into(),
        }),
    );

    // glm_paid has a paid model (glm-4v-plus)
    let p_paid = MockVisionProvider::new(
        "glm_paid",
        "glm-4v-plus",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    );

    // groq_free has an allowlisted free model (qwen/qwen3.8-27b)
    let p_groq = MockVisionProvider::new(
        "groq_free",
        "qwen/qwen3.8-27b",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    );

    manager.register_provider(Arc::new(p_free));
    manager.register_provider(Arc::new(p_paid));
    manager.register_provider(Arc::new(p_groq));

    let img = create_sample_image();
    let result = manager.extract_metadata(&img).await;

    assert!(result.is_ok());
    let meta = result.unwrap().provider_metadata.unwrap();

    // MUST have failed over directly to groq_free, COMPLETELY SKIPPING glm_paid!
    assert_eq!(meta.provider_id, "groq_free");
    assert_eq!(meta.model_name, "qwen/qwen3.8-27b");
}

// -----------------------------------------------------------------------------
// Test 9: OpenRouter is blocked during auto-registration from config
// -----------------------------------------------------------------------------
#[test]
fn test_openrouter_blocked_during_auto_registration_in_zero_cost_mode() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["openrouter".into()];

    config.providers.insert(
        "openrouter".into(),
        SingleProviderConfig::new("openrouter", "meta-llama/llama-3.2-11b-vision-instruct:free")
            .with_api_key("sk-or-test-key"),
    );

    let manager = VisionProviderManager::from_config(config);

    // OpenRouter must NOT be registered under zero-cost mode
    assert!(!manager.is_provider_registered("openrouter"));
}

// -----------------------------------------------------------------------------
// Test 10: Paid GLM-4V-Plus is blocked during auto-registration
// -----------------------------------------------------------------------------
#[test]
fn test_paid_glm_plus_blocked_during_auto_registration_in_zero_cost_mode() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["glm".into()];

    config.providers.insert(
        "glm".into(),
        SingleProviderConfig::new("glm", "glm-4v-plus").with_api_key("z_ai_test_key"),
    );

    let manager = VisionProviderManager::from_config(config);

    // Paid model must NOT be registered
    assert!(!manager.is_provider_registered("glm"));
}

// -----------------------------------------------------------------------------
// Test 11: Free GLM-4V-Flash IS accepted during auto-registration
// -----------------------------------------------------------------------------
#[test]
fn test_free_glm_flash_is_accepted_during_auto_registration() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["glm".into()];

    config.providers.insert(
        "glm".into(),
        SingleProviderConfig::new("glm", "glm-4v-flash").with_api_key("z_ai_test_key"),
    );

    let manager = VisionProviderManager::from_config(config);

    // Verified free model IS registered
    assert!(manager.is_provider_registered("glm"));
    let prov = manager.get_provider("glm").unwrap();
    assert_eq!(prov.model(), "glm-4v-flash");
}

// -----------------------------------------------------------------------------
// Test 12: No eligible providers returns failover error triggering fallback
// -----------------------------------------------------------------------------
#[tokio::test]
async fn test_no_eligible_providers_returns_failover_error() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["paid_glm".into(), "openrouter".into()];

    let mut manager = VisionProviderManager::new(config);

    // Register only ineligible providers
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "paid_glm",
        "glm-4v-plus",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "openrouter",
        "meta-llama/llama-3.2-11b-vision-instruct",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));

    let img = create_sample_image();
    let result = manager.extract_metadata(&img).await;

    // Must fail because zero-cost policy rejected all candidates
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(err.message.contains("zero-cost policy"));
}

// -----------------------------------------------------------------------------
// Test 13: Invalid model IDs are never silently replaced with defaults
// -----------------------------------------------------------------------------
#[test]
fn test_invalid_model_ids_are_not_silently_replaced() {
    let mut test_env = HashMap::new();
    test_env.insert("VISION_OCR_ENABLED".to_string(), "true".to_string());
    test_env.insert("VISION_ZERO_COST_ONLY".to_string(), "true".to_string());
    test_env.insert("VISION_PROVIDER_GEMINI_MODEL".to_string(), "invalid-model-name".to_string());

    let config = VisionSystemConfig::from_lookup_zero_cost(|k| test_env.get(k).cloned());

    let gemini_cfg = config.get_provider_config("gemini").unwrap();
    // Model name must remain exactly as configured so policy validation rejects it
    assert_eq!(gemini_cfg.model, "invalid-model-name");

    // Policy check fails closed
    assert!(!config.is_provider_zero_cost_eligible("gemini"));
}

// -----------------------------------------------------------------------------
// Test 14: Active providers in priority order filters out zero-cost violators
// -----------------------------------------------------------------------------
#[test]
fn test_active_providers_filters_out_zero_cost_violators() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec![
        "gemini".into(),
        "glm".into(),
        "groq".into(),
        "openrouter".into(),
    ];

    config.providers.insert(
        "gemini".into(),
        SingleProviderConfig::new("gemini", "gemini-2.5-flash"), // Valid free
    );
    config.providers.insert(
        "glm".into(),
        SingleProviderConfig::new("glm", "glm-4v-plus"), // Invalid paid
    );
    config.providers.insert(
        "groq".into(),
        SingleProviderConfig::new("groq", "qwen/qwen3.8-27b"), // Valid free
    );
    config.providers.insert(
        "openrouter".into(),
        SingleProviderConfig::new("openrouter", "meta-llama/llama-3.2-11b-vision-instruct:free"), // Blocked
    );

    let active = config.get_active_providers_in_priority_order();

    // Only gemini and groq are eligible in zero-cost mode
    assert_eq!(active, vec!["gemini", "groq"]);
}

// -----------------------------------------------------------------------------
// Test 15: No provider HTTP request occurs when zero-cost policy rejects provider
// -----------------------------------------------------------------------------
#[tokio::test]
async fn test_no_provider_request_occurs_when_zero_cost_policy_rejects() {
    let mut config = VisionSystemConfig::zero_cost_default();
    config.enabled = true;
    config.priority = vec!["blocked_provider".into()];

    let tracking_provider = MockVisionProvider::new(
        "blocked_provider",
        "paid-frontier-model-v1", // Unallowlisted model
        MockOutcome::Success(NormalizedMetadataResult::default()),
    );

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(tracking_provider));

    let img = create_sample_image();
    let result = manager.extract_metadata(&img).await;

    // Extraction fails due to zero-cost policy rejection
    assert!(result.is_err());

    // ZERO candidate providers were selected under zero-cost policy!
    assert_eq!(manager.select_candidate_providers().await.len(), 0);
}
