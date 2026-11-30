//! Comprehensive tests for Phase 1: Multi-Provider Vision OCR Foundation.
//!
//! Validates:
//! - Common interface implementation
//! - Provider registration and lookup
//! - Disabled provider exclusion
//! - Configured priority ordering
//! - Mock provider invocation and metadata extraction
//! - Unified metadata schema (fields, confidence, evidence, uncertainty)
//! - Error mapping into structured categories
//! - Cascading failover when primary providers fail
//! - Retry with backoff for retryable errors (RateLimited, Timeout)
//! - Provider cooldown tracking
//! - Environment variable configuration parsing
//! - Security: credential and image byte redaction in Debug/Logs

use std::collections::HashMap;
use std::sync::Arc;

use iqps_backend::vision::{
    ExtractedField, MockOutcome, MockVisionProvider, NormalizedMetadataResult,
    SingleProviderConfig, VisionError, VisionErrorCategory, VisionImageInput,
    VisionProvider, VisionProviderManager, VisionSystemConfig,
};

#[tokio::test]
async fn test_provider_implements_common_interface() {
    let mock = MockVisionProvider::new(
        "mock_provider",
        "mock-model-v1",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    );

    assert_eq!(mock.id(), "mock_provider");
    assert_eq!(mock.model(), "mock-model-v1");
    assert!(mock.is_enabled());
    assert!(mock.is_available().await);
}

#[tokio::test]
async fn test_provider_registration_and_lookup() {
    let config = VisionSystemConfig::default();
    let mut manager = VisionProviderManager::new(config);

    assert!(!manager.is_provider_registered("test_provider"));

    let provider = Arc::new(MockVisionProvider::new(
        "test_provider",
        "v1",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    ));

    manager.register_provider(provider);

    assert!(manager.is_provider_registered("test_provider"));
    assert!(manager.is_provider_registered("TEST_PROVIDER")); // Case-insensitive lookup
    assert!(manager.get_provider("test_provider").is_some());
    assert!(manager.get_provider("non_existent").is_none());
}

#[tokio::test]
async fn test_disabled_providers_are_excluded() {
    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["provider_a".into(), "provider_b".into(), "provider_c".into()],
        ..Default::default()
    };

    // Explicitly disable provider_b via config
    let mut cfg_b = SingleProviderConfig::new("provider_b", "model-b");
    cfg_b.enabled = false;
    config.providers.insert("provider_b".into(), cfg_b);

    let mut manager = VisionProviderManager::new(config);

    // Register provider_a (enabled), provider_b (disabled in config), provider_c (disabled on instance)
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "provider_a",
        "m_a",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));

    manager.register_provider(Arc::new(MockVisionProvider::new(
        "provider_b",
        "m_b",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));

    manager.register_provider(Arc::new(
        MockVisionProvider::new(
            "provider_c",
            "m_c",
            MockOutcome::Success(NormalizedMetadataResult::default()),
        )
        .with_enabled(false),
    ));

    let candidates = manager.select_candidate_providers().await;
    let candidate_ids: Vec<&str> = candidates.iter().map(|p| p.id()).collect();

    // Only provider_a should be eligible
    assert_eq!(candidate_ids, vec!["provider_a"]);
}

