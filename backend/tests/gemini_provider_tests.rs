//! Comprehensive automated tests for Phase 2A: Google Gemini Vision Adapter.
//!
//! Tests cover:
//! - Correct request construction (URL, headers, body, inlineData MIME and Base64)
//! - Model configuration and selection
//! - Valid JSON extraction and normalization
//! - Missing / null fields preserving uncertainty without hallucinations
//! - Malformed JSON handling
//! - Unexpected envelope shapes
//! - API 400 Bad Request error mapping
//! - API 401/403 Authentication error mapping
//! - API 429 Rate limiting vs explicit Quota exhaustion
//! - API 5xx Provider unavailable mapping
//! - Timeout handling
//! - Missing API key and disabled state behavior
//! - Debug credential masking and error message scrubbing
//! - Deterministic validation rejecting garbage/UUIDs
//! - Integration into VisionProviderManager and cascading failover

use std::sync::Arc;
use std::time::Duration;

use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use iqps_backend::vision::gemini::GeminiVisionProvider;
use iqps_backend::vision::{
    MockOutcome, MockVisionProvider, SingleProviderConfig, VisionErrorCategory, VisionImageInput,
    VisionProvider, VisionProviderManager, VisionSystemConfig,
};

/// Helper that spawns an in-process local mock HTTP server and returns its base URL.
async fn spawn_mock_server<F, Fut>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(Request) -> Fut + Send + Sync + 'static + Clone,
    Fut: std::future::Future<Output = Response> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{}", port);

    let app = Router::new().fallback(move |req: Request| {
        let h = handler.clone();
        async move { h(req).await }
    });

    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (base_url, handle)
}

#[tokio::test]
async fn test_gemini_request_construction_and_base64_payload() {
    let captured_request = Arc::new(Mutex::new(None));
    let captured_clone = captured_request.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let captured = captured_clone.clone();
        async move {
            let path = req.uri().path().to_string();
            let auth_header = req
                .headers()
                .get("x-goog-api-key")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let content_type = req
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());

            let body_bytes = to_bytes(req.into_body(), usize::MAX).await.unwrap();
            let body_json: Value = serde_json::from_slice(&body_bytes).unwrap();

            *captured.lock().await = Some((path, auth_header, content_type, body_json));

            let mock_gemini_resp = json!({
                "candidates": [
                    {
                        "content": {
                            "parts": [
                                {
                                    "text": json!({
                                        "course_code": {"value": "22CHE20", "confidence": 0.98, "evidence": "Code No.: 22CHE20"},
                                        "course_name": {"value": "Process Intensification", "confidence": 0.95, "evidence": "Process Intensification"}
                                    }).to_string()
                                }
                            ]
                        },
                        "finishReason": "STOP"
                    }
                ]
            });

            (StatusCode::OK, mock_gemini_resp.to_string()).into_response()
        }
    })
    .await;

    let mut cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash");
    cfg = cfg.with_api_key("test_secret_gemini_key_789");
    cfg = cfg.with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let sample_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]; // PNG magic header
    let image = VisionImageInput::new(sample_bytes.clone(), "image/png", 1);

    let result = provider.extract_metadata(&image).await.expect("Extraction should succeed");
    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));

    let captured = captured_request.lock().await.take().expect("Request was recorded");
    let (path, auth_header, content_type, body) = captured;

    // 1. Correct endpoint path
    assert_eq!(path, "/models/gemini-2.5-flash:generateContent");

    // 2. Secret passed in header, NOT query parameter
    assert_eq!(auth_header.as_deref(), Some("test_secret_gemini_key_789"));
    assert_eq!(content_type.as_deref(), Some("application/json"));

    // 3. Image payload in inlineData with Base64 encoding
    let contents = &body["contents"][0]["parts"];
    let inline_data = &contents[0]["inlineData"];
    assert_eq!(inline_data["mimeType"], "image/png");
    let base64_str = inline_data["data"].as_str().unwrap();
    assert_eq!(base64_str, iqps_backend::vision::gemini::encode_base64(&sample_bytes));

    // 4. Structured JSON output configured
    assert_eq!(body["generationConfig"]["responseMimeType"], "application/json");
    assert!(body["generationConfig"]["responseSchema"].is_object());
}

