//! Comprehensive automated tests for Phase 2B: Z.AI / Zhipu GLM Vision Adapter.
//!
//! Tests cover:
//! - Correct request construction (URL `/chat/completions`, `Bearer` auth, OpenAI-compatible data URL payload)
//! - Model configuration and selection (`glm-4v-plus`)
//! - Valid JSON extraction and normalization
//! - Missing / null fields preserving uncertainty without hallucinations
//! - Malformed JSON in content handling
//! - Unexpected envelope shapes and empty choices
//! - Z.AI specific error codes (1001-1004 auth, 1302 rate limit, 1113/1310 quota, 1210 bad request, 1305 overload)
//! - HTTP 5xx Provider unavailable mapping
//! - Timeout handling
//! - Missing API key and disabled state behavior
//! - Debug credential masking and error message scrubbing
//! - Deterministic validation rejecting garbage/UUIDs
//! - Integration into VisionProviderManager and cascading failover with Gemini
//! - Automatic registration via `VisionProviderManager::from_config`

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
use iqps_backend::vision::glm::GlmVisionProvider;
use iqps_backend::vision::{
    SingleProviderConfig, VisionErrorCategory, VisionImageInput, VisionProvider,
    VisionProviderManager, VisionSystemConfig,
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
async fn test_glm_request_construction_and_data_url_payload() {
    let captured_request = Arc::new(Mutex::new(None));
    let captured_clone = captured_request.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let captured = captured_clone.clone();
        async move {
            let path = req.uri().path().to_string();
            let auth_header = req
                .headers()
                .get("authorization")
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

            let mock_glm_resp = json!({
                "id": "chatcmpl-test-glm-12345",
                "object": "chat.completion",
                "created": 1700000000,
                "model": "glm-4v-plus",
                "choices": [
                    {
                        "index": 0,
                        "finish_reason": "stop",
                        "message": {
                            "role": "assistant",
                            "content": json!({
                                "course_code": {"value": "22CHE20", "confidence": 0.98, "evidence": "Code No.: 22CHE20"},
                                "course_name": {"value": "Process Intensification", "confidence": 0.95, "evidence": "Process Intensification"}
                            }).to_string()
                        }
                    }
                ]
            });

            (StatusCode::OK, mock_glm_resp.to_string()).into_response()
        }
    })
    .await;

    let mut cfg = SingleProviderConfig::new("glm", "glm-4v-plus");
    cfg = cfg.with_api_key("test_secret_glm_key_456");
    cfg = cfg.with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let sample_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]; // PNG magic header
    let image = VisionImageInput::new(sample_bytes.clone(), "image/png", 1);

    let result = provider.extract_metadata(&image).await.expect("GLM extraction should succeed");
    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));

    let captured = captured_request.lock().await.take().expect("Request was recorded");
    let (path, auth_header, content_type, body) = captured;

    // 1. Correct endpoint path
    assert_eq!(path, "/chat/completions");

    // 2. Secret passed in Authorization: Bearer header
    assert_eq!(auth_header.as_deref(), Some("Bearer test_secret_glm_key_456"));
    assert_eq!(content_type.as_deref(), Some("application/json"));

    // 3. Payload model matches
    assert_eq!(body["model"], "glm-4v-plus");

    // 4. OpenAI-compatible multimodal message with data URL
    let messages = body["messages"].as_array().expect("Messages is array");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");

    let user_content = messages[0]["content"].as_array().expect("User content is array");
    assert_eq!(user_content.len(), 2);

    let image_part = &user_content[0];
    assert_eq!(image_part["type"], "image_url");
    let url_str = image_part["image_url"]["url"].as_str().unwrap();
    assert!(url_str.starts_with("data:image/png;base64,"));
    assert_eq!(url_str, image.as_data_url());

    assert_eq!(user_content[1]["type"], "text");
    assert_eq!(
        user_content[1]["text"],
        iqps_backend::vision::glm::GLM_EXTRACTION_PROMPT
    );
}

