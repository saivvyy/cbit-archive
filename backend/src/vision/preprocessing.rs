//! First-page-only PDF preprocessing for vision AI metadata extraction.
//!
//! Renders exclusively the first page of uploaded question paper PDFs into memory-efficient,
//! high-fidelity images formatted for VisionProviderManager consumption, leaving original PDFs untouched.

use std::fmt;

use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro_interpret::InterpreterSettings;
use hayro_syntax::Pdf;

use crate::vision::error::VisionError;
use crate::vision::manager::VisionProviderManager;
use crate::vision::types::{
    ExtractedField, NormalizedMetadataResult, ProviderExecutionMetadata, VisionImageInput,
};

/// Default rendering DPI for question paper metadata extraction.
/// 200 DPI offers optimal OCR clarity for fine print while keeping payload sizes under 1MB.
pub const DEFAULT_PREPROCESSING_DPI: u32 = 200;

/// Default maximum dimension (width or height in pixels) to prevent excessive memory or payload sizes.
pub const DEFAULT_MAX_DIMENSION: u32 = 2560;

/// Configuration options for PDF first-page rendering.
#[derive(Debug, Clone)]
pub struct PreprocessingConfig {
    /// Rendering DPI (dots per inch). PDF base coordinate space is 72 pt/in.
    pub dpi: u32,
    /// Maximum dimension in pixels (width or height). Scales down if exceeded.
    pub max_dimension: u32,
}

impl Default for PreprocessingConfig {
    fn default() -> Self {
        Self {
            dpi: DEFAULT_PREPROCESSING_DPI,
            max_dimension: DEFAULT_MAX_DIMENSION,
        }
    }
}

impl PreprocessingConfig {
    /// Loads preprocessing configuration from environment variables with safe defaults.
    pub fn from_env() -> Self {
        let dpi = std::env::var("VISION_PREPROCESSING_DPI")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(DEFAULT_PREPROCESSING_DPI)
            .clamp(72, 400);

        let max_dimension = std::env::var("VISION_PREPROCESSING_MAX_DIMENSION")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(DEFAULT_MAX_DIMENSION)
            .clamp(800, 4096);

        Self { dpi, max_dimension }
    }
}

/// Errors occurring during PDF preprocessing and rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreprocessingError {
    /// The provided PDF byte slice was empty.
    EmptyPdf,
    /// The PDF file was malformed or could not be parsed.
    CorruptPdf(String),
    /// The PDF document contains zero pages.
    NoPages,
    /// Rendering the first page failed.
    RenderingFailed(String),
    /// PNG image encoding failed.
    EncodingFailed(String),
}

impl fmt::Display for PreprocessingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPdf => write!(f, "PDF payload is empty (0 bytes)"),
            Self::CorruptPdf(msg) => write!(f, "PDF structure is corrupt or unparseable: {msg}"),
            Self::NoPages => write!(f, "PDF contains 0 pages"),
            Self::RenderingFailed(msg) => write!(f, "Failed to render PDF page 1: {msg}"),
            Self::EncodingFailed(msg) => write!(f, "Failed to encode rendered page to PNG: {msg}"),
        }
    }
}

impl std::error::Error for PreprocessingError {}

impl From<PreprocessingError> for VisionError {
    fn from(err: PreprocessingError) -> Self {
        VisionError::ExtractionFailed {
            provider: "preprocessing".to_string(),
            reason: format!("PDF preprocessing error: {err}"),
        }
    }
}