#[tokio::test]
async fn test_provider_ordering_and_priority() {
    let config = VisionSystemConfig {
        enabled: true,
        priority: vec!["third".into(), "first".into(), "second".into()],
        ..Default::default()
    };

    let mut manager = VisionProviderManager::new(config);

    manager.register_provider(Arc::new(MockVisionProvider::new(
        "first",
        "m1",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "second",
        "m2",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "third",
        "m3",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));

    let candidates = manager.select_candidate_providers().await;
    let candidate_ids: Vec<&str> = candidates.iter().map(|p| p.id()).collect();

    // Order must strictly follow configured priority: third, first, second
    assert_eq!(candidate_ids, vec!["third", "first", "second"]);
}

#[tokio::test]
async fn test_mock_provider_invocation_and_unified_metadata() {
    let mut expected_result = NormalizedMetadataResult::default();
    expected_result.course_code = ExtractedField::with_value("22CHE20".to_string())
        .with_confidence(0.98)
        .with_evidence("Code No.: 22CHE20");
    expected_result.course_name = ExtractedField::with_value("Process Intensification".to_string())
        .with_confidence(0.95)
        .with_evidence("Process Intensification");
    expected_result.regulation = ExtractedField::with_value("R22".to_string())
        .with_confidence(0.99)
        .with_evidence("[ R22 ]");
    expected_result.branch = ExtractedField::with_value("CHEM".to_string())
        .with_confidence(0.92)
        .with_evidence("B.Tech. (Chem)");
    expected_result.semester = ExtractedField::with_value("7".to_string())
        .with_confidence(0.94)
        .with_evidence("VII Sem");
    expected_result.exam = ExtractedField::with_value("see".to_string())
        .with_confidence(0.96)
        .with_evidence("(Main) Examination");
    expected_result.year = ExtractedField::with_value(2025)
        .with_confidence(0.97)
        .with_evidence("November 2025");

    // Unresolved fields remain empty/uncertain (no fabrication)
    assert!(expected_result.academic_year.is_uncertain);
    assert_eq!(expected_result.academic_year.value, None);

    let config = VisionSystemConfig {
        enabled: true,
        priority: vec!["mock_primary".into()],
        ..Default::default()
    };

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "mock_primary",
        "mock-vision-v2",
        MockOutcome::Success(expected_result.clone()),
    )));

    let dummy_image = VisionImageInput::new(vec![0xFF, 0xD8, 0xFF], "image/jpeg", 1);
    let extracted = manager.extract_metadata(&dummy_image).await.expect("Extraction should succeed");

    assert_eq!(extracted.course_code.value.as_deref(), Some("22CHE20"));
    assert_eq!(extracted.course_code.confidence, Some(0.98));
    assert_eq!(extracted.course_code.evidence.as_deref(), Some("Code No.: 22CHE20"));
    assert!(!extracted.course_code.is_uncertain);

    assert_eq!(extracted.course_name.value.as_deref(), Some("Process Intensification"));
    assert_eq!(extracted.regulation.value.as_deref(), Some("R22"));
    assert_eq!(extracted.branch.value.as_deref(), Some("CHEM"));
    assert_eq!(extracted.semester.value.as_deref(), Some("7"));
    assert_eq!(extracted.exam.value.as_deref(), Some("see"));
    assert_eq!(extracted.year.value, Some(2025));

    // Missing field behavior
    assert!(extracted.academic_year.is_uncertain);
    assert_eq!(extracted.academic_year.value, None);

    // Provenance metadata verification
    let meta = extracted.provider_metadata.expect("Provenance metadata must be recorded");
    assert_eq!(meta.provider_id, "mock_primary");
    assert_eq!(meta.model_name, "mock-vision-v2");
    assert_eq!(meta.attempts, 1);
}

#[tokio::test]
async fn test_error_categorization_and_retryability() {
    let rate_limited = VisionError::RateLimited {
        provider: "test".into(),
        retry_after_secs: Some(5),
        message: "Too Many Requests".into(),
    };
    assert_eq!(rate_limited.category(), VisionErrorCategory::RateLimited);
    assert!(rate_limited.is_retryable());
    assert!(rate_limited.is_failover_eligible());

    let quota_exhausted = VisionError::QuotaExhausted {
        provider: "test".into(),
        message: "Monthly quota exceeded".into(),
    };
    assert_eq!(quota_exhausted.category(), VisionErrorCategory::QuotaExhausted);
    assert!(!quota_exhausted.is_retryable()); // Don't retry same provider on quota exhaustion
    assert!(quota_exhausted.is_failover_eligible()); // Must failover to next provider

    let timeout = VisionError::Timeout {
        provider: "test".into(),
        timeout_secs: 10,
        message: "Timed out".into(),
    };
    assert_eq!(timeout.category(), VisionErrorCategory::Timeout);
    assert!(timeout.is_retryable());

    let auth_error = VisionError::AuthenticationError {
        provider: "test".into(),
        message: "Invalid API Key".into(),
    };
    assert_eq!(auth_error.category(), VisionErrorCategory::AuthenticationError);
    assert!(!auth_error.is_retryable());
    assert!(auth_error.is_failover_eligible());

    let invalid_resp = VisionError::InvalidResponse {
        provider: "test".into(),
        details: "Malformed JSON".into(),
    };
    assert_eq!(invalid_resp.category(), VisionErrorCategory::InvalidResponse);
    assert!(!invalid_resp.is_retryable());
    assert!(invalid_resp.is_failover_eligible());
}

