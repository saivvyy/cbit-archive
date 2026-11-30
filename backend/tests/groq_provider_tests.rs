//! Comprehensive automated tests for Phase 2C: Groq Vision Provider Adapter.
//!
//! Tests cover:
//! - Correct request construction (URL `/chat/completions`, `Bearer` auth, OpenAI-compatible data URL payload, `response_format`)
//! - Model configuration and selection (`llama-3.2-11b-vision-preview`)
//! - Valid JSON extraction and normalization
//! - Missing / null fields preserving uncertainty without hallucinations
//! - Malformed JSON in content handling
//! - Unexpected envelope shapes and empty choices
//! - Groq error mappings (401 invalid_api_key, 429 rate_limit_exceeded vs insufficient_quota, 400 invalid_request, 5xx service_unavailable)
//! - Timeout handling
//! - Missing API key and disabled state behavior
//! - Debug credential masking and error message scrubbing
//! - Deterministic validation rejecting garbage/UUIDs
//! - Multi-provider failover: Gemini -> GLM -> Groq
//! - Multi-provider failover: GLM -> Groq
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
use iqps_backend::vision::groq::GroqVisionProvider;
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
async fn test_groq_request_construction_and_data_url_payload() {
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

            let mock_groq_resp = json!({
                "id": "chatcmpl-test-groq-12345",
                "object": "chat.completion",
                "created": 1700000000,
                "model": "llama-3.2-11b-vision-preview",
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

            (StatusCode::OK, mock_groq_resp.to_string()).into_response()
        }
    })
    .await;

    let mut cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview");
    cfg = cfg.with_api_key("gsk_test_secret_groq_key_123456789");
    cfg = cfg.with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let sample_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]; // PNG magic header
    let image = VisionImageInput::new(sample_bytes.clone(), "image/png", 1);

    let result = provider.extract_metadata(&image).await.expect("Groq extraction should succeed");
    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));

    let captured = captured_request.lock().await.take().expect("Request was recorded");
    let (path, auth_header, content_type, body) = captured;

    // 1. Correct endpoint path
    assert_eq!(path, "/chat/completions");

    // 2. Secret passed in Authorization: Bearer header
    assert_eq!(
        auth_header.as_deref(),
        Some("Bearer gsk_test_secret_groq_key_123456789")
    );
    assert_eq!(content_type.as_deref(), Some("application/json"));

    // 3. Payload model matches
    assert_eq!(body["model"], "llama-3.2-11b-vision-preview");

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
        iqps_backend::vision::groq::GROQ_EXTRACTION_PROMPT
    );

    // 5. Structured JSON object mode enabled
    assert_eq!(body["response_format"]["type"], "json_object");
}

#[tokio::test]
async fn test_groq_valid_json_response_parsing_and_normalization() {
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
            "raw_text": "Sample text transcription from Groq"
        });

        let resp = json!({
            "id": "chatcmpl-test-groq-999",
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

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_groq_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let res = provider.extract_metadata(&image).await.unwrap();

    // Verify normalization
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
async fn test_groq_null_and_uncertain_fields_handling() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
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

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_groq_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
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
async fn test_groq_malformed_json_response() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({
            "choices": [
                {
                    "finish_reason": "stop",
                    "message": {
                        "role": "assistant",
                        "content": "Not JSON: { invalid syntax ..."
                    }
                }
            ]
        });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_groq_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::InvalidResponse);
}

#[tokio::test]
async fn test_groq_unexpected_envelope_or_empty_choices() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let resp = json!({ "choices": [] });
        (StatusCode::OK, resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_groq_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ExtractionFailed);
}