#[tokio::test]
async fn test_glm_valid_json_response_parsing_and_normalization() {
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
            "raw_text": "Sample text transcription from GLM"
        });

        let resp = json!({
            "id": "chatcmpl-test-glm-999",
            "choices": [
                {
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "content": format!("```json\n{}\n```", payload)
                    }
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let res = provider.extract_metadata(&image).await.unwrap();

    // Verify strong normalization and Markdown codefence stripping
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
async fn test_glm_null_and_uncertain_fields_handling() {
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
            "choices": [
                {
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "content": payload.to_string()
                    }
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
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
async fn test_glm_malformed_json_response() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({
            "choices": [
                {
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "content": "I could not extract the metadata because of: { invalid syntax ..."
                    }
                }
            ]
        });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::InvalidResponse);
}

#[tokio::test]
async fn test_glm_unexpected_envelope_or_empty_choices() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({ "choices": [] });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ExtractionFailed);
}

#[tokio::test]
async fn test_glm_http_400_invalid_argument() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1210",
                "message": "Invalid model parameter specified"
            }
        });
        (StatusCode::BAD_REQUEST, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "invalid-model")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ConfigurationError);
    assert!(!err.is_retryable());
}

#[tokio::test]
async fn test_glm_auth_error_codes_1001_to_1004() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1002",
                "message": "Authentication failed: token signature is invalid"
            }
        });
        (StatusCode::UNAUTHORIZED, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("invalid_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::AuthenticationError);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_glm_rate_limited_code_1302() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1302",
                "message": "并发数过高或接口调用频率超限 (rate limit exceeded)"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::RateLimited);
    assert!(err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_glm_quota_exhausted_codes_1113_and_1310() {
    // Test code 1113 (account arrears / debt)
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1113",
                "message": "账户欠费，请充值后重试 (account in arrears)"
            }
        });
        (StatusCode::FORBIDDEN, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::QuotaExhausted);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());

    // Test code 1310 (quota upper limit reached)
    let (base_url2, _server2) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1310",
                "message": "接口调用次数已达到今日上限 (daily quota limit reached)"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let cfg2 = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_key")
        .with_base_url(base_url2);

    let provider2 = GlmVisionProvider::new(cfg2);
    let err2 = provider2.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err2.category(), VisionErrorCategory::QuotaExhausted);
    assert!(!err2.is_retryable());
    assert!(err2.should_trigger_cooldown());
}

#[tokio::test]
async fn test_glm_server_overloaded_code_1305_and_5xx() {
    // Test code 1305 (engine overloaded)
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1305",
                "message": "引擎处理负载过高，请稍后重试"
            }
        });
        (StatusCode::SERVICE_UNAVAILABLE, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ProviderUnavailable);
    assert!(err.is_retryable());

    // Test raw 502 Bad Gateway
    let (base_url502, _server502) = spawn_mock_server(|_req: Request| async move {
        (StatusCode::BAD_GATEWAY, "Bad Gateway from CDN").into_response()
    })
    .await;

    let cfg502 = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_key")
        .with_base_url(base_url502);

    let provider502 = GlmVisionProvider::new(cfg502);
    let err502 = provider502.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err502.category(), VisionErrorCategory::ProviderUnavailable);
    assert!(err502.is_retryable());
}

#[tokio::test]
async fn test_glm_timeout_handling() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        (StatusCode::OK, "{}").into_response()
    })
    .await;

    let mut cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    cfg.timeout_secs = 1;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();

    let provider = GlmVisionProvider::new(cfg).with_client(client);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::Timeout);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn test_glm_missing_api_key_and_disabled_state() {
    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus");
    let provider = GlmVisionProvider::new(cfg);

    assert!(!provider.is_enabled());
    assert!(!provider.is_available().await);

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err.category(), VisionErrorCategory::ConfigurationError);

    let mut cfg_disabled = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("some_glm_key");
    cfg_disabled.enabled = false;
    let provider_disabled = GlmVisionProvider::new(cfg_disabled);
    assert!(!provider_disabled.is_enabled());
}

#[tokio::test]
async fn test_glm_credential_masking_in_debug_and_error() {
    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("z_ai_secret_token_abcdef1234567890");
    let provider = GlmVisionProvider::new(cfg);

    let debug_str = format!("{:?}", provider);
    assert!(!debug_str.contains("z_ai_secret_token_abcdef1234567890"));
    assert!(debug_str.contains("has_api_key: true"));

    let raw_err = "Error calling endpoint with Authorization: Bearer z_ai_secret_token_abcdef1234567890: access denied";
    let vision_err = provider.parse_error_response(StatusCode::FORBIDDEN, raw_err);
    let err_display = format!("{}", vision_err);
    assert!(!err_display.contains("z_ai_secret_token_abcdef1234567890"));
    assert!(err_display.contains("[REDACTED]"));
}

