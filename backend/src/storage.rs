//! Server-side Supabase Storage client for private PDF persistence.
//!
//! All uploads, downloads, and deletions route exclusively through the Rust backend
//! using `SUPABASE_SERVICE_ROLE_KEY` against a private Supabase Storage bucket
//! (default: `question-papers`). Credentials are never exposed to the frontend,
//! error messages, or logs.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Default private Supabase Storage bucket for question-paper PDFs.
pub const DEFAULT_SUPABASE_STORAGE_BUCKET: &str = "question-papers";

/// Canonical object-key prefix for Supabase Storage objects stored in `iqps.filelink`.
pub const SUPABASE_OBJECT_PREFIX: &str = "papers/";

/// Maximum allowed PDF upload size (10 MiB, matching upload handler).
pub const MAX_PDF_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

/// Configuration for Supabase Storage (server-side only).
#[derive(Clone)]
pub struct SupabaseStorageConfig {
    pub url: String,
    service_role_key: String,
    pub bucket: String,
    pub timeout_secs: u64,
}

impl fmt::Debug for SupabaseStorageConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SupabaseStorageConfig")
            .field("url", &self.url)
            .field("service_role_key", &if self.service_role_key.is_empty() { "[MISSING]" } else { "[REDACTED]" })
            .field("bucket", &self.bucket)
            .field("timeout_secs", &self.timeout_secs)
            .finish()
    }
}

impl SupabaseStorageConfig {
    /// Loads Supabase Storage configuration from environment variables.
    ///
    /// Returns `None` if `SUPABASE_URL` or `SUPABASE_SERVICE_ROLE_KEY` is missing or empty.
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("SUPABASE_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())?;

        let service_role_key = std::env::var("SUPABASE_SERVICE_ROLE_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;

        let bucket = std::env::var("SUPABASE_STORAGE_BUCKET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_SUPABASE_STORAGE_BUCKET.to_string());

        let timeout_secs = std::env::var("SUPABASE_STORAGE_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(30u64)
            .clamp(5, 120);

        Some(Self {
            url,
            service_role_key,
            bucket,
            timeout_secs,
        })
    }

    /// Creates a config explicitly (useful for unit/integration tests with mock HTTP servers).
    pub fn new(
        url: impl Into<String>,
        service_role_key: impl Into<String>,
        bucket: impl Into<String>,
    ) -> Self {
        Self {
            url: url.into().trim().trim_end_matches('/').to_string(),
            service_role_key: service_role_key.into().trim().to_string(),
            bucket: bucket.into().trim().to_string(),
            timeout_secs: 30,
        }
    }

    pub fn service_role_key(&self) -> &str {
        &self.service_role_key
    }
}

/// Errors produced by Supabase Storage operations (credentials always redacted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    InvalidObjectKey(String),
    InvalidPayload(String),
    NotFound(String),
    Conflict(String),
    Unauthorized(String),
    Upstream { status: Option<u16>, message: String },
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidObjectKey(msg) => write!(f, "Invalid storage object key: {}", msg),
            Self::InvalidPayload(msg) => write!(f, "Invalid PDF payload: {}", msg),
            Self::NotFound(msg) => write!(f, "Storage object not found: {}", msg),
            Self::Conflict(msg) => write!(f, "Storage object conflict: {}", msg),
            Self::Unauthorized(msg) => write!(f, "Storage authorization error: {}", msg),
            Self::Upstream { status, message } => match status {
                Some(code) => write!(f, "Storage upstream error (HTTP {}): {}", code, message),
                None => write!(f, "Storage connection error: {}", message),
            },
        }
    }
}

impl std::error::Error for StorageError {}

/// Bucket metadata returned by Supabase Storage `/bucket/{id}` API.
#[derive(Debug, Clone, Deserialize)]
pub struct BucketMetadata {
    pub id: Option<String>,
    pub name: Option<String>,
    pub public: Option<bool>,
}

#[derive(Debug, Serialize)]
struct DeleteObjectsRequest<'a> {
    prefixes: Vec<&'a str>,
}

/// Returns `true` if `filelink` refers to a Supabase Storage object key (`papers/...`).
pub fn is_supabase_object_key(filelink: &str) -> bool {
    filelink.trim_start_matches('/').starts_with(SUPABASE_OBJECT_PREFIX)
}

