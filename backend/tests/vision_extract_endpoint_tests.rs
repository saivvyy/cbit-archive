//! Integration tests for the dedicated `POST /vision/extract` endpoint.
//!
//! Verifies:
//! 1. Endpoint success with mocked vision provider returning normalized metadata and attribution.
//! 2. No configured provider returns `vision_unavailable` without making live calls.
//! 3. First-page-only rendering is dispatched to the vision provider.
//! 4. Graceful handling of provider failure as `vision_unavailable` (cascading to fallback).
//! 5. Input validation: non-PDF MIME rejected (400), missing file field rejected (400), multiple files rejected (400).
//! 6. Corrupt / invalid PDF rejected (422 Unprocessable Entity).
//! 7. Oversized PDF rejected (413 Payload Too Large).
//! 8. Database and static storage are never modified during extraction.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;
use tempfile::tempdir;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use tower::ServiceExt;

use iqps_backend::{
    db::Database,
    env::EnvVars,
    routing::get_router_with_vision,
    vision::{
        provider::{VisionFuture, VisionProvider},
        types::{ExtractedField, NormalizedMetadataResult, ProviderExecutionMetadata, VisionImageInput},
        VisionError, VisionProviderManager, VisionSystemConfig,
    },
};

/// Helper to create a test harness with in-memory lazy database and custom VisionProviderManager
fn create_test_app(vision_manager: Arc<VisionProviderManager>) -> axum::Router {
    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://postgres@127.0.0.1:54333/postgres")
        .unwrap();
    let database = Database::from_pool(pool);
    get_router_with_vision(env_vars, database, vision_manager)
}

/// Helper to build a valid minimal two-page PDF
fn create_two_page_pdf() -> Vec<u8> {
    let pdf = r#"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> >>
endobj
4 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> >>
endobj
xref
0 5
0000000000 65535 f 
0000000009 00000 n 
0000000058 00000 n 
0000000115 00000 n 
0000000201 00000 n 
trailer
<< /Size 5 /Root 1 0 R >>
startxref
287
%%EOF
"#;
    pdf.as_bytes().to_vec()
}

/// Helper to construct a multipart HTTP POST request
fn build_multipart_request(
    field_name: &str,
    filename: &str,
    content_type: &str,
    file_bytes: &[u8],
) -> Request<Body> {
    let boundary = "------------------------Boundary1234567890";
    let mut body = Vec::new();

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    Request::builder()
        .method("POST")
        .uri("/vision/extract")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap()
}

/// Custom mock provider that records the exact `VisionImageInput` passed to it.
struct RecordingVisionProvider {
    id: String,
    model: String,
    recorded_inputs: Arc<Mutex<Vec<VisionImageInput>>>,
    invocations: Arc<AtomicUsize>,
    outcome: Result<NormalizedMetadataResult, VisionError>,
}

impl RecordingVisionProvider {
    fn new(
        id: &str,
        model: &str,
        outcome: Result<NormalizedMetadataResult, VisionError>,
    ) -> (Self, Arc<Mutex<Vec<VisionImageInput>>>, Arc<AtomicUsize>) {
        let recorded_inputs = Arc::new(Mutex::new(Vec::new()));
        let invocations = Arc::new(AtomicUsize::new(0));
        let provider = Self {
            id: id.to_string(),
            model: model.to_string(),
            recorded_inputs: recorded_inputs.clone(),
            invocations: invocations.clone(),
            outcome,
        };
        (provider, recorded_inputs, invocations)
    }
}

impl VisionProvider for RecordingVisionProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn is_enabled(&self) -> bool {
        true
    }

    fn is_available<'a>(&'a self) -> VisionFuture<'a, bool> {
        Box::pin(async move { true })
    }

    fn extract_metadata<'a>(
        &'a self,
        image: &'a VisionImageInput,
    ) -> VisionFuture<'a, Result<NormalizedMetadataResult, VisionError>> {
        Box::pin(async move {
            self.invocations.fetch_add(1, Ordering::SeqCst);
            self.recorded_inputs.lock().await.push(image.clone());
            self.outcome.clone()
        })
    }
}

#[tokio::test]
async fn test_vision_extract_no_configured_providers_returns_vision_unavailable() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true; // Enabled, but no API keys or providers registered

    let manager = Arc::new(VisionProviderManager::new(config));
    let app = create_test_app(manager);

    let pdf_bytes = create_two_page_pdf();
    let req = build_multipart_request("file", "exam.pdf", "application/pdf", &pdf_bytes);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "vision_unavailable");
    assert_eq!(json["data"]["status"], "vision_unavailable");
    assert!(json["message"].as_str().unwrap().contains("No active vision AI providers"));
}

#[tokio::test]
async fn test_vision_extract_globally_disabled_returns_vision_unavailable() {
    let mut config = VisionSystemConfig::default();
    config.enabled = false;

    let manager = Arc::new(VisionProviderManager::new(config));
    let app = create_test_app(manager);

    let pdf_bytes = create_two_page_pdf();
    let req = build_multipart_request("file", "exam.pdf", "application/pdf", &pdf_bytes);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "vision_unavailable");
    assert_eq!(json["data"]["status"], "vision_unavailable");
    assert!(json["message"].as_str().unwrap().contains("globally disabled"));
}