#[tokio::test]
async fn test_groq_http_400_invalid_argument() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "message": "The model `decommissioned-model` does not exist or has been decommissioned.",
                "type": "invalid_request_error",
                "code": "model_decommissioned"
            }
        });
        (StatusCode::BAD_REQUEST, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "decommissioned-model")
        .with_api_key("valid_groq_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ConfigurationError);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_groq_http_401_authentication_error() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "message": "Invalid API Key provided",
                "type": "invalid_request_error",
                "code": "invalid_api_key"
            }
        });
        (StatusCode::UNAUTHORIZED, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("gsk_invalid_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::AuthenticationError);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_groq_http_429_rate_limited() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "message": "Rate limit reached for model `llama-3.2-11b-vision-preview` in organization `org_123` on tokens per minute (TPM).",
                "type": "rate_limit_error",
                "code": "rate_limit_exceeded"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::RateLimited);
    assert!(err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_groq_http_429_or_402_quota_exhausted() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "message": "You have exceeded your current quota, please check your plan and billing details.",
                "type": "insufficient_quota",
                "code": "insufficient_quota"
            }
        });
        (StatusCode::TOO_MANY_REQUESTS, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::QuotaExhausted);
    assert!(!err.is_retryable());
    assert!(err.should_trigger_cooldown());
}

#[tokio::test]
async fn test_groq_http_5xx_server_overloaded() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "message": "Groq server is overloaded. Please try again later.",
                "type": "server_error",
                "code": "service_unavailable"
            }
        });
        (StatusCode::SERVICE_UNAVAILABLE, err_resp.to_string()).into_response()
    })
    .await;

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::ProviderUnavailable);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn test_groq_timeout_handling() {
    let (base_url, _server) = spawn_mock_server(|_req: Request| async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        (StatusCode::OK, "{}").into_response()
    })
    .await;

    let mut cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_key")
        .with_base_url(base_url);
    cfg.timeout_secs = 1;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();

    let provider = GroqVisionProvider::new(cfg).with_client(client);
    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();

    assert_eq!(err.category(), VisionErrorCategory::Timeout);
    assert!(err.is_retryable());
}

#[tokio::test]
async fn test_groq_missing_api_key_and_disabled_state() {
    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview");
    let provider = GroqVisionProvider::new(cfg);

    assert!(!provider.is_enabled());
    assert!(!provider.is_available().await);

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);
    let err = provider.extract_metadata(&image).await.unwrap_err();
    assert_eq!(err.category(), VisionErrorCategory::ConfigurationError);

    let mut cfg_disabled = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("gsk_some_groq_key");
    cfg_disabled.enabled = false;
    let provider_disabled = GroqVisionProvider::new(cfg_disabled);
    assert!(!provider_disabled.is_enabled());
}

#[tokio::test]
async fn test_groq_credential_masking_in_debug_and_error() {
    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("gsk_secret_token_1234567890abcdef");
    let provider = GroqVisionProvider::new(cfg);

    let debug_str = format!("{:?}", provider);
    assert!(!debug_str.contains("gsk_secret_token_1234567890abcdef"));
    assert!(debug_str.contains("has_api_key: true"));

    let raw_err = "Error calling endpoint with Authorization: Bearer gsk_secret_token_1234567890abcdef: access denied";
    let vision_err = provider.parse_error_response(StatusCode::FORBIDDEN, raw_err);
    let err_display = format!("{}", vision_err);
    assert!(!err_display.contains("gsk_secret_token_1234567890abcdef"));
    assert!(err_display.contains("[REDACTED]"));
}

