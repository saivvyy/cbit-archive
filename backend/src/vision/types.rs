//! Vision types for multi-provider vision metadata extraction.
//!
//! Provides normalized data structures for inputs, field extraction with confidence and evidence,
//! and metadata execution records.

use std::fmt;
use serde::{Deserialize, Serialize};

/// Input image representation passed to vision providers.
///
/// Implements custom debug formatting to strictly prevent logging raw binary image bytes.
#[derive(Clone)]
pub struct VisionImageInput {
    /// Raw image bytes (JPEG, PNG, WebP)
    pub bytes: Vec<u8>,
    /// Image MIME type (e.g. "image/png", "image/jpeg")
    pub mime_type: String,
    /// 1-based page index
    pub page_number: u32,
    /// Optional image pixel width
    pub width: Option<u32>,
    /// Optional image pixel height
    pub height: Option<u32>,
}

impl VisionImageInput {
    /// Creates a new `VisionImageInput`.
    pub fn new(bytes: Vec<u8>, mime_type: impl Into<String>, page_number: u32) -> Self {
        Self {
            bytes,
            mime_type: mime_type.into(),
            page_number,
            width: None,
            height: None,
        }
    }

    /// Sets optional dimensions.
    pub fn with_dimensions(mut self, width: u32, height: u32) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }

    /// Formats the raw image bytes as a standard data URL (e.g. "data:image/png;base64,...").
    pub fn as_data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime_type, encode_base64(&self.bytes))
    }
}

/// Encodes raw binary bytes to standard RFC 4648 base64 without external crate dependencies.
pub fn encode_base64(data: &[u8]) -> String {
    const CHARSET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 { chunk[1] as usize } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as usize } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(CHARSET[(triple >> 18) & 0x3F] as char);
        result.push(CHARSET[(triple >> 12) & 0x3F] as char);
        if chunk.len() > 1 {
            result.push(CHARSET[(triple >> 6) & 0x3F] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(CHARSET[triple & 0x3F] as char);
        } else {
            result.push('=');
        }
    }
    result
}

impl fmt::Debug for VisionImageInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VisionImageInput")
            .field("mime_type", &self.mime_type)
            .field("page_number", &self.page_number)
            .field("bytes_len", &self.bytes.len())
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

/// Normalized extraction wrapper for a single metadata field.
///
/// Encapsulates the extracted value, confidence score, source evidence snippet,
/// and an explicit uncertainty flag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractedField<T> {
    /// Extracted value, or `None` if missing or unresolved.
    pub value: Option<T>,
    /// Confidence indicator between 0.0 (lowest) and 1.0 (highest), if provided by the model.
    pub confidence: Option<f32>,
    /// Source text fragment or bounding context in the document that justified the value.
    pub evidence: Option<String>,
    /// True if the field is missing, ambiguous, or failed validation.
    pub is_uncertain: bool,
}

impl<T> Default for ExtractedField<T> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<T> ExtractedField<T> {
    /// Creates an empty, uncertain field.
    pub fn empty() -> Self {
        Self {
            value: None,
            confidence: None,
            evidence: None,
            is_uncertain: true,
        }
    }

    /// Creates an extracted field with a concrete value.
    pub fn with_value(value: T) -> Self {
        Self {
            value: Some(value),
            confidence: None,
            evidence: None,
            is_uncertain: false,
        }
    }

    /// Sets the extraction confidence (clamped between 0.0 and 1.0).
    pub fn with_confidence(mut self, conf: f32) -> Self {
        self.confidence = Some(conf.clamp(0.0, 1.0));
        self
    }

    /// Sets source evidence text.
    pub fn with_evidence(mut self, evidence: impl Into<String>) -> Self {
        self.evidence = Some(evidence.into());
        self
    }

    /// Marks the field as uncertain.
    pub fn mark_uncertain(mut self) -> Self {
        self.is_uncertain = true;
        self
    }

    /// Returns true if a value is present and not uncertain.
    pub fn is_reliable(&self) -> bool {
        self.value.is_some() && !self.is_uncertain
    }

    /// Returns a reference to the value if present.
    pub fn as_ref(&self) -> Option<&T> {
        self.value.as_ref()
    }
}

/// Metadata describing which provider and model executed the extraction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderExecutionMetadata {
    /// Unique identifier of the provider that succeeded (e.g. "openai", "gemini", "mock").
    pub provider_id: String,
    /// Model used for extraction (e.g. "gpt-4o", "gemini-1.5-pro").
    pub model_name: String,
    /// Execution duration in milliseconds.
    pub duration_ms: u64,
    /// Number of attempts made on this provider before succeeding.
    pub attempts: u32,
}

/// Normalized metadata result containing all supported CBIT Archive fields.
///
/// Follows existing archive schema conventions without fabricating missing values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NormalizedMetadataResult {
    /// Subject course code (e.g. "22CHE20", "22ITC01N")
    pub course_code: ExtractedField<String>,
    /// Canonical course title (e.g. "Process Intensification")
    pub course_name: ExtractedField<String>,
    /// Academic regulation (e.g. "R22", "R20", "R18")
    pub regulation: ExtractedField<String>,
    /// Engineering department or branches (e.g. "CHEM", "IT, CET")
    pub branch: ExtractedField<String>,
    /// Semester number (e.g. "1" to "8")
    pub semester: ExtractedField<String>,
    /// Canonical exam type (e.g. "mid1", "mid2", "see", "supplementary")
    pub exam: ExtractedField<String>,
    /// Calendar year the exam was conducted (e.g. 2025)
    pub year: ExtractedField<i32>,
    /// Academic year range (e.g. "2024-2025")
    pub academic_year: ExtractedField<String>,
    /// Examination session (e.g. "FN", "AN")
    pub session: ExtractedField<String>,
    /// Exam question paper set / series (e.g. "A", "B", "1")
    pub exam_set: ExtractedField<String>,
    /// Variant or paper identifier
    pub variant: ExtractedField<String>,
    /// Additional administrative note or special classification
    pub note: ExtractedField<String>,
    /// Full verbatim OCR or model text transcription if captured
    pub raw_text: Option<String>,
    /// Execution provenance details
    pub provider_metadata: Option<ProviderExecutionMetadata>,
}

impl NormalizedMetadataResult {
    /// Creates an empty result with all fields in an uncertain / unresolved state.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Sets the provider execution provenance.
    pub fn with_provider_metadata(mut self, meta: ProviderExecutionMetadata) -> Self {
        self.provider_metadata = Some(meta);
        self
    }
}