#[tokio::test]
async fn test_cascading_failover_on_provider_error() {
    let config = VisionSystemConfig {
        enabled: true,
        priority: vec!["failing_provider".into(), "backup_provider".into()],
        ..Default::default()
    };

    let mut manager = VisionProviderManager::new(config);

    // Primary fails with QuotaExhausted
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "failing_provider",
        "model-a",
        MockOutcome::Failure(VisionError::QuotaExhausted {
            provider: "failing_provider".into(),
            message: "Project credit quota exceeded".into(),
        }),
    )));

    // Backup succeeds
    let mut backup_result = NormalizedMetadataResult::default();
    backup_result.course_code = ExtractedField::with_value("20CSC01".into());

    let backup_provider = Arc::new(MockVisionProvider::new(
        "backup_provider",
        "model-b",
        MockOutcome::Success(backup_result),
    ));
    manager.register_provider(backup_provider.clone());

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);
    let result = manager.extract_metadata(&image).await.expect("Failover should succeed");

    assert_eq!(result.course_code.value.as_deref(), Some("20CSC01"));
    let meta = result.provider_metadata.expect("Provenance metadata");
    assert_eq!(meta.provider_id, "backup_provider");
    assert_eq!(meta.model_name, "model-b");
    assert_eq!(backup_provider.invocation_count(), 1);
}

#[tokio::test]
async fn test_retry_with_backoff_on_retryable_error() {
    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["flaky_provider".into()],
        ..Default::default()
    };

    let mut p_cfg = SingleProviderConfig::new("flaky_provider", "flaky-model");
    p_cfg.max_retries = 2;
    p_cfg.retry_backoff_ms = 10; // Fast for unit tests
    config.providers.insert("flaky_provider".into(), p_cfg);

    let mut manager = VisionProviderManager::new(config);

    let mut success_res = NormalizedMetadataResult::default();
    success_res.course_name = ExtractedField::with_value("Discrete Mathematics".into());

    // Sequence: Attempt 1 fails with RateLimited, Attempt 2 succeeds
    let outcome_sequence = vec![
        Err(VisionError::RateLimited {
            provider: "flaky_provider".into(),
            retry_after_secs: None,
            message: "Temporary rate limit".into(),
        }),
        Ok(success_res),
    ];

    let provider = Arc::new(MockVisionProvider::new(
        "flaky_provider",
        "flaky-model",
        MockOutcome::Sequence(outcome_sequence),
    ));
    manager.register_provider(provider.clone());

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);
    let result = manager.extract_metadata(&image).await.expect("Retry should succeed on 2nd attempt");

    assert_eq!(result.course_name.value.as_deref(), Some("Discrete Mathematics"));
    assert_eq!(provider.invocation_count(), 2);
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.attempts, 2);
}

#[tokio::test]
async fn test_provider_cooldown_behavior() {
    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["primary_exhausted".into(), "secondary".into()],
        ..Default::default()
    };

    let mut primary_cfg = SingleProviderConfig::new("primary_exhausted", "model-p");
    primary_cfg.cooldown_secs = 60;
    config.providers.insert("primary_exhausted".into(), primary_cfg);

    let mut manager = VisionProviderManager::new(config);

    let primary_mock = Arc::new(MockVisionProvider::new(
        "primary_exhausted",
        "model-p",
        MockOutcome::Failure(VisionError::QuotaExhausted {
            provider: "primary_exhausted".into(),
            message: "Quota reached".into(),
        }),
    ));

    let secondary_mock = Arc::new(MockVisionProvider::new(
        "secondary",
        "model-s",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    ));

    manager.register_provider(primary_mock.clone());
    manager.register_provider(secondary_mock.clone());

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);

    // Call 1: primary fails, triggers cooldown, secondary succeeds
    let res1 = manager.extract_metadata(&image).await;
    assert!(res1.is_ok());
    assert_eq!(primary_mock.invocation_count(), 1);
    assert_eq!(secondary_mock.invocation_count(), 1);

    // Verify primary is now in cooldown
    assert!(manager.is_in_cooldown("primary_exhausted").await);

    // Call 2: primary is skipped because it's in cooldown!
    let res2 = manager.extract_metadata(&image).await;
    assert!(res2.is_ok());
    assert_eq!(primary_mock.invocation_count(), 1); // Not invoked again!
    assert_eq!(secondary_mock.invocation_count(), 2); // Secondary handled it directly
}