#[tokio::test]
async fn test_groq_deterministic_validation_rejects_garbage() {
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

    let cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("valid_groq_key")
        .with_base_url(base_url);

    let provider = GroqVisionProvider::new(cfg);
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
async fn test_failover_gemini_to_glm_to_groq() {
    // 1. Gemini fails with QuotaExhausted (429)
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

    // 2. GLM fails with AuthenticationError (1002)
    let (glm_url, _glm_server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1002",
                "message": "Authentication failed: invalid token"
            }
        });
        (StatusCode::UNAUTHORIZED, err_resp.to_string()).into_response()
    })
    .await;

    // 3. Groq succeeds!
    let (groq_url, _groq_server) = spawn_mock_server(|_req: Request| async move {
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
        priority: vec!["gemini".into(), "glm".into(), "groq".into()],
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

    let groq_cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("gsk_groq_key_789")
        .with_base_url(groq_url);
    config.providers.insert("groq".into(), groq_cfg.clone());

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(GeminiVisionProvider::new(gemini_cfg)));
    manager.register_provider(Arc::new(GlmVisionProvider::new(glm_cfg)));
    manager.register_provider(Arc::new(GroqVisionProvider::new(groq_cfg)));

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);

    // Call extract_metadata: Gemini fails -> GLM fails -> Groq succeeds!
    let result = manager.extract_metadata(&image).await.expect("Failover to Groq should succeed");

    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "groq");
    assert_eq!(meta.model_name, "llama-3.2-11b-vision-preview");

    // Gemini and GLM in cooldown, Groq healthy
    assert!(manager.is_in_cooldown("gemini").await);
    assert!(manager.is_in_cooldown("glm").await);
    assert!(!manager.is_in_cooldown("groq").await);
}

#[tokio::test]
async fn test_failover_glm_to_groq() {
    // 1. GLM fails with QuotaExhausted (code 1113)
    let (glm_url, _glm_server) = spawn_mock_server(|_req: Request| async move {
        let err_resp = json!({
            "error": {
                "code": "1113",
                "message": "账户欠费，请充值后重试 (account in arrears)"
            }
        });
        (StatusCode::FORBIDDEN, err_resp.to_string()).into_response()
    })
    .await;

    // 2. Groq succeeds
    let (groq_url, _groq_server) = spawn_mock_server(|_req: Request| async move {
        let payload = json!({
            "course_code": {"value": "20CSC01", "confidence": 0.99, "evidence": "20CSC01"},
            "course_name": {"value": "Data Structures", "confidence": 0.96, "evidence": "Data Structures"}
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
        priority: vec!["glm".into(), "groq".into()],
        ..Default::default()
    };

    let glm_cfg = SingleProviderConfig::new("glm", "glm-4v-plus")
        .with_api_key("glm_key_456")
        .with_base_url(glm_url);
    config.providers.insert("glm".into(), glm_cfg.clone());

    let groq_cfg = SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview")
        .with_api_key("gsk_groq_key_789")
        .with_base_url(groq_url);
    config.providers.insert("groq".into(), groq_cfg.clone());

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(GlmVisionProvider::new(glm_cfg)));
    manager.register_provider(Arc::new(GroqVisionProvider::new(groq_cfg)));

    let image = VisionImageInput::new(vec![0x00], "image/jpeg", 1);

    let result = manager.extract_metadata(&image).await.expect("Failover to Groq should succeed");

    assert_eq!(result.course_code.value.as_deref(), Some("20CSC01"));
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "groq");
    assert_eq!(meta.model_name, "llama-3.2-11b-vision-preview");

    assert!(manager.is_in_cooldown("glm").await);
    assert!(!manager.is_in_cooldown("groq").await);
}

#[tokio::test]
async fn test_manager_auto_registration_from_config_includes_groq() {
    let mut config = VisionSystemConfig {
        enabled: true,
        priority: vec!["gemini".into(), "glm".into(), "groq".into()],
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
    config.providers.insert(
        "groq".into(),
        SingleProviderConfig::new("groq", "llama-3.2-11b-vision-preview").with_api_key("gsk_key_groq"),
    );

    let manager = VisionProviderManager::from_config(config);
    assert!(manager.is_provider_registered("gemini"));
    assert!(manager.is_provider_registered("glm"));
    assert!(manager.is_provider_registered("groq"));

    let groq_prov = manager.get_provider("groq").unwrap();
    assert_eq!(groq_prov.id(), "groq");
    assert_eq!(groq_prov.model(), "llama-3.2-11b-vision-preview");
}