#[tokio::test]
async fn test_gemini_valid_json_response_parsing_and_normalization() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "22CHE20", "confidence": 0.99, "evidence": "22CHE20"},
            "course_name": {"value": "Process Intensification", "confidence": 0.97, "evidence": "Process Intensification"},
            "regulation": {"value": "[ R22 ]", "confidence": 0.99, "evidence": "[ R22 ]"},
            "branch": {"value": "CHEM, IT", "confidence": 0.95, "evidence": "B.Tech (Chemical Engg)"},
            "semester": {"value": "7", "confidence": 0.98, "evidence": "VII Sem"},
            "exam": {"value": "see", "confidence": 0.96, "evidence": "Semester End Examination"},
            "year": {"value": 2025, "confidence": 0.99, "evidence": "November 2025"},
            "academic_year": {"value": "2024-2025", "confidence": 0.90, "evidence": "AY 2024-2025"},
            "session": {"value": "FN", "confidence": 0.99, "evidence": "Forenoon"},
            "exam_set": {"value": "A", "confidence": 0.99, "evidence": "Set A"},
            "raw_text": "Sample text transcription"
        });

        let resp = json!({
            "candidates": [
                {
                    "content": {
                        "parts": [
                            { "text": payload.to_string() }
                        ]
                    },
                    "finishReason": "STOP"
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let res = provider.extract_metadata(&image).await.unwrap();

    // Verify strong normalization
    assert_eq!(res.course_code.value.as_deref(), Some("22CHE20"));
    assert!(!res.course_code.is_uncertain);

    assert_eq!(res.course_name.value.as_deref(), Some("Process Intensification"));
    assert_eq!(res.regulation.value.as_deref(), Some("R22")); // Stripped [ ]
    assert_eq!(res.branch.value.as_deref(), Some("CHEM, IT")); // Canonicalized
    assert_eq!(res.semester.value.as_deref(), Some("7"));
    assert_eq!(res.exam.value.as_deref(), Some("see"));
    assert_eq!(res.year.value, Some(2025));
    assert_eq!(res.session.value.as_deref(), Some("FN"));
    assert_eq!(res.exam_set.value.as_deref(), Some("A"));
}

#[tokio::test]
async fn test_gemini_null_and_uncertain_fields_handling() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        // Model explicitly outputs null for fields lacking visual evidence
        let payload = json!({
            "course_code": {"value": "20CSC01", "confidence": 0.95, "evidence": "20CSC01"},
            "course_name": {"value": "Data Structures", "confidence": 0.94, "evidence": "Data Structures"},
            "regulation": {"value": null, "confidence": null, "evidence": null},
            "branch": null,
            "semester": null,
            "year": null
        });

        let resp = json!({
            "candidates": [
                {
                    "content": {
                        "parts": [
                            { "text": payload.to_string() }
                        ]
                    },
                    "finishReason": "STOP"
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let res = provider.extract_metadata(&image).await.unwrap();

    assert_eq!(res.course_code.value.as_deref(), Some("20CSC01"));
    assert!(!res.course_code.is_uncertain);

    // Missing fields remain explicitly uncertain with None values
    assert_eq!(res.regulation.value, None);
    assert!(res.regulation.is_uncertain);

    assert_eq!(res.branch.value, None);
    assert!(res.branch.is_uncertain);

    assert_eq!(res.year.value, None);
    assert!(res.year.is_uncertain);
}

#[tokio::test]
async fn test_gemini_malformed_json_response() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({
            "candidates": [
                {
                    "content": {
                        "parts": [
                            { "text": "{\"course_code\": BROKEN_SYNTAX..." }
                        ]
                    },
                    "finishReason": "STOP"
                }
            ]
        });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::InvalidResponse);
}

#[tokio::test]
async fn test_gemini_unexpected_envelope_or_empty_candidates() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({ "candidates": [] });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ExtractionFailed);
}

#[tokio::test]
async fn test_gemini_blocked_or_safety_finish_reason() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({
            "candidates": [
                {
                    "finishReason": "SAFETY"
                }
            ]
        });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ExtractionFailed);
}

#[tokio::test]
async fn test_gemini_http_400_invalid_argument() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": 400,
                "message": "Invalid model name specified",
                "status": "INVALID_ARGUMENT"
            }
        });
        (StatusCode::BAD_REQUEST, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "invalid-model")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ConfigurationError);
    assert!(!err.is_retryable());
}