#[tokio::test]
async fn test_glm_deterministic_validation_rejects_garbage() {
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
            "choices": [
                {
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "content": payload.to_string()
                    }
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url);

    let provider = GlmVisionProvider::new(cfg);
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
async fn test_glm_failover_when_gemini_fails_first() {
    // 1. Gemini fails with QuotaExhausted
    let (gemini_url, _g_server) = spawn_mock_server(|_req: Request| async move {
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

    // 2. GLM succeeds
    let (glm_url, _glm_server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "22CHE20", "confidence": 0.99, "evidence": "22CHE20"},
            "course_name": {"value": "Process Intensification", "confidence": 0.98, "evidence": "Process Intensification"}
        });

        let resp = json!({
            "choices": [
                {
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "content": payload.to_string()
                    }
                }
            ]
        });

        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["gemini".into(), "glm".into()],
        ..Default::default()
    };

    let gemini_cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("gemini_key_123")
        .with_base_url(gemini_url);
    config.providers.insert("gemini".into(), gemini_cfg.clone());

    let glm_cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("glm_key_456")
        .with_base_url(glm_url);
    config.providers.insert("glm".into(), glm_cfg.clone());

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(GeminiVisionProvider::new(gemini_cfg)));
    manager.register_provider(Arc::new(GlmVisionProvider::new(glm_cfg)));

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);

    // Call extract_metadata: Gemini fails -> failover to GLM succeeds!
    let result = manager.extract_metadata(&image).await.expect("Failover to GLM should succeed");

    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "glm");
    assert_eq!(meta.model_name, "glm-4v-plus");

    // Gemini placed in cooldown, GLM not in cooldown
    assert!(manager.is_in_cooldown("gemini").await);
    assert!(!manager.is_in_cooldown("glm").await);
}

#[tokio::test]
async fn test_manager_auto_registration_from_config_includes_glm() {
    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["gemini".into(), "glm".into()],
        ..Default::default()
    };

    config.providers.insert(
        "gemini".into(),
        SingleProviderConfig::new("gemini", "gemini-2.5-flash").with_api_key("key_gemini"),
    );
    config.providers.insert(
        "glm".into(),
        SingleProviderConfig::new("glm", "glm-4v-plus").with_api_key("key_glm"),
    );

    let manager = VisionProviderManager::from_config(config);
    assert!(manager.is_provider_registered("gemini"));
    assert!(manager.is_provider_registered("glm"));

    let gemini_prov = manager.get_provider("gemini").unwrap();
    assert_eq!(gemini_prov.id(), "gemini");
    assert_eq!(gemini_prov.model(), "gemini-2.5-flash");

    let glm_prov = manager.get_provider("glm").unwrap();
    assert_eq!(glm_prov.id(), "glm");
    assert_eq!(glm_prov.model(), "glm-4v-plus");
}

#[tokio::test]
async fn test_glm_non_retryable_auth_error_cascades_to_gemini_without_retrying() {
    // 1. GLM fails with non-retryable AuthenticationError (Code 1002)
    let (glm_url, _glm_server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1002",
                "message": "Token parse error / invalid signature"
            }
        });
        (StatusCode::UNAUTHORIZED, err_resp.to_string()).into_response()
    })
    .await;

    // 2. Gemini succeeds
    let (gemini_url, _gemini_server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "22CHE20", "confidence": 0.98, "evidence": "22CHE20"},
            "course_name": {"value": "Process Intensification", "confidence": 0.95, "evidence": "Process Intensification"}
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

    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["glm".into(), "gemini".into()], // GLM is primary
        ..Default::default()
    };

    let mut glm_cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("bad_glm_key")
        .with_base_url(glm_url);
    glm_cfg.max_retries = 2; // Should NOT be retried despite max_retries = 2
    config.providers.insert("glm".into(), glm_cfg.clone());

    let gemini_cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_gemini_key")
        .with_base_url(gemini_url);
    config.providers.insert("gemini".into(), gemini_cfg.clone());

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(GlmVisionProvider::new(glm_cfg)));
    manager.register_provider(Arc::new(GeminiVisionProvider::new(gemini_cfg)));

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);

    // Call extract_metadata: GLM fails with non-retryable auth error -> must NOT stop cascade -> Gemini succeeds!
    let result = manager
        .extract_metadata(&image)
        .await
        .expect("Non-retryable error on primary must cascade to Gemini");

    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "gemini");
    assert_eq!(meta.model_name, "gemini-2.5-flash");

    // GLM was placed in cooldown immediately, Gemini is not in cooldown
    assert!(manager.is_in_cooldown("glm").await);
    assert!(!manager.is_in_cooldown("gemini").await);
}