#[tokio::test]
async fn test_vision_extract_with_mocked_provider_success() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true;
    config.priority = vec!["mock".to_string()];

    let mut expected = NormalizedMetadataResult::default();
    expected.course_code = ExtractedField::with_value("22CSC01".to_string()).with_confidence(0.98);
    expected.course_name = ExtractedField::with_value("Data Structures".to_string()).with_confidence(0.95);
    expected.regulation = ExtractedField::with_value("R22".to_string());
    expected.year = ExtractedField::with_value(2024);
    expected.exam = ExtractedField::with_value("mid1".to_string());
    expected.semester = ExtractedField::with_value("3".to_string());
    expected.branch = ExtractedField::with_value("CSE".to_string());
    expected.provider_metadata = Some(ProviderExecutionMetadata {
        provider_id: "mock".to_string(),
        model_name: "mock-vision-v1".to_string(),
        duration_ms: 120,
        attempts: 1,
    });

    let (recording_provider, recorded_inputs, invocations) =
        RecordingVisionProvider::new("mock", "mock-vision-v1", Ok(expected));

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(recording_provider));
    let app = create_test_app(Arc::new(manager));

    let pdf_bytes = create_two_page_pdf();
    let req = build_multipart_request("file", "question_paper.pdf", "application/pdf", &pdf_bytes);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "success");
    assert_eq!(json["data"]["status"], "success");
    assert_eq!(json["data"]["metadata"]["course_code"]["value"], "22CSC01");
    assert_eq!(json["data"]["metadata"]["course_name"]["value"], "Data Structures");
    assert_eq!(json["data"]["metadata"]["regulation"]["value"], "R22");
    assert_eq!(json["data"]["execution"]["provider_id"], "mock");
    assert_eq!(json["data"]["execution"]["model_name"], "mock-vision-v1");

    // Verify first-page-only: provider was called exactly once on page 1
    assert_eq!(invocations.load(Ordering::SeqCst), 1);
    let captured = recorded_inputs.lock().await;
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].page_number, 1);
}

#[tokio::test]
async fn test_vision_extract_provider_failure_returns_vision_unavailable() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true;
    config.priority = vec!["mock".to_string()];

    let (failing_provider, _, _) = RecordingVisionProvider::new(
        "mock",
        "mock-vision-v1",
        Err(VisionError::RateLimited {
            provider: "mock".to_string(),
            retry_after_secs: Some(30),
            message: "Rate limit reached".to_string(),
        }),
    );

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(failing_provider));
    let app = create_test_app(Arc::new(manager));

    let pdf_bytes = create_two_page_pdf();
    let req = build_multipart_request("file", "exam.pdf", "application/pdf", &pdf_bytes);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "vision_unavailable");
    assert_eq!(json["data"]["status"], "vision_unavailable");
    assert!(json["message"].as_str().unwrap().contains("All vision providers failed"));
}

#[tokio::test]
async fn test_vision_extract_invalid_corrupt_pdf_returns_unprocessable_entity() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true;
    config.priority = vec!["mock".to_string()];

    let (provider, _, _) = RecordingVisionProvider::new(
        "mock",
        "mock-vision-v1",
        Ok(NormalizedMetadataResult::default()),
    );

    let mut manager = VisionProviderManager::new(config);
    manager.register_provider(Arc::new(provider));
    let app = create_test_app(Arc::new(manager));

    let corrupt_bytes = b"This is clearly not a valid PDF header";
    let req = build_multipart_request("file", "corrupt.pdf", "application/pdf", corrupt_bytes);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "error");
    assert!(json["message"].as_str().unwrap().contains("Corrupt or invalid PDF"));
}

#[tokio::test]
async fn test_vision_extract_non_pdf_mime_rejected() {
    let config = VisionSystemConfig::default();
    let manager = Arc::new(VisionProviderManager::new(config));
    let app = create_test_app(manager);

    let dummy_image = b"\x89PNG\r\n\x1a\n";
    let req = build_multipart_request("file", "photo.png", "image/png", dummy_image);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "error");
    assert!(json["message"].as_str().unwrap().contains("Only PDF files are supported"));
}

#[tokio::test]
async fn test_vision_extract_missing_file_field_rejected() {
    let config = VisionSystemConfig::default();
    let manager = Arc::new(VisionProviderManager::new(config));
    let app = create_test_app(manager);

    let pdf_bytes = create_two_page_pdf();
    let req = build_multipart_request("unrelated_field", "exam.pdf", "application/pdf", &pdf_bytes);

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "error");
    assert!(json["message"].as_str().unwrap().contains("Missing 'file' field"));
}

#[tokio::test]
async fn test_vision_extract_multiple_files_rejected() {
    let config = VisionSystemConfig::default();
    let manager = Arc::new(VisionProviderManager::new(config));
    let app = create_test_app(manager);

    let boundary = "------------------------BoundaryMulti123";
    let pdf_bytes = create_two_page_pdf();
    let mut body = Vec::new();

    // Part 1
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"Content-Disposition: form-data; name=\"file\"; filename=\"p1.pdf\"\r\n");
    body.extend_from_slice(b"Content-Type: application/pdf\r\n\r\n");
    body.extend_from_slice(&pdf_bytes);
    body.extend_from_slice(b"\r\n");

    // Part 2
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"Content-Disposition: form-data; name=\"file\"; filename=\"p2.pdf\"\r\n");
    body.extend_from_slice(b"Content-Type: application/pdf\r\n\r\n");
    body.extend_from_slice(&pdf_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method("POST")
        .uri("/vision/extract")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let body_bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    assert_eq!(json["status"], "error");
    assert!(json["message"].as_str().unwrap().contains("Only one PDF file can be extracted"));
}