#[tokio::test]
async fn test_gemini_http_401_403_authentication_error() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": 403,
                "message": "API key not valid. Please pass a valid API key.",
                "status": "PERMISSION_DENIED",
                "details": [{ "reason": "API_KEY_INVALID" }]
            }
        });
        (StatusCode::FORBIDDEN, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("invalid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::AuthenticationError);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_gemini_http_429_rate_limited() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": 429,
                "message": "Too many requests. Please slow down.",
                "status": "RESOURCE_EXHAUSTED"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::RateLimited);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn test_gemini_http_429_quota_exhausted() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": 429,
                "message": "You have exceeded your current quota. Check your plan and billing.",
                "status": "RESOURCE_EXHAUSTED"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::QuotaExhausted);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_gemini_http_5xx_provider_unavailable() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        (StatusCode::SERVICE_UNAVAILABLE, "Upstream overloaded").into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ProviderUnavailable);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn test_gemini_timeout_handling() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        (StatusCode::OK, "{}").into_response()
    })
    .await;

    let mut cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    cfg.timeout_secs = 1; // 1 second timeout

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(50)) // 50ms client timeout
        .build()
        .unwrap();

    let provider = GeminiVisionProvider::new(cfg).with_client(client);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::Timeout);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn test_gemini_missing_api_key_and_disabled_state() {
    // Missing API key
    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash");
    let provider = GeminiVisionProvider::new(cfg);

    assert!(!provider.is_enabled());
    assert!(!provider.is_available().await);

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err.category(), VisionErrorCategory::ConfigurationError);

    // Explicitly disabled
    let mut cfg_disabled = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("some_key");
    cfg_disabled.enabled = false;
    let provider_disabled = GeminiVisionProvider::new(cfg_disabled);
    assert!(!provider_disabled.is_enabled());
}

#[tokio::test]
async fn test_gemini_credential_masking_in_debug_and_error() {
    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("AIzaSyB31289471928471928471928471928471");
    let provider = GeminiVisionProvider::new(cfg);

    let debug_str = format!("{:?}", provider);
    assert!(!debug_str.contains("AIzaSyB31289471928471928471928471928471"));
    assert!(debug_str.contains("has_api_key: true"));

    let raw_err = "Error calling endpoint with key AIzaSyB31289471928471928471928471928471: access denied";
    let vision_err = provider.parse_error_response(StatusCode::FORBIDDEN, raw_err);
    let err_display = format!("{}", vision_err);
    assert!(!err_display.contains("AIzaSyB31289471928471928471928471928471"));
    assert!(err_display.contains("[REDACTED]"));
}