/// Renders ONLY the first page (index 0) of a PDF to an in-memory `VisionImageInput`.
///
/// The original `pdf_bytes` slice is completely untouched and unmodified.
/// No temporary files are written to the filesystem; all rasterization and encoding occurs in memory.
pub fn render_first_page_to_image(
    pdf_bytes: &[u8],
    config: Option<&PreprocessingConfig>,
) -> Result<VisionImageInput, PreprocessingError> {
    if pdf_bytes.is_empty() {
        return Err(PreprocessingError::EmptyPdf);
    }

    let cfg = config.cloned().unwrap_or_default();

    // 1. Parse PDF syntax in-memory
    let pdf = Pdf::new(pdf_bytes.to_vec())
        .map_err(|e| PreprocessingError::CorruptPdf(format!("{e:?}")))?;

    // 2. Validate page count and isolate page 1
    let pages = pdf.pages();
    if pages.is_empty() {
        return Err(PreprocessingError::NoPages);
    }

    // Explicitly select ONLY the first page (0-based index 0). Subsequent pages are completely ignored.
    let page = &pages[0];

    // 3. Compute scale factor from DPI (72 pt per inch in PDF spec)
    let base_scale = (cfg.dpi as f32) / 72.0;

    // Read effective render dimensions (incorporating both CropBox and Rotate) to check bounds
    let (pt_width, pt_height) = page.render_dimensions();

    // Calculate preliminary pixel dimensions
    let preliminary_width = pt_width * base_scale;
    let preliminary_height = pt_height * base_scale;
    let max_side = preliminary_width.max(preliminary_height);

    // If preliminary dimensions exceed max_dimension, downscale proportionally
    let final_scale = if max_side > cfg.max_dimension as f32 && max_side > 0.0 {
        base_scale * (cfg.max_dimension as f32 / max_side)
    } else {
        base_scale
    };

    // 4. Render page 1
    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale: final_scale,
        y_scale: final_scale,
        bg_color: WHITE,
    };

    let pixmap = render(
        page,
        &cache,
        &interpreter_settings,
        &render_settings,
        &pixmap_settings,
    );
    let width = pixmap.width() as u32;
    let height = pixmap.height() as u32;

    if width == 0 || height == 0 {
        return Err(PreprocessingError::RenderingFailed(
            "Rendered pixmap has 0 width or height".to_string(),
        ));
    }

    // 5. Convert PremulRgba8 pixmap to compact opaque grayscale (L8) PNG in-memory.
    // Question papers are dark text/diagrams on light paper; L8 cuts raw pixel data by 3x
    // while Sub filtering + Default zlib compression shrinks scanned page payloads dramatically.
    let mut luma_pixels = Vec::with_capacity((width * height) as usize);
    for pixel in pixmap.data() {
        // Premultiplied alpha composite onto white background:
        // C_result = C_premul + (255 - alpha)
        let a = pixel.a as u16;
        let white_fill = (255 - a) as u8;

        let r = pixel.r.saturating_add(white_fill) as u32;
        let g = pixel.g.saturating_add(white_fill) as u32;
        let b = pixel.b.saturating_add(white_fill) as u32;

        let luma = ((77 * r + 150 * g + 29 * b) >> 8) as u8;
        luma_pixels.push(luma);
    }

    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut png_bytes,
        image::codecs::png::CompressionType::Default,
        image::codecs::png::FilterType::Sub,
    );
    image::ImageEncoder::write_image(
        encoder,
        &luma_pixels,
        width,
        height,
        image::ExtendedColorType::L8,
    )
    .map_err(|e| PreprocessingError::EncodingFailed(format!("{e}")))?;

    tracing::info!(
        page = 1,
        width = width,
        height = height,
        dpi = cfg.dpi,
        png_bytes_len = png_bytes.len(),
        "Rendered PDF page 1 to in-memory PNG for vision OCR"
    );

    Ok(VisionImageInput::new(png_bytes, "image/png", 1).with_dimensions(width, height))
}

/// Fallback extraction result when no vision AI providers are configured or all vision calls fail.
///
/// Preserves safety by marking all fields as uncertain and instructing manual review rather than fabricating data.
pub fn generate_local_fallback_result(reason: &str) -> NormalizedMetadataResult {
    let mut result = NormalizedMetadataResult::default();
    result.provider_metadata = Some(ProviderExecutionMetadata {
        provider_id: "local_tesseract_fallback".to_string(),
        model_name: "tesseract_v5_local".to_string(),
        duration_ms: 0,
        attempts: 1,
    });
    if let Some(note) = &mut result.note.value {
        *note = format!("Local fallback activated: {reason}");
    } else {
        result.note = ExtractedField::with_value(format!("Local fallback activated: {reason}"))
            .mark_uncertain();
    }
    result
}

/// High-level entry point: renders ONLY page 1 of the PDF and extracts metadata via VisionProviderManager.
///
/// - If Vision OCR is enabled and at least one provider is configured with credentials, dispatches only the page 1 image.
/// - If no providers have API keys, or vision is disabled, gracefully returns the local fallback result.
/// - The original PDF bytes remain completely untouched.
pub async fn extract_metadata_from_pdf(
    manager: &VisionProviderManager,
    pdf_bytes: &[u8],
    config: Option<&PreprocessingConfig>,
) -> Result<NormalizedMetadataResult, VisionError> {
    // 1. Preprocess and render page 1 using manager's configured preprocessing settings by default
    let default_cfg = manager.config().preprocessing.clone();
    let effective_cfg = config.unwrap_or(&default_cfg);
    let image_input = render_first_page_to_image(pdf_bytes, Some(effective_cfg))?;

    // 2. Check if vision is enabled and credentials exist
    let candidates = manager.select_candidate_providers().await;
    if candidates.is_empty() {
        let reason = if !manager.config().enabled {
            "Vision OCR globally disabled"
        } else {
            "No active vision AI providers configured with valid API keys"
        };
        tracing::info!(reason = %reason, "Vision providers unavailable; defaulting to local fallback");
        return Ok(generate_local_fallback_result(reason));
    }

    // 3. Dispatch ONLY page 1 image to VisionProviderManager
    match manager.extract_metadata(&image_input).await {
        Ok(result) => Ok(result),
        Err(failover_error) => {
            tracing::warn!(
                attempts = failover_error.attempts.len(),
                error = %failover_error,
                "Vision extraction failed across all providers; cascading to local fallback"
            );
            Ok(generate_local_fallback_result(&format!(
                "All vision providers failed: {}",
                failover_error
            )))
        }
    }
}