#[tokio::test]
async fn test_all_providers_failing_returns_failover_error() {
    let config = VisionSystemConfig {
        enabled: true,
        priority: vec!["p1".into(), "p2".into()],
        ..Default::default()
    };

    let mut manager = VisionProviderManager::new(config);

    manager.register_provider(Arc::new(MockVisionProvider::new(
        "p1",
        "m1",
        MockOutcome::Failure(VisionError::AuthenticationError {
            provider: "p1".into(),
            message: "Bad key".into(),
        }),
    )));

    manager.register_provider(Arc::new(MockVisionProvider::new(
        "p2",
        "m2",
        MockOutcome::Failure(VisionError::ProviderUnavailable {
            provider: "p2".into(),
            status_code: Some(503),
            message: "Service Unavailable".into(),
        }),
    )));

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);
    let err = manager.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.attempts.len(), 2);
    assert_eq!(err.attempts[0].category(), VisionErrorCategory::AuthenticationError);
    assert_eq!(err.attempts[1].category(), VisionErrorCategory::ProviderUnavailable);
}

#[test]
fn test_configuration_parsing_from_environment() {
    let mut test_env = HashMap::new();
    test_env.insert("VISION_OCR_ENABLED".to_string(), "true".to_string());
    test_env.insert(
        "VISION_PROVIDER_PRIORITY".to_string(),
        "gemini,glm,groq,openrouter".to_string(),
    );
    test_env.insert("VISION_DEFAULT_TIMEOUT_SECS".to_string(), "45".to_string());
    test_env.insert("VISION_DEFAULT_MAX_RETRIES".to_string(), "3".to_string());

    test_env.insert("VISION_PROVIDER_GEMINI_ENABLED".to_string(), "true".to_string());
    test_env.insert("VISION_PROVIDER_GEMINI_MODEL".to_string(), "gemini-1.5-flash".to_string());
    test_env.insert("VISION_PROVIDER_GEMINI_API_KEY".to_string(), "secret_gemini_key_123".to_string());
    test_env.insert("VISION_PROVIDER_GEMINI_TIMEOUT_SECS".to_string(), "20".to_string());

    test_env.insert("VISION_PROVIDER_GLM_ENABLED".to_string(), "false".to_string());
    test_env.insert("VISION_PROVIDER_GLM_MODEL".to_string(), "glm-4v-plus".to_string());
    test_env.insert("VISION_PROVIDER_GLM_API_KEY".to_string(), "secret_glm_key_456".to_string());

    let config = VisionSystemConfig::from_lookup(|k| test_env.get(k).cloned());

    assert!(config.enabled);
    assert_eq!(config.default_timeout_secs, 45);
    assert_eq!(config.default_max_retries, 3);
    assert_eq!(config.priority, vec!["gemini", "glm", "groq", "openrouter"]);

    // Active providers (excluding disabled glm)
    let active = config.get_active_providers_in_priority_order();
    assert_eq!(active, vec!["gemini", "groq", "openrouter"]);

    // Gemini provider settings
    let gemini_cfg = config.get_provider_config("gemini").expect("Gemini config should exist");
    assert!(gemini_cfg.enabled);
    assert_eq!(gemini_cfg.model, "gemini-1.5-flash");
    assert_eq!(gemini_cfg.timeout_secs, 20);
    assert_eq!(gemini_cfg.api_key(), Some("secret_gemini_key_123"));

    // GLM provider settings
    let glm_cfg = config.get_provider_config("glm").expect("GLM config should exist");
    assert!(!glm_cfg.enabled);
    assert_eq!(glm_cfg.model, "glm-4v-plus");
}

#[test]
fn test_default_provider_priority_and_safety_bounds() {
    // Empty env: verify canonical defaults for CBIT Archive
    let config = VisionSystemConfig::from_lookup(|_| None);
    assert!(!config.enabled);
    assert_eq!(
        config.priority,
        vec!["gemini", "glm", "groq", "openrouter"]
    );
    assert_eq!(config.default_timeout_secs, 30);
    assert_eq!(config.default_max_retries, 2);

    // Unsafe / out-of-range configuration: verify safe clamping
    let mut extreme_env: HashMap<String, String> = HashMap::new();
    extreme_env.insert("VISION_DEFAULT_TIMEOUT_SECS".into(), "9999".into());
    extreme_env.insert("VISION_DEFAULT_MAX_RETRIES".into(), "100".into());
    extreme_env.insert("VISION_DEFAULT_RETRY_BACKOFF_MS".into(), "1".into()); // Below min 50ms
    extreme_env.insert("VISION_DEFAULT_COOLDOWN_SECS".into(), "999999".into());

    let clamped = VisionSystemConfig::from_lookup(|k| extreme_env.get(k).cloned());
    assert_eq!(clamped.default_timeout_secs, 120); // Clamped to MAX_TIMEOUT_SECS (120)
    assert_eq!(clamped.default_max_retries, 5); // Clamped to MAX_RETRIES (5)
    assert_eq!(clamped.default_retry_backoff_ms, 50); // Clamped to MIN_BACKOFF_MS (50)
    assert_eq!(clamped.default_cooldown_secs, 86400); // Clamped to MAX_COOLDOWN_SECS (86400)
}