#[tokio::test]
async fn test_provider_in_cooldown_is_skipped_and_failover_invokes_next_candidate() {
    let (gemini_url, _gemini_server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "20CSC01", "confidence": 0.99, "evidence": "20CSC01"}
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

    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["glm".into(), "gemini".into()], // GLM is primary
        ..Default::default()
    };

    let glm_cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("some_glm_key")
        .with_base_url("http://127.0.0.1:1"); // Unreachable port
    config.providers.insert("glm".into(), glm_cfg.clone());

    let gemini_cfg = SingleProviderConfig::new("gemini", "gemini-2.5-flash")
        .with_api_key("valid_gemini_key")
        .with_base_url(gemini_url);
    config.providers.insert("gemini".into(), gemini_cfg.clone());

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(GlmVisionProvider::new(glm_cfg)));
    manager.register_provider(Arc::new(GeminiVisionProvider::new(gemini_cfg)));

    // Place GLM into active cooldown
    manager.trigger_cooldown("glm", Duration::from_secs(60)).await;
    assert!(manager.is_in_cooldown("glm").await);

    let candidates = manager.select_candidate_providers().await;
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].id(), "gemini"); // GLM skipped!

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let result = manager.extract_metadata(&image).await.expect("Gemini should succeed");

    assert_eq!(result.course_code.value.as_deref(), Some("20CSC01"));
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "gemini");
}

#[tokio::test]
async fn test_glm_46v_flash_request_normalization_confidence_and_provenance() {
    let captured_body: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let body_clone = captured_body.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let body_clone = body_clone.clone();
        async move {
            let bytes = to_bytes(req.into_body(), usize::MAX).await.unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            *body_clone.lock().await = Some(parsed);

            let payload = json!({
                "course_code": {"value": "22BTE12", "confidence": 0.98, "evidence": "Code No.: 22BTE12"},
                "course_name": {"value": "Pharmaceutical Biotechnology", "confidence": 0.96, "evidence": "Pharmaceutical Biotechnology"},
                "regulation": {"value": "R22", "confidence": 0.58, "evidence": "Faint corner"},
                "branch": {"value": "BIOTECH", "confidence": 0.95, "evidence": "B.Tech. (Biotech)"},
                "semester": {"value": "B.Tech. (Biotech) VII Sem", "confidence": 0.94, "evidence": "VII Sem"},
                "exam": {"value": "Semester End Examination", "confidence": 0.93, "evidence": "(Main)"},
                "year": {"value": 2025, "confidence": 0.97, "evidence": "November 2025"},
                "session": {"value": "FN", "confidence": 0.91, "evidence": "Forenoon"}
            });

            let resp = json!({
                "choices": [{
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "reasoning_content": null,
                        "content": payload.to_string()
                    }
                }]
            });
            (StatusCode::OK, resp.to_string()).into_response()
        }
    })
    .await;

    let cfg = SingleProviderConfig::new("glm", "glm-4.6v-flash")
        .with_api_key("valid_glm_46_key")
        .with_base_url(base_url);
    let provider = GlmVisionProvider::new(cfg).with_zero_cost_only(true);
    let image = VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1);

    let res = provider.extract_metadata(&image).await.expect("glm-4.6v-flash extraction succeeds");
    assert_eq!(res.course_code.value.as_deref(), Some("22BTE12"));
    assert_eq!(res.course_name.value.as_deref(), Some("Pharmaceutical Biotechnology"));
    // Low confidence (< 0.70) preserved but marked uncertain
    assert_eq!(res.regulation.value.as_deref(), Some("R22"));
    assert!(res.regulation.is_uncertain);
    // Inline CBIT degree semester & exam title normalization
    assert_eq!(res.semester.value.as_deref(), Some("7"));
    assert_eq!(res.exam.value.as_deref(), Some("see"));
    assert_eq!(res.year.value, Some(2025));
    assert_eq!(res.session.value.as_deref(), Some("FN"));

    let meta = res.provider_metadata.expect("Provenance attached");
    assert_eq!(meta.provider_id, "glm");
    assert_eq!(meta.model_name, "glm-4.6v-flash");
    assert_eq!(provider.preferred_model().as_deref(), Some("glm-4.6v-flash"));

    let sent = captured_body.lock().await.take().unwrap();
    assert_eq!(sent["model"], "glm-4.6v-flash");
    assert_eq!(sent["thinking"]["type"], "disabled");
}