#[tokio::test]
async fn test_gemini_deterministic_validation_rejects_garbage() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "fd9829f5-2b1e-4400-8585-29fe40e39938", "confidence": 0.8}, // UUID course code!
            "course_name": {"value": "CHAITANYA BHARATHI INSTITUTE OF TECHNOLOGY", "confidence": 0.9}, // College header!
            "regulation": {"value": "INVALID_REG_999", "confidence": 0.5},
            "semester": {"value": "15", "confidence": 0.9}, // Invalid sem
            "exam": {"value": "unrecognized_exam", "confidence": 0.9},
            "year": {"value": 1850, "confidence": 0.9} // Invalid year
        });

        let resp = json!({
            "candidates": [
                {
                    "content": {
                        "parts": [
                            { "text": payload.to_string() }
                        ]
                    },
                    "finishReason": "STOP"
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let res = provider.extract_metadata(&image).await.unwrap();

    // All garbage values must be rejected deterministically and marked uncertain
    assert_eq!(res.course_code.value, None);
    assert!(res.course_code.is_uncertain);

    assert_eq!(res.course_name.value, None);
    assert!(res.course_name.is_uncertain);

    assert_eq!(res.regulation.value, None);
    assert!(res.regulation.is_uncertain);

    assert_eq!(res.semester.value, None);
    assert!(res.semester.is_uncertain);

    assert_eq!(res.exam.value, None);
    assert!(res.exam.is_uncertain);

    assert_eq!(res.year.value, None);
    assert!(res.year.is_uncertain);
}

#[tokio::test]
async fn test_gemini_integration_with_vision_provider_manager_and_failover() {
    // Gemini mock server fails with QuotaExhausted
    let (gemini_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": 429,
                "message": "Resource exhausted. Quota exceeded.",
                "status": "RESOURCE_EXHAUSTED"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["gemini".into(), "backup_mock".into()],
        ..Default::default()
    };

    let gemini_cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("gemini_key_123")
        .with_base_url(gemini_url);
    config.providers.insert("gemini".into(), gemini_cfg.clone());

    let mut manager = VisionProviderManager::new(config);

    // Register real Gemini adapter targeting our mock server
    manager.register_provider(Arc::new(GeminiVisionProvider::new(gemini_cfg)));

    // Register backup mock provider that succeeds
    let mut backup_result = iqps_backend::vision::NormalizedMetadataResult::default();
    backup_result.course_code = iqps_backend::vision::ExtractedField::with_value("22CHE20".into());
    let backup_mock = Arc::new(MockVisionProvider::new(
        "backup_mock",
        "mock-backup",
        MockOutcome::Success(backup_result),
    ));
    manager.register_provider(backup_mock.clone());

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);

    // Call extract_metadata: Gemini fails with QuotaExhausted, failover kicks in, backup succeeds!
    let result = manager.extract_metadata(&image).await.expect("Failover to backup should succeed");

    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "backup_mock");
    assert_eq!(backup_mock.invocation_count(), 1);

    // And verify Gemini was placed into cooldown
    assert!(manager.is_in_cooldown("gemini").await);
}

#[tokio::test]
async fn test_gemini_auto_upgrades_on_retired_model_or_503() {
    // Mock server returns 503 for gemini-3.8-flash (high demand), but succeeds on gemini-3.5-flash-lite!
    let (base_url, _server) = spawn_mock_server(|req: Request| async move {
        let uri = req.uri().to_string();
        if uri.contains("gemini-3.8-flash") {
            let err_resp = json!({
                "error": {
                    "code": 503,
                    "message": "This model is currently experiencing high demand. Spikes in demand are usually temporary. Please try again later.",
                    "status": "UNAVAILABLE"
                }
            });
            (StatusCode::SERVICE_UNAVAILABLE, err_resp.to_string()).into_response()
        } else if uri.contains("gemini-3.5-flash-lite") {
            let success_payload = json!({
                "candidates": [{
                    "content": {
                        "parts": [{
                            "text": json!({
                                "course_code": { "value": "22CSC01", "confidence": 0.95, "evidence": "22CSC01" },
                                "course_name": { "value": "Data Structures", "confidence": 0.9, "evidence": "Data Structures" },
                                "regulation": { "value": "R22", "confidence": 0.9, "evidence": "R22" },
                                "year": { "value": 2024, "confidence": 0.9, "evidence": "2024" },
                                "exam": { "value": "mid1", "confidence": 0.9, "evidence": "Mid 1" },
                                "semester": { "value": "3", "confidence": 0.9, "evidence": "Sem III" }
                            }).to_string()
                        }]
                    },
                    "finishReason": "STOP"
                }]
            });
            (StatusCode::OK, success_payload.to_string()).into_response()
        } else {
            (StatusCode::BAD_REQUEST, "Unexpected model URI").into_response()
        }
    })
    .await;

    // Configured with gemini-3.8-flash
    let cfg = SingleProviderConfig::new("gemini", "gemini-3.8-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    let provider = GeminiVisionProvider::new(cfg);

    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);
    let result = provider.extract_metadata(&image).await.expect("Auto-fallback should succeed with gemini-3.5-flash-lite");

    assert_eq!(result.course_code.value.as_deref(), Some("22CSC01"));
    assert_eq!(result.course_name.value.as_deref(), Some("Data Structures"));
    assert_eq!(result.regulation.value.as_deref(), Some("R22"));
    assert_eq!(
        result.provider_metadata.as_ref().map(|m| m.model_name.as_str()),
        Some("gemini-3.5-flash-lite")
    );
}

#[tokio::test]
async fn test_gemini_normalizes_inline_semester_and_exam_variants_and_confidence_threshold() {
    let payload = iqps_backend::vision::gemini::GeminiMetadataPayload {
        course_code: Some(iqps_backend::vision::gemini::GeminiFieldPayload {
            value: Some("22BTE12".into()),
            confidence: Some(0.97),
            evidence: Some("Code No.: 22BTE12".into()),
        }),
        course_name: Some(iqps_backend::vision::gemini::GeminiFieldPayload {
            value: Some("Biosimilar Technology".into()),
            confidence: Some(0.95),
            evidence: Some("Centered title".into()),
        }),
        regulation: Some(iqps_backend::vision::gemini::GeminiFieldPayload {
            value: Some("R22".into()),
            confidence: Some(0.55), // Below CONFIDENCE_UNCERTAIN_THRESHOLD (0.70) -> uncertain!
            evidence: Some("Faint corner smudge".into()),
        }),
        semester: Some(iqps_backend::vision::gemini::GeminiFieldPayload {
            value: Some("B.Tech. (Biotech) VII Sem".into()),
            confidence: Some(0.94),
            evidence: Some("Degree line: B.Tech. (Biotech) VII Sem".into()),
        }),
        exam: Some(iqps_backend::vision::gemini::GeminiFieldPayload {
            value: Some("Semester End Examination".into()),
            confidence: Some(0.92),
            evidence: Some("(Main) Examination".into()),
        }),
        year: Some(iqps_backend::vision::gemini::GeminiFieldPayload {
            value: Some(2025),
            confidence: Some(0.98),
            evidence: Some("November 2025".into()),
        }),
        ..Default::default()
    };

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash").with_api_key("valid_key");
    let provider = GeminiVisionProvider::new(cfg);
    let normalized = provider.normalize_payload(payload);

    assert_eq!(normalized.course_code.value.as_deref(), Some("22BTE12"));
    assert!(!normalized.course_code.is_uncertain);

    // Low-confidence value is preserved as candidate but explicitly flagged uncertain
    assert_eq!(normalized.regulation.value.as_deref(), Some("R22"));
    assert!(normalized.regulation.is_uncertain);

    // Inline CBIT degree-line semester format ("B.Tech. (Biotech) VII Sem") and "Semester End Examination" normalize cleanly
    assert_eq!(normalized.semester.value.as_deref(), Some("7"));
    assert!(!normalized.semester.is_uncertain);

    assert_eq!(normalized.exam.value.as_deref(), Some("see"));
    assert!(!normalized.exam.is_uncertain);

    assert_eq!(normalized.year.value, Some(2025));
    assert!(!normalized.year.is_uncertain);
}

#[tokio::test]
async fn test_gemini_targeted_second_pass_recovery_recovers_missing_semester_without_overwriting_pass1() {
    let request_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count_clone = request_count.clone();

    let (base_url, _server) = spawn_mock_server(move |_req: Request| {
        let idx = count_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        async move {
            let text_payload = if idx == 0 {
                // Pass 1: extracts code, title, confident regulation R22, year, exam; misses semester!
                json!({
                    "course_code": {"value": "22BTE12", "confidence": 0.98, "evidence": "Code No.: 22BTE12"},
                    "course_name": {"value": "Biosimilar Technology", "confidence": 0.97, "evidence": "Biosimilar Technology"},
                    "regulation": {"value": "R22", "confidence": 0.96, "evidence": "Top-left box: R22"},
                    "branch": {"value": "BIOTECH", "confidence": 0.95, "evidence": "B.Tech. (Biotech)"},
                    "semester": {"value": null, "confidence": 0.2, "evidence": null},
                    "exam": {"value": "see", "confidence": 0.95, "evidence": "(Main) Examination"},
                    "year": {"value": 2025, "confidence": 0.98, "evidence": "November 2025"}
                })
            } else {
                // Pass 2: recovers missing semester = 7, even if trying to alter high-conf regulation to R20
                json!({
                    "regulation": {"value": "R20", "confidence": 0.80, "evidence": "Attempted overwrite"},
                    "semester": {"value": "VII Sem", "confidence": 0.93, "evidence": "Degree line: B.Tech. (Biotech) VII Sem"}
                })
            };

            let resp = json!({
                "candidates": [{
                    "content": { "parts": [{ "text": text_payload.to_string() }] },
                    "finishReason": "STOP"
                }]
            });
            (StatusCode::OK, resp.to_string()).into_response()
        }
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash-lite")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    let provider = GeminiVisionProvider::new(cfg);

    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);
    let res = provider.extract_metadata(&image).await.expect("Pass 2 recovery should succeed");

    assert_eq!(request_count.load(std::sync::atomic::Ordering::SeqCst), 2);
    // High-confidence Pass 1 regulation R22 MUST NOT be overwritten
    assert_eq!(res.regulation.value.as_deref(), Some("R22"));
    // Missing semester recovered cleanly in Pass 2
    assert_eq!(res.semester.value.as_deref(), Some("7"));
    assert!(!res.semester.is_uncertain);
    assert_eq!(res.provider_metadata.as_ref().map(|m| m.attempts), Some(2));
}

#[tokio::test]
async fn test_gemini_complete_pass1_skips_second_pass() {
    let request_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count_clone = request_count.clone();

    let (base_url, _server) = spawn_mock_server(move |_req: Request| {
        count_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        async move {
            let text_payload = json!({
                "course_code": {"value": "22CHE20", "confidence": 0.99, "evidence": "22CHE20"},
                "course_name": {"value": "Process Intensification", "confidence": 0.98, "evidence": "Process Intensification"},
                "regulation": {"value": "R22", "confidence": 0.99, "evidence": "[ R22 ]"},
                "branch": {"value": "CHEM", "confidence": 0.96, "evidence": "B.Tech. (Chem)"},
                "semester": {"value": "7", "confidence": 0.98, "evidence": "VII Sem"},
                "exam": {"value": "see", "confidence": 0.97, "evidence": "(Main) Examination"},
                "year": {"value": 2025, "confidence": 0.99, "evidence": "November 2025"}
            });
            let resp = json!({
                "candidates": [{
                    "content": { "parts": [{ "text": text_payload.to_string() }] },
                    "finishReason": "STOP"
                }]
            });
            (StatusCode::OK, resp.to_string()).into_response()
        }
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash-lite")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    let provider = GeminiVisionProvider::new(cfg);

    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);
    let res = provider.extract_metadata(&image).await.expect("Pass 1 complete");

    assert_eq!(request_count.load(std::sync::atomic::Ordering::SeqCst), 1, "Complete Pass 1 must NOT trigger unnecessary second pass");
    assert_eq!(res.provider_metadata.as_ref().map(|m| m.attempts), Some(1));
}

fn complete_mock_gemini_response(code: &str, name: &str) -> Response {
    let text_payload = json!({
        "course_code": {"value": code, "confidence": 0.98, "evidence": code},
        "course_name": {"value": name, "confidence": 0.97, "evidence": name},
        "regulation": {"value": "R22", "confidence": 0.96, "evidence": "[R22]"},
        "branch": {"value": "CSE", "confidence": 0.95, "evidence": "B.E. (CSE)"},
        "semester": {"value": "5", "confidence": 0.96, "evidence": "V Sem"},
        "exam": {"value": "see", "confidence": 0.96, "evidence": "(Main) Examination"},
        "year": {"value": 2025, "confidence": 0.98, "evidence": "November 2025"}
    });
    let resp = json!({
        "candidates": [{
            "content": { "parts": [{ "text": text_payload.to_string() }] },
            "finishReason": "STOP"
        }]
    });
    (StatusCode::OK, resp.to_string()).into_response()
}

#[tokio::test]
async fn test_gemini_preferred_model_persistence_and_switch_on_failure() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let phase = Arc::new(AtomicUsize::new(1));

    let hits_clone = hits.clone();
    let phase_clone = phase.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let uri = req.uri().path().to_string();
        let hits_clone = hits_clone.clone();
        let phase_now = phase_clone.load(Ordering::SeqCst);
        async move {
            hits_clone.lock().await.push(uri.clone());

            if phase_now == 1 {
                // Phase 1 & 2: gemini-3.5-flash fails 503, gemini-3.5-flash-lite succeeds
                if uri.contains("gemini-3.5-flash-lite") {
                    complete_mock_gemini_response("22CSC01", "Data Structures")
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, "Overloaded").into_response()
                }
            } else {
                // Phase 3: gemini-3.5-flash-lite starts failing too; fallback should skip
                // still-cooled-down gemini-3.5-flash and switch to gemini-flash-lite-latest!
                if uri.contains("gemini-flash-lite-latest") {
                    complete_mock_gemini_response("22CSC02", "Operating Systems")
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, "Now overloaded").into_response()
                }
            }
        }
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);

    // Upload 1: probes gemini-3.5-flash (503 -> cooldown), falls back to gemini-3.5-flash-lite (200)
    let r1 = provider.extract_metadata(&image).await.expect("Upload 1 succeeds on fallback");
    assert_eq!(r1.provider_metadata.as_ref().map(|m| m.model_name.as_str()), Some("gemini-3.5-flash-lite"));
    assert_eq!(provider.preferred_model().as_deref(), Some("gemini-3.5-flash-lite"));

    // Upload 2: reuses preferred model gemini-3.5-flash-lite directly (zero probe to gemini-3.5-flash)
    let r2 = provider.extract_metadata(&image).await.expect("Upload 2 reuses preferred model");
    assert_eq!(r2.provider_metadata.as_ref().map(|m| m.model_name.as_str()), Some("gemini-3.5-flash-lite"));

    // Switch server behavior for Upload 3
    phase.store(2, Ordering::SeqCst);
    let r3 = provider.extract_metadata(&image).await.expect("Upload 3 switches to gemini-flash-lite-latest");
    assert_eq!(r3.provider_metadata.as_ref().map(|m| m.model_name.as_str()), Some("gemini-flash-lite-latest"));
    assert_eq!(provider.preferred_model().as_deref(), Some("gemini-flash-lite-latest"));

    let recorded = hits.lock().await.clone();
    assert_eq!(
        recorded,
        vec![
            "/models/gemini-3.5-flash:generateContent",
            "/models/gemini-3.5-flash-lite:generateContent",
            "/models/gemini-3.5-flash-lite:generateContent",
            "/models/gemini-3.5-flash-lite:generateContent",
            "/models/gemini-flash-lite-latest:generateContent",
        ],
        "Must learn preferred model and avoid retrying cooled-down gemini-3.5-flash"
    );
}