/// Builds a deterministic, traversal-safe object key from the DB paper ID and SHA-256 hex digest.
///
/// Format: `papers/{paper_id}/{sha256_hex}.pdf`
/// Never incorporates raw user-provided filenames.
pub fn build_object_key(paper_id: i32, sha256_hex: &str) -> Result<String, StorageError> {
    if paper_id <= 0 {
        return Err(StorageError::InvalidObjectKey(
            "paper_id must be a positive integer".into(),
        ));
    }
    let hash_clean = sha256_hex.trim().to_ascii_lowercase();
    if hash_clean.len() < 16
        || hash_clean.len() > 64
        || !hash_clean.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(StorageError::InvalidObjectKey(
            "sha256_hex must be 16-64 hexadecimal characters".into(),
        ));
    }
    let key = format!("{}{}/{}.pdf", SUPABASE_OBJECT_PREFIX, paper_id, hash_clean);
    validate_object_key(&key)
}

/// Validates a Supabase Storage object key against path traversal and malformed characters.
pub fn validate_object_key(key: &str) -> Result<String, StorageError> {
    let trimmed = key.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(StorageError::InvalidObjectKey(
            "Key contains forbidden path or control characters".into(),
        ));
    }
    if !trimmed.starts_with(SUPABASE_OBJECT_PREFIX) || !trimmed.ends_with(".pdf") {
        return Err(StorageError::InvalidObjectKey(
            "Key must reside under 'papers/' and end with '.pdf'".into(),
        ));
    }
    let segments: Vec<&str> = trimmed.split('/').collect();
    if segments.len() != 3 || segments.iter().any(|s| s.is_empty()) {
        return Err(StorageError::InvalidObjectKey(
            "Key must match 'papers/{id}/{hash}.pdf'".into(),
        ));
    }
    if !segments[1].chars().all(|c| c.is_ascii_digit()) {
        return Err(StorageError::InvalidObjectKey(
            "Paper ID segment must be numeric".into(),
        ));
    }
    if !segments[2]
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        return Err(StorageError::InvalidObjectKey(
            "Object filename segment contains invalid characters".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validates MIME header (`application/pdf`) and `%PDF-` magic header bytes.
pub fn validate_pdf_payload(content_type: Option<&str>, bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.is_empty() {
        return Err("Uploaded PDF file is empty.");
    }
    if bytes.len() > MAX_PDF_UPLOAD_BYTES {
        return Err("File size too big. Only files up to 10 MiB are allowed.");
    }
    let mime = content_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("`content-type` header not found. File type could not be determined.")?;
    let mime_base = mime.split(';').next().unwrap_or(mime).trim().to_ascii_lowercase();
    if mime_base != "application/pdf" {
        return Err("Only PDFs are supported.");
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err("Invalid PDF file signature.");
    }
    Ok(())
}

/// Produces a safe `Content-Disposition` filename from paper metadata (no traversal/quotes/newlines).
pub fn sanitize_download_filename(
    course_code: &str,
    course_name: &str,
    regulation: &str,
    year: i32,
) -> String {
    let raw = format!("{}_{}_{}_{}", course_code, course_name, regulation, year);
    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() {
                '_'
            } else {
                '-'
            }
        })
        .collect();
    let collapsed: String = sanitized
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    let clean = collapsed.trim_matches(|c| c == '-' || c == '_');
    if clean.is_empty() {
        "question_paper.pdf".to_string()
    } else {
        format!("{}.pdf", clean)
    }
}

fn sanitize_storage_message(msg: &str, secret: &str) -> String {
    let mut sanitized = msg.to_string();
    if !secret.is_empty() {
        sanitized = sanitized.replace(secret, "[REDACTED]");
    }
    if let Some(pos) = sanitized.find("Bearer ") {
        let start = pos + "Bearer ".len();
        let end = sanitized[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';'))
            .map(|len| start + len)
            .unwrap_or(sanitized.len());
        if end > start {
            sanitized.replace_range(start..end, "[REDACTED]");
        }
    }
    sanitized
}

/// Server-side HTTP client for private Supabase Storage bucket operations.
#[derive(Clone)]
pub struct SupabaseStorageClient {
    config: SupabaseStorageConfig,
    client: reqwest::Client,
}