#[tokio::test]
async fn test_glm_concurrency_limit_of_one_queues_and_never_blocks_gemini() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak_in_flight = Arc::new(AtomicUsize::new(0));
    let in_flight_clone = in_flight.clone();
    let peak_clone = peak_in_flight.clone();

    let (glm_url, _glm_server) = spawn_mock_server(move |_req: Request| {
        let cur = in_flight_clone.clone();
        let peak = peak_clone.clone();
        async move {
            let active = cur.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(active, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(75)).await;
            cur.fetch_sub(1, Ordering::SeqCst);

            let payload = json!({
                "course_code": {"value": "22CHE20", "confidence": 0.99, "evidence": "22CHE20"}
            });
            let resp = json!({
                "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": payload.to_string() } }]
            });
            (StatusCode::OK, resp.to_string()).into_response()
        }
    })
    .await;

    let (gemini_url, _gemini_server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "22CSC01", "confidence": 0.99, "evidence": "22CSC01"}
        });
        let resp = json!({
            "candidates": [{ "content": { "parts": [{ "text": payload.to_string() }] }, "finishReason": "STOP" }]
        });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let glm_cfg = SingleProviderConfig::new("glm", "glm-4.6v-flash")
        .with_api_key("valid_glm_key")
        .with_base_url(glm_url);
    let glm_provider = Arc::new(GlmVisionProvider::new(glm_cfg).with_zero_cost_only(true));

    let gemini_cfg = SingleProviderConfig::new("gemini", "gemini-3.5-flash-lite")
        .with_api_key("valid_gemini_key")
        .with_base_url(gemini_url);
    let gemini_provider = Arc::new(GeminiVisionProvider::new(gemini_cfg));

    let image = Arc::new(VisionImageInput::new(vec![0x89, 0x50, 0x4E, 0x47], "image/png", 1));

    // Fire 4 concurrent Z.AI requests AND 1 concurrent Gemini request
    let mut glm_handles = Vec::new();
    for _ in 0..4 {
        let p = glm_provider.clone();
        let img = image.clone();
        glm_handles.push(tokio::spawn(async move { p.extract_metadata(&img).await }));
    }

    let gem_start = std::time::Instant::now();
    let gem_res = gemini_provider.extract_metadata(&image).await.expect("Gemini unaffected by Z.AI queue");
    let gem_elapsed = gem_start.elapsed();
    assert_eq!(gem_res.course_code.value.as_deref(), Some("22CSC01"));
    assert!(
        gem_elapsed < Duration::from_millis(120),
        "Gemini must NOT be blocked by Z.AI concurrency=1 queue, elapsed={:?}",
        gem_elapsed
    );

    for h in glm_handles {
        let res = h.await.unwrap().expect("All queued Z.AI requests succeed sequentially");
        assert_eq!(res.course_code.value.as_deref(), Some("22CHE20"));
    }

    assert_eq!(peak_in_flight.load(Ordering::SeqCst), 1, "Mock server must never observe >1 in-flight Z.AI request");
    assert_eq!(glm_provider.max_concurrent_observed(), 1);
    assert_eq!(glm_provider.active_requests(), 0);
    assert_eq!(glm_provider.queued_or_active_requests(), 0);
}

#[tokio::test]
async fn test_glm_bounded_queue_overflow_and_cancellation_safety() {
    let (glm_url, _glm_server) = spawn_mock_server(|_req: Request| async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let payload = json!({ "course_code": {"value": "22CHE20", "confidence": 0.99} });
        let resp = json!({
            "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": payload.to_string() } }]
        });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    // 1 active + max_queued = 1 => capacity = 2
    let cfg = SingleProviderConfig::new("glm", "glm-4.6v-flash")
        .with_api_key("valid_glm_key")
        .with_base_url(glm_url);
    let provider = Arc::new(
        GlmVisionProvider::new(cfg)
            .with_zero_cost_only(true)
            .with_max_queued_requests(1),
    );
    let image = Arc::new(VisionImageInput::new(vec![0x00], "image/jpeg", 1));

    let p1 = provider.clone();
    let img1 = image.clone();
    let h1 = tokio::spawn(async move { p1.extract_metadata(&img1).await });

    // Give h1 a moment to enter semaphore
    tokio::time::sleep(Duration::from_millis(20)).await;

    // Task 2 occupies the single waiting queue slot, then gets cancelled cleanly
    let p2 = provider.clone();
    let img2 = image.clone();
    let h2 = tokio::spawn(async move { p2.extract_metadata(&img2).await });

    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(provider.queued_or_active_requests(), 2);

    // Task 3 overflows bounded queue and fails fast cleanly without waiting
    let err3 = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err3.category(), VisionErrorCategory::RateLimited);

    // Cancel queued Task 2 -> Drop guard must release queue slot!
    h2.abort();
    let _ = h2.await;
    assert!(h1.await.unwrap().is_ok());

    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(provider.queued_or_active_requests(), 0);
    // Subsequent call works cleanly after cancellation
    assert!(provider.extract_metadata(&image).await.is_ok());
}