#[tokio::test]
async fn test_gemini_differentiated_cooldowns_retry_after_404_and_reset_on_success() {
    use iqps_backend::vision::gemini::{GeminiCooldownPolicy, ModelFailureKind};
    use std::sync::atomic::{AtomicBool, Ordering};

    let allow_flash = Arc::new(AtomicBool::new(false));
    let allow_flash_clone = allow_flash.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let uri = req.uri().path().to_string();
        let allow = allow_flash_clone.load(Ordering::SeqCst);
        async move {
            if uri.contains("gemini-3.8-flash") {
                // Simulate 429 with explicit Retry-After header
                return axum::response::Response::builder()
                    .status(StatusCode::TOO_MANY_REQUESTS)
                    .header("Retry-After", "2")
                    .body(axum::body::Body::from(
                        json!({"error": {"code": 429, "message": "Slow down", "status": "RESOURCE_EXHAUSTED"}}).to_string(),
                    ))
                    .unwrap();
            }
            if uri.contains("gemini-3.5-flash-lite") {
                return (
                    StatusCode::NOT_FOUND,
                    json!({"error": {"code": 404, "message": "Model not found"}}).to_string(),
                )
                    .into_response();
            }
            if uri.contains("gemini-3.5-flash") && !allow {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({"error": {"code": 503, "message": "Temporary unavailable"}}).to_string(),
                )
                    .into_response();
            }
            complete_mock_gemini_response("22CHE20", "Process Intensification")
        }
    })
    .await;

    let policy = GeminiCooldownPolicy {
        timeout_base: Duration::from_millis(80),
        timeout_max: Duration::from_millis(200),
        rate_limit_default: Duration::from_millis(100),
        rate_limit_max: Duration::from_secs(10),
        unavailable_base: Duration::from_millis(120),
        unavailable_max: Duration::from_millis(400),
        invalid_model: Duration::from_secs(600),
    };

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.8-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GeminiVisionProvider::new(cfg).with_cooldown_policy(policy);
    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);

    let res = provider.extract_metadata(&image).await.expect("Falls back to gemini-flash-lite-latest");
    assert_eq!(res.provider_metadata.as_ref().map(|m| m.model_name.as_str()), Some("gemini-flash-lite-latest"));

    let rl_health = provider.model_health("gemini-3.8-flash").expect("3.8 health recorded");
    assert_eq!(rl_health.last_failure_kind, Some(ModelFailureKind::RateLimited));
    assert!(rl_health.cooldown_until.is_some());

    let not_found_health = provider.model_health("gemini-3.5-flash-lite").expect("3.5-flash-lite health recorded");
    assert_eq!(not_found_health.last_failure_kind, Some(ModelFailureKind::InvalidOrRetiredModel));
    // 404 cooldown (600s) is dramatically longer than transient 503 cooldown (120ms)
    let unavail_health = provider.model_health("gemini-3.5-flash").expect("3.5-flash health recorded");
    assert_eq!(unavail_health.last_failure_kind, Some(ModelFailureKind::ServiceUnavailable));
    assert!(
        not_found_health.cooldown_until.unwrap() > unavail_health.cooldown_until.unwrap() + Duration::from_secs(300)
    );

    // Wait for gemini-3.5-flash's short 120ms cooldown to expire, then verify it recovers and resets failure counters
    tokio::time::sleep(Duration::from_millis(160)).await;
    allow_flash.store(true, Ordering::SeqCst);

    let candidates = provider.select_ordered_candidates(std::time::Instant::now());
    assert!(candidates.contains(&"gemini-3.5-flash".to_string()));
    assert!(!candidates.contains(&"gemini-3.5-flash-lite".to_string()), "404 model must remain skipped");
    assert!(!candidates.contains(&"gemini-3.8-flash".to_string()), "Retry-After 2s model must remain skipped");
}