impl fmt::Debug for SupabaseStorageClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SupabaseStorageClient")
            .field("config", &self.config)
            .finish()
    }
}

impl SupabaseStorageClient {
    /// Creates a new `SupabaseStorageClient` from configuration.
    pub fn new(config: SupabaseStorageConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs.max(5)))
            .build()
            .unwrap_or_default();
        Self { config, client }
    }

    pub fn bucket(&self) -> &str {
        &self.config.bucket
    }

    fn object_url(&self, object_key: &str) -> String {
        format!(
            "{}/storage/v1/object/{}/{}",
            self.config.url, self.config.bucket, object_key
        )
    }

    /// Uploads raw PDF bytes to the private bucket without overwriting existing objects (`x-upsert: false`).
    pub async fn upload_pdf(&self, object_key: &str, bytes: &[u8]) -> Result<(), StorageError> {
        let clean_key = validate_object_key(object_key)?;
        if !bytes.starts_with(b"%PDF-") {
            return Err(StorageError::InvalidPayload(
                "Refusing to upload non-PDF byte payload".into(),
            ));
        }

        let url = self.object_url(&clean_key);
        let key = self.config.service_role_key();

        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", key))
            .header("apikey", key)
            .header("Content-Type", "application/pdf")
            .header("x-upsert", "false")
            .body(bytes.to_vec())
            .send()
            .await
            .map_err(|e| StorageError::Upstream {
                status: None,
                message: sanitize_storage_message(&e.to_string(), key),
            })?;

        let status = resp.status();
        if status.is_success() {
            tracing::info!(
                bucket = %self.config.bucket,
                object_key = %clean_key,
                bytes = bytes.len(),
                "Uploaded PDF to private Supabase Storage"
            );
            return Ok(());
        }

        let body = resp.text().await.unwrap_or_default();
        let clean_body = sanitize_storage_message(&body, key);
        Err(map_http_storage_error(status, clean_body))
    }

    /// Downloads raw PDF bytes from the private bucket using server-side credentials.
    pub async fn download_pdf(&self, object_key: &str) -> Result<Vec<u8>, StorageError> {
        let clean_key = validate_object_key(object_key)?;
        let url = self.object_url(&clean_key);
        let key = self.config.service_role_key();

        let resp = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", key))
            .header("apikey", key)
            .send()
            .await
            .map_err(|e| StorageError::Upstream {
                status: None,
                message: sanitize_storage_message(&e.to_string(), key),
            })?;

        let status = resp.status();
        if status.is_success() {
            let bytes = resp.bytes().await.map_err(|e| StorageError::Upstream {
                status: Some(status.as_u16()),
                message: sanitize_storage_message(&e.to_string(), key),
            })?;
            return Ok(bytes.to_vec());
        }

        let body = resp.text().await.unwrap_or_default();
        let clean_body = sanitize_storage_message(&body, key);
        Err(map_http_storage_error(status, clean_body))
    }

    /// Deletes an object from the private bucket (treats already-missing objects as `Ok(())`).
    pub async fn delete_pdf(&self, object_key: &str) -> Result<(), StorageError> {
        let clean_key = validate_object_key(object_key)?;
        let url = format!("{}/storage/v1/object/{}", self.config.url, self.config.bucket);
        let key = self.config.service_role_key();

        let resp = self
            .client
            .delete(&url)
            .header("Authorization", format!("Bearer {}", key))
            .header("apikey", key)
            .json(&DeleteObjectsRequest {
                prefixes: vec![clean_key.as_str()],
            })
            .send()
            .await
            .map_err(|e| StorageError::Upstream {
                status: None,
                message: sanitize_storage_message(&e.to_string(), key),
            })?;

        let status = resp.status();
        if status.is_success() || status == reqwest::StatusCode::NOT_FOUND {
            tracing::info!(
                bucket = %self.config.bucket,
                object_key = %clean_key,
                "Deleted PDF object from private Supabase Storage"
            );
            return Ok(());
        }

        let body = resp.text().await.unwrap_or_default();
        let clean_body = sanitize_storage_message(&body, key);
        Err(map_http_storage_error(status, clean_body))
    }

    /// Lists object keys under `prefix` (e.g. `"papers"`) by traversing one folder level (`papers/{id}/...`).
    pub async fn list_objects(&self, prefix: &str) -> Result<Vec<String>, StorageError> {
        #[derive(Serialize)]
        struct ListReq<'a> {
            prefix: &'a str,
            limit: u32,
        }
        #[derive(Deserialize)]
        struct ListEntry {
            name: String,
            id: Option<String>,
        }

        let clean_prefix = prefix.trim_matches('/');
        let url = format!("{}/storage/v1/object/list/{}", self.config.url, self.config.bucket);
        let key = self.config.service_role_key();

        let top_resp = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", key))
            .header("apikey", key)
            .json(&ListReq {
                prefix: clean_prefix,
                limit: 1000,
            })
            .send()
            .await
            .map_err(|e| StorageError::Upstream {
                status: None,
                message: sanitize_storage_message(&e.to_string(), key),
            })?;

        let top_status = top_resp.status();
        if !top_status.is_success() {
            let body = top_resp.text().await.unwrap_or_default();
            return Err(map_http_storage_error(
                top_status,
                sanitize_storage_message(&body, key),
            ));
        }

        let entries: Vec<ListEntry> = top_resp.json().await.map_err(|e| StorageError::Upstream {
            status: None,
            message: sanitize_storage_message(&e.to_string(), key),
        })?;

        let mut keys = Vec::new();
        for entry in entries {
            let joined = if clean_prefix.is_empty() {
                entry.name.clone()
            } else {
                format!("{}/{}", clean_prefix, entry.name)
            };
            if entry.id.is_some() {
                keys.push(joined);
            } else {
                // Folder entry (e.g. `papers/2`); list objects inside it
                let sub_resp = self
                    .client
                    .post(&url)
                    .header("Authorization", format!("Bearer {}", key))
                    .header("apikey", key)
                    .json(&ListReq {
                        prefix: &joined,
                        limit: 1000,
                    })
                    .send()
                    .await
                    .map_err(|e| StorageError::Upstream {
                        status: None,
                        message: sanitize_storage_message(&e.to_string(), key),
                    })?;

                let sub_status = sub_resp.status();
                if !sub_status.is_success() {
                    let body = sub_resp.text().await.unwrap_or_default();
                    return Err(map_http_storage_error(
                        sub_status,
                        sanitize_storage_message(&body, key),
                    ));
                }

                let sub_entries: Vec<ListEntry> =
                    sub_resp.json().await.map_err(|e| StorageError::Upstream {
                        status: None,
                        message: sanitize_storage_message(&e.to_string(), key),
                    })?;

                for sub in sub_entries {
                    if sub.id.is_some() {
                        keys.push(format!("{}/{}", joined, sub.name));
                    }
                }
            }
        }
        Ok(keys)
    }

    /// Queries bucket metadata to confirm bucket existence and private (`public == false`) status.
    pub async fn get_bucket_metadata(&self) -> Result<BucketMetadata, StorageError> {
        let url = format!("{}/storage/v1/bucket/{}", self.config.url, self.config.bucket);
        let key = self.config.service_role_key();

        let resp = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", key))
            .header("apikey", key)
            .send()
            .await
            .map_err(|e| StorageError::Upstream {
                status: None,
                message: sanitize_storage_message(&e.to_string(), key),
            })?;

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(map_http_storage_error(
                status,
                sanitize_storage_message(&body, key),
            ));
        }

        serde_json::from_str::<BucketMetadata>(&body).map_err(|e| StorageError::Upstream {
            status: Some(status.as_u16()),
            message: format!("Failed to parse bucket metadata: {}", e),
        })
    }
}

fn map_http_storage_error(status: reqwest::StatusCode, clean_body: String) -> StorageError {
    let lower = clean_body.to_ascii_lowercase();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return StorageError::Unauthorized(clean_body);
    }
    if status == reqwest::StatusCode::NOT_FOUND
        || (status == reqwest::StatusCode::BAD_REQUEST && lower.contains("not found"))
    {
        return StorageError::NotFound(clean_body);
    }
    if status == reqwest::StatusCode::CONFLICT || lower.contains("already exists") {
        return StorageError::Conflict(clean_body);
    }
    StorageError::Upstream {
        status: Some(status.as_u16()),
        message: clean_body,
    }
}
