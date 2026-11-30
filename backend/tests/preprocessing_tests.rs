use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;
use sha2::{Digest, Sha256};

use iqps_backend::vision::mock::{MockOutcome, MockVisionProvider};
use iqps_backend::vision::preprocessing::{
    extract_metadata_from_pdf, render_first_page_to_image,
    PreprocessingConfig, PreprocessingError,
};
use iqps_backend::vision::provider::{VisionFuture, VisionProvider};
use iqps_backend::vision::types::{ExtractedField, NormalizedMetadataResult, VisionImageInput};
use iqps_backend::vision::{SingleProviderConfig, VisionError, VisionProviderManager, VisionSystemConfig};

/// Custom mock provider that records the exact `VisionImageInput` passed to it.
struct RecordingVisionProvider {
    id: String,
    model: String,
    recorded_inputs: Arc<Mutex<Vec<VisionImageInput>>>,
    invocations: Arc<AtomicUsize>,
    outcome: NormalizedMetadataResult,
}

impl RecordingVisionProvider {
    fn new(id: &str, model: &str, outcome: NormalizedMetadataResult) -> Self {
        Self {
            id: id.to_string(),
            model: model.to_string(),
            recorded_inputs: Arc::new(Mutex::new(Vec::new())),
            invocations: Arc::new(AtomicUsize::new(0)),
            outcome,
        }
    }

    fn invocation_count(&self) -> usize {
        self.invocations.load(Ordering::SeqCst)
    }

    async fn captured_inputs(&self) -> Vec<VisionImageInput> {
        self.recorded_inputs.lock().await.clone()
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
            Ok(self.outcome.clone())
        })
    }
}