#[tokio::test]
async fn test_glm_cooldown_retry_after_1211_zero_cost_and_key_redaction() {
    use iqps_backend::vision::glm::{GlmCooldownPolicy, GlmFailureKind};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = hits.clone();

    let (base_url, _server) = spawn_mock_server(move |req: Request| {
        let hits_clone = hits_clone.clone();
        async move {
            let n = hits_clone.fetch_add(1, Ordering::SeqCst);
            let bytes = to_bytes(req.into_body(), usize::MAX).await.unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            if body["model"] == "glm-4v-flash" && n == 0 {
                return (
                    StatusCode::BAD_REQUEST,
                    json!({"error": {"code": "1211", "message": "Model does not exist"}}).to_string(),
                )
                    .into_response();
            }
            axum::response::Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header("Retry-After", "3")
                .body(axum::body::Body::from(
                    json!({"error": {"code": "1302", "message": "Rate limit exceeded"}}).to_string(),
                ))
                .unwrap()
        }
    })
    .await;

    // 1. 1211 invalid/unsupported model puts model in long cooldown and skips repeated probes
    let cfg = SingleProviderConfig::new("glm", "glm-4v-flash")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url.clone());
    let provider = GlmVisionProvider::new(cfg)
        .with_zero_cost_only(true)
        .with_cooldown_policy(GlmCooldownPolicy::default());
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);

    let err1 = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err1.category(), VisionErrorCategory::ConfigurationError);
    let h1 = provider.model_health("glm-4v-flash").unwrap();
    assert_eq!(h1.last_failure_kind, Some(GlmFailureKind::InvalidOrUnsupportedModel));

    // Second call skips HTTP request due to cooldown (hits stays 1)
    let _err2 = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // 2. 429 Retry-After respected and suppresses redundant hits while in cooldown
    let cfg_rl = SingleProviderConfig::new("glm", "glm-4.6v-flash")
        .with_api_key("valid_glm_key")
        .with_base_url(base_url.clone());
    let prov_rl = GlmVisionProvider::new(cfg_rl).with_zero_cost_only(true);
    let err_rl = prov_rl.extract_metadata(&image).await.unwrap_err();
    match err_rl {
        iqps_backend::vision::VisionError::RateLimited { retry_after_secs, .. } => {
            assert_eq!(retry_after_secs, Some(3));
        }
        other => panic!("Expected RateLimited with Retry-After=3, got {:?}", other),
    }
    let _ = prov_rl.extract_metadata(&image).await.unwrap_err();
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    // 3. Zero-cost policy blocks paid model BEFORE queue or network hit
    let cfg_paid = SingleProviderConfig::new("glm", "glm-4.6v-flashx")
        .with_api_key("abcdef0123456789abcdef0123456789.ExampleSecretTail123")
        .with_base_url(base_url);
    let prov_paid = GlmVisionProvider::new(cfg_paid).with_zero_cost_only(true);
    let err_paid = prov_paid.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err_paid.category(), VisionErrorCategory::ConfigurationError);
    assert_eq!(hits.load(Ordering::SeqCst), 2, "Paid model must never dispatch HTTP");

    // 4. Composite Z.AI key format redaction in error strings
    let scrubbed = prov_paid.parse_error_response(
        StatusCode::FORBIDDEN,
        "Auth error with Bearer abcdef0123456789abcdef0123456789.ExampleSecretTail123 denied",
    );
    let display = format!("{}", scrubbed);
    assert!(!display.contains("abcdef0123456789"));
    assert!(!display.contains("ExampleSecretTail123"));
    assert!(display.contains("[REDACTED]"));
}