#[tokio::test]
async fn test_gemini_cooldown_never_permanently_blocks_all_models() {
    use iqps_backend::vision::gemini::GeminiCooldownPolicy;
    use std::sync::atomic::{AtomicBool, Ordering};

    let healthy = Arc::new(AtomicBool::new(false));
    let healthy_clone = healthy.clone();

    let (base_url, _server) = spawn_mock_server(move |_req: Request| {
        let is_ok = healthy_clone.load(Ordering::SeqCst);
        async move {
            if is_ok {
                complete_mock_gemini_response("22BTE12", "Biosimilar Technology")
            } else {
                (StatusCode::SERVICE_UNAVAILABLE, "All down").into_response()
            }
        }
    })
    .await;

    let policy = GeminiCooldownPolicy {
        unavailable_base: Duration::from_secs(30),
        unavailable_max: Duration::from_secs(120),
        ..Default::default()
    };

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    let provider = GeminiVisionProvider::new(cfg).with_cooldown_policy(policy);
    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);

    // Round 1: every eligible candidate fails and enters 30s active cooldown
    let err = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err.category(), VisionErrorCategory::ProviderUnavailable);

    // Round 2: even while ALL models are still inside their 30s cooldown, emergency recovery keeps trying
    healthy.store(true, Ordering::SeqCst);
    let res = provider.extract_metadata(&image).await.expect("Emergency recovery succeeds once upstream recovers");
    let winning_model = res.provider_metadata.as_ref().unwrap().model_name.clone();
    let health = provider.model_health(&winning_model).unwrap();
    assert_eq!(health.consecutive_failures, 0);
    assert!(health.cooldown_until.is_none());
}