/// Helper to generate a valid minimal two-page PDF in-memory.
fn create_minimal_two_page_pdf() -> Vec<u8> {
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

/// Helper to generate a valid minimal single-page PDF with custom dimensions and optional rotation.
fn create_minimal_single_page_pdf(width_pt: u32, height_pt: u32, rotate_deg: Option<i32>) -> Vec<u8> {
    let rotate_entry = match rotate_deg {
        Some(deg) => format!(" /Rotate {}", deg),
        None => String::new(),
    };

    let body = format!(
        r#"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R] /Count 1 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}]{} /Resources << >> >>
endobj
xref
0 4
0000000000 65535 f 
0000000009 00000 n 
0000000058 00000 n 
0000000109 00000 n 
trailer
<< /Size 4 /Root 1 0 R >>
startxref
200
%%EOF
"#,
        width_pt, height_pt, rotate_entry
    );
    body.as_bytes().to_vec()
}

#[test]
fn test_render_multi_page_pdf_renders_only_page_one() {
    let two_page_pdf = create_minimal_two_page_pdf();
    let initial_hash = format!("{:x}", Sha256::digest(&two_page_pdf));

    let image = render_first_page_to_image(&two_page_pdf, None)
        .expect("Failed to render first page of two-page PDF");

    // Must be page 1
    assert_eq!(image.page_number, 1);
    assert_eq!(image.mime_type, "image/png");
    assert!(!image.bytes.is_empty());

    // Magic PNG header bytes: 137, 80, 78, 71, 13, 10, 26, 10 (\x89PNG\r\n\x1a\n)
    assert!(image.bytes.len() > 8);
    assert_eq!(&image.bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

    // Dimensions must be populated
    assert!(image.width.is_some());
    assert!(image.height.is_some());
    assert!(image.width.unwrap() > 0);
    assert!(image.height.unwrap() > 0);

    // Verify original PDF bytes remain completely unchanged
    let post_hash = format!("{:x}", Sha256::digest(&two_page_pdf));
    assert_eq!(initial_hash, post_hash, "Original PDF bytes must remain strictly untouched");
}

#[test]
fn test_original_pdf_bytes_remain_untouched_on_real_fixture() {
    let fixture_path = std::path::Path::new("../frontend/tests/fixtures/Process Intensification 22CHE20.pdf");
    if fixture_path.exists() {
        let original_bytes = std::fs::read(fixture_path).expect("Failed to read fixture PDF");
        let initial_hash = format!("{:x}", Sha256::digest(&original_bytes));

        let image = render_first_page_to_image(&original_bytes, None)
            .expect("Failed to render fixture PDF page 1");

        assert_eq!(image.page_number, 1);
        assert_eq!(image.mime_type, "image/png");
        assert!(image.width.unwrap() > 0);
        assert!(image.height.unwrap() > 0);

        let post_hash = format!("{:x}", Sha256::digest(&original_bytes));
        assert_eq!(initial_hash, post_hash, "Fixture PDF bytes must not be mutated");
    }
}

#[test]
fn test_empty_and_corrupt_pdf_handling() {
    // 1. Empty payload
    let empty_bytes: Vec<u8> = Vec::new();
    let err = render_first_page_to_image(&empty_bytes, None).unwrap_err();
    assert_eq!(err, PreprocessingError::EmptyPdf);

    // 2. Corrupt / garbage payload
    let corrupt_bytes = b"This is not a PDF file at all, just arbitrary junk text.";
    let err = render_first_page_to_image(corrupt_bytes, None).unwrap_err();
    match err {
        PreprocessingError::CorruptPdf(_) => {}
        other => panic!("Expected CorruptPdf error, got: {:?}", other),
    }

    // 3. Truncated PDF header
    let truncated_bytes = b"%PDF-1.4 header without trailer or objects";
    let err = render_first_page_to_image(truncated_bytes, None).unwrap_err();
    match err {
        PreprocessingError::CorruptPdf(_) => {}
        other => panic!("Expected CorruptPdf error, got: {:?}", other),
    }
}

#[test]
fn test_zero_pages_pdf_handling() {
    let zero_page_pdf = r#"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [] /Count 0 >>
endobj
xref
0 3
0000000000 65535 f 
0000000009 00000 n 
0000000058 00000 n 
trailer
<< /Size 3 /Root 1 0 R >>
startxref
110
%%EOF
"#;
    let err = render_first_page_to_image(zero_page_pdf.as_bytes(), None).unwrap_err();
    assert_eq!(err, PreprocessingError::NoPages);
}

#[test]
fn test_configurable_dpi_and_dimension_scaling() {
    let pdf = create_minimal_single_page_pdf(612, 792, None); // Standard Letter: 8.5 x 11 in

    // At 72 DPI: 612x792 pt -> ~612x792 px
    let low_dpi_cfg = PreprocessingConfig {
        dpi: 72,
        max_dimension: 4000,
    };
    let low_img = render_first_page_to_image(&pdf, Some(&low_dpi_cfg)).unwrap();
    assert_eq!(low_img.width.unwrap(), 612);
    assert_eq!(low_img.height.unwrap(), 792);

    // At 144 DPI: 612x792 pt -> ~1224x1584 px
    let med_dpi_cfg = PreprocessingConfig {
        dpi: 144,
        max_dimension: 4000,
    };
    let med_img = render_first_page_to_image(&pdf, Some(&med_dpi_cfg)).unwrap();
    assert_eq!(med_img.width.unwrap(), 1224);
    assert_eq!(med_img.height.unwrap(), 1584);

    // With max_dimension capping: requested 300 DPI on 612x792 would be 2550x3300 px
    // Capping at 1000 max_dimension should scale height down to 1000 px proportionally
    let capped_cfg = PreprocessingConfig {
        dpi: 300,
        max_dimension: 1000,
    };
    let capped_img = render_first_page_to_image(&pdf, Some(&capped_cfg)).unwrap();
    assert!(capped_img.width.unwrap() <= 1000);
    assert!(capped_img.height.unwrap() <= 1000);
}

#[test]
fn test_landscape_and_rotated_pdf_rendering() {
    // Landscape page: 792 pt wide by 612 pt high
    let landscape_pdf = create_minimal_single_page_pdf(792, 612, None);
    let land_img = render_first_page_to_image(&landscape_pdf, None).unwrap();
    assert!(land_img.width.unwrap() > land_img.height.unwrap());

    // Rotated 90 degrees
    let rotated_pdf = create_minimal_single_page_pdf(612, 792, Some(90));
    let rot_img = render_first_page_to_image(&rotated_pdf, None).unwrap();
    assert!(rot_img.width.unwrap() > 0);
    assert!(rot_img.height.unwrap() > 0);
}

#[test]
fn test_local_fallback_triggered_when_no_providers_available() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true; // Enabled, but no API keys or providers registered
    let manager = VisionProviderManager::new(config);

    let pdf = create_minimal_two_page_pdf();
    let runtime = tokio::runtime::Runtime::new().unwrap();

    let result = runtime.block_on(async {
        extract_metadata_from_pdf(&manager, &pdf, None).await
    }).expect("extract_metadata_from_pdf should succeed via local fallback");

    // Verify local fallback attribution
    assert!(result.provider_metadata.is_some());
    let meta = result.provider_metadata.unwrap();
    assert_eq!(meta.provider_id, "local_tesseract_fallback");
    assert_eq!(meta.model_name, "tesseract_v5_local");

    // Verify all fields remain uncertain requiring manual review
    assert!(result.course_code.is_uncertain);
    assert!(result.course_name.is_uncertain);
    assert!(result.regulation.is_uncertain);
    assert!(result.exam.is_uncertain);
    assert!(result.year.is_uncertain);
}

#[test]
fn test_local_fallback_triggered_when_vision_globally_disabled() {
    let mut config = VisionSystemConfig::default();
    config.enabled = false;
    let manager = VisionProviderManager::new(config);

    let pdf = create_minimal_two_page_pdf();
    let runtime = tokio::runtime::Runtime::new().unwrap();

    let result = runtime.block_on(async {
        extract_metadata_from_pdf(&manager, &pdf, None).await
    }).expect("Should gracefully drop to local fallback when vision disabled");

    assert_eq!(result.provider_metadata.unwrap().provider_id, "local_tesseract_fallback");
}

#[test]
fn test_vision_dispatch_receives_only_page_one() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true;
    config.priority = vec!["record_mock".to_string()];
    config.providers.insert(
        "record_mock".to_string(),
        SingleProviderConfig::new("record_mock", "mock-model"),
    );

    let mut manager = VisionProviderManager::new(config);

    let expected_result = NormalizedMetadataResult {
        course_code: ExtractedField::with_value("22CHE20".to_string()),
        course_name: ExtractedField::with_value("Process Intensification".to_string()),
        regulation: ExtractedField::with_value("R22".to_string()),
        branch: ExtractedField::with_value("CHEM".to_string()),
        semester: ExtractedField::with_value("7".to_string()),
        exam: ExtractedField::with_value("see".to_string()),
        year: ExtractedField::with_value(2025),
        academic_year: ExtractedField::with_value("2024-2025".to_string()),
        session: ExtractedField::empty(),
        exam_set: ExtractedField::empty(),
        variant: ExtractedField::empty(),
        note: ExtractedField::empty(),
        raw_text: None,
        provider_metadata: None,
    };

    let recording_provider = Arc::new(RecordingVisionProvider::new(
        "record_mock",
        "mock-model",
        expected_result,
    ));
    manager.register_provider(recording_provider.clone());

    let pdf = create_minimal_two_page_pdf();
    let runtime = tokio::runtime::Runtime::new().unwrap();

    let result = runtime.block_on(async {
        extract_metadata_from_pdf(&manager, &pdf, None).await
    }).expect("Vision extraction should succeed with mock provider");

    // Provider succeeded
    assert_eq!(result.course_code.value.as_deref(), Some("22CHE20"));
    assert_eq!(result.course_name.value.as_deref(), Some("Process Intensification"));
    assert_eq!(result.provider_metadata.as_ref().unwrap().provider_id, "record_mock");

    // Crucial check: verify that the provider was called with an image whose page_number == 1
    assert_eq!(recording_provider.invocation_count(), 1);
    let captured_history = runtime.block_on(recording_provider.captured_inputs());
    assert_eq!(captured_history.len(), 1);
    assert_eq!(captured_history[0].page_number, 1, "Vision provider must receive ONLY page 1");
}