#[tokio::test]
async fn test_unknown_and_unregistered_providers_handled_safely() {
    let config = VisionSystemConfig {
        enabled: true,
        priority: vec![
            "unknown_vendor_a".into(),
            "registered_mock".into(),
            "unregistered_vendor_b".into(),
        ],
        ..Default::default()
    };

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(MockVisionProvider::new(
        "registered_mock",
        "mock-v1",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    )));

    // Unknown providers should be safely skipped without panicking
    let candidates = manager.select_candidate_providers().await;
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].id(), "registered_mock");

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);
    let result = manager.extract_metadata(&image).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn test_cooldown_not_triggered_prematurely_on_successful_retry() {
    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["retried_provider".into()],
        ..Default::default()
    };

    let mut p_cfg = SingleProviderConfig::new("retried_provider", "v1");
    p_cfg.max_retries = 2;
    p_cfg.retry_backoff_ms = 10;
    p_cfg.cooldown_secs = 60;
    config.providers.insert("retried_provider".into(), p_cfg);

    let mut manager = VisionProviderManager::new(config);

    // Initial attempt fails with RateLimited (retryable), retry succeeds
    let outcomes = vec![
        Err(VisionError::RateLimited {
            provider: "retried_provider".into(),
            retry_after_secs: None,
            message: "Temporary spike".into(),
        }),
        Ok(NormalizedMetadataResult::default()),
    ];

    manager.register_provider(Arc::new(MockVisionProvider::new(
        "retried_provider",
        "v1",
        MockOutcome::Sequence(outcomes),
    )));

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);
    let result = manager.extract_metadata(&image).await;
    assert!(result.is_ok());

    // Because retry succeeded, provider must NOT be in cooldown!
    assert!(!manager.is_in_cooldown("retried_provider").await);
}

#[tokio::test]
async fn test_rate_limited_with_large_retry_after_fails_over_immediately() {
    let config = VisionSystemConfig {
        enabled: true,
        priority: vec!["heavily_throttled".into(), "backup_provider".into()],
        ..Default::default()
    };

    let mut manager = VisionProviderManager::new(config);

    // Primary has 429 with retry_after = 60 seconds (non-retryable within request)
    let throttled_mock = Arc::new(MockVisionProvider::new(
        "heavily_throttled",
        "model-t",
        MockOutcome::Failure(VisionError::RateLimited {
            provider: "heavily_throttled".into(),
            retry_after_secs: Some(60),
            message: "Quota window exhausted for 60s".into(),
        }),
    ));

    let backup_mock = Arc::new(MockVisionProvider::new(
        "backup_provider",
        "model-b",
        MockOutcome::Success(NormalizedMetadataResult::default()),
    ));

    manager.register_provider(throttled_mock.clone());
    manager.register_provider(backup_mock.clone());

    let image = VisionImageInput::new(vec![0x00], "image/png", 1);
    let res = manager.extract_metadata(&image).await;
    assert!(res.is_ok());

    // Throttled provider attempted only once (failed over immediately without sleeping)
    assert_eq!(throttled_mock.invocation_count(), 1);
    assert_eq!(backup_mock.invocation_count(), 1);

    // And throttled provider was placed in cooldown
    assert!(manager.is_in_cooldown("heavily_throttled").await);
}

#[test]
fn test_security_credentials_and_image_bytes_redacted_in_debug() {
    let mut p_cfg = SingleProviderConfig::new("secure_provider", "model-x");
    p_cfg = p_cfg.with_api_key("SUPER_SECRET_TOKEN_DO_NOT_LEAK");

    let debug_repr = format!("{:?}", p_cfg);

    // API key value must NEVER be present in Debug representation
    assert!(!debug_repr.contains("SUPER_SECRET_TOKEN_DO_NOT_LEAK"));
    assert!(debug_repr.contains("[REDACTED]"));

    let image = VisionImageInput::new(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10], "image/jpeg", 1);
    let image_debug = format!("{:?}", image);

    // Image bytes must NEVER be printed
    assert!(!image_debug.contains("[1, 2, 3"));
    assert!(image_debug.contains("bytes_len: 10"));
}