#[tokio::test]
async fn test_gemini_concurrent_cold_start_coalesces_failed_probe_and_warm_runs_parallel() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let flash_hits = Arc::new(AtomicUsize::new(0));
    let lite_hits = Arc::new(AtomicUsize::new(0));
    let delay_lite = Arc::new(AtomicUsize::new(5));

    let flash_clone = flash_hits.clone();
    let lite_clone = lite_hits.clone();
    let delay_lite_clone = delay_lite.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let uri = req.uri().path().to_string();
        let flash_clone = flash_clone.clone();
        let lite_clone = lite_clone.clone();
        let lite_delay = delay_lite_clone.load(Ordering::SeqCst) as u64;
        async move {
            if uri.contains("gemini-3.5-flash-lite") {
                lite_clone.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(lite_delay)).await;
                complete_mock_gemini_response("22CHE20", "Process Intensification")
            } else {
                flash_clone.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(80)).await;
                (StatusCode::SERVICE_UNAVAILABLE, "Slow overload").into_response()
            }
        }
    })
    .await;

    let cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    let provider = Arc::new(GeminiVisionProvider::new(cfg));
    let image = Arc::new(VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1));

    // Cold start: fire 5 concurrent uploads simultaneously
    let mut handles = Vec::new();
    for _ in 0..5 {
        let p = provider.clone();
        let img = image.clone();
        handles.push(tokio::spawn(async move { p.extract_metadata(&img).await }));
    }

    for h in handles {
        let res = h.await.unwrap().expect("Concurrent cold-start upload succeeds");
        assert_eq!(res.provider_metadata.unwrap().model_name, "gemini-3.5-flash-lite");
    }

    // Only ONE failed probe to gemini-3.5-flash must occur across all 5 concurrent uploads!
    assert_eq!(flash_hits.load(Ordering::SeqCst), 1);
    assert_eq!(lite_hits.load(Ordering::SeqCst), 5);
    assert_eq!(provider.preferred_model().as_deref(), Some("gemini-3.5-flash-lite"));

    // Warm start: verify preferred-model requests run in true parallel (no global serialization)
    delay_lite.store(120, Ordering::SeqCst);
    let warm_start = std::time::Instant::now();
    let mut warm_handles = Vec::new();
    for _ in 0..5 {
        let p = provider.clone();
        let img = image.clone();
        warm_handles.push(tokio::spawn(async move { p.extract_metadata(&img).await }));
    }
    for h in warm_handles {
        h.await.unwrap().expect("Concurrent warm upload succeeds");
    }
    let elapsed = warm_start.elapsed();
    // 5 * 120ms sequential would be >= 600ms; parallel finishes well under 400ms
    assert!(
        elapsed < Duration::from_millis(400),
        "Warm requests on preferred model must execute in parallel, took {:?}",
        elapsed
    );
    assert_eq!(flash_hits.load(Ordering::SeqCst), 1, "Failed model still untouched");
}