#[test]
fn test_failover_cascades_and_falls_back_if_all_vision_fails() {
    let mut config = VisionSystemConfig::default();
    config.enabled = true;
    config.priority = vec!["mock_fail1".to_string(), "mock_fail2".to_string()];
    config.providers.insert(
        "mock_fail1".to_string(),
        SingleProviderConfig::new("mock_fail1", "m1"),
    );
    config.providers.insert(
        "mock_fail2".to_string(),
        SingleProviderConfig::new("mock_fail2", "m2"),
    );

    let mut manager = VisionProviderManager::new(config);

    // Both providers fail fatally
    let p1 = Arc::new(MockVisionProvider::new(
        "mock_fail1",
        "m1",
        MockOutcome::Failure(VisionError::AuthenticationError {
            provider: "mock_fail1".to_string(),
            message: "Bad key".to_string(),
        }),
    ));
    let p2 = Arc::new(MockVisionProvider::new(
        "mock_fail2",
        "m2",
        MockOutcome::Failure(VisionError::QuotaExhausted {
            provider: "mock_fail2".to_string(),
            message: "Quota out".to_string(),
        }),
    ));

    manager.register_provider(p1.clone());
    manager.register_provider(p2.clone());

    let pdf = create_minimal_two_page_pdf();
    let runtime = tokio::runtime::Runtime::new().unwrap();

    let result = runtime.block_on(async {
        extract_metadata_from_pdf(&manager, &pdf, None).await
    }).expect("Should safely cascade to local fallback when all providers fail");

    assert_eq!(p1.invocation_count(), 1);
    assert_eq!(p2.invocation_count(), 1);
    assert_eq!(result.provider_metadata.unwrap().provider_id, "local_tesseract_fallback");
    assert!(result.course_code.is_uncertain);
}