#[tokio::test]
async fn test_gemini_zero_cost_policy_enforced_on_candidate_selection_and_preference() {
    let seen_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen_paths.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let path = req.uri().path().to_string();
        let seen_clone = seen_clone.clone();
        async move {
            seen_clone.lock().await.push(path);
            complete_mock_gemini_response("22CSC05", "Compiler Design")
        }
    })
    .await;

    // 1. Direct provider with paid model configured in zero-cost mode must NEVER call paid model
    let cfg = SingleProviderConfig::new("gemini", "gemini-2.5-pro")
        .with_api_key("valid_key")
        .with_base_url(base_url.clone());
    let provider = GeminiVisionProvider::new(cfg).with_zero_cost_only(true);
    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);

    let res = provider.extract_metadata(&image).await.expect("Should skip paid model and use free candidate");
    let used_model = res.provider_metadata.unwrap().model_name;
    assert_ne!(used_model, "gemini-2.5-pro");
    assert!(iqps_backend::vision::policy::is_model_zero_cost_allowed("gemini", &used_model));

    let paths = seen_paths.lock().await.clone();
    assert!(!paths.iter().any(|p| p.contains("gemini-2.5-pro")));

    // 2. Manager with zero_cost_only=true refuses to register paid Gemini configuration altogether
    let mut sys_cfg = VisionSystemConfig::zero_cost_default();
    sys_cfg.enabled = true;
    sys_cfg.priority = vec!["gemini".into()];
    sys_cfg.providers.insert(
        "gemini".into(),
        SingleProviderConfig::new("gemini", "gemini-2.5-pro")
            .with_api_key("valid_key")
            .with_base_url(base_url),
    );
    let manager = VisionProviderManager::from_config(sys_cfg);
    assert!(manager.select_candidate_providers().await.is_empty());
}
