//! All endpoint handlers and their response types.
//!
//! All endpoints accept JSON or URL query parameters as the request. The response of each handler is a [`BackendResponse`] serialized as JSON and the return type of the handler function determines the schema of the data sent in the response (if successful)
//!
//! The request format is described

use axum::{
    body::Bytes,
    extract::{Json, Multipart, Path as AxumPath},
    http::{header, StatusCode},
    response::IntoResponse,
    Extension,
};
use color_eyre::eyre::{eyre, ContextCompat, Result};
use http::HeaderMap;
use serde::Serialize;
use tokio::fs;

use std::collections::HashMap;

use axum::extract::{Query, State};
use serde::Deserialize;

use crate::{
    auth::{self, Auth},
    pathutils::PaperCategory,
    qp::{self, AdminDashboardQP, DuplicateClassification, Exam, WithUrl},
    slack::send_slack_message,
    vision::{NormalizedMetadataResult, ProviderExecutionMetadata},
};
use sha2::{Digest, Sha256};

use super::{AppError, BackendResponse, HandlerState};

/// The return type of a handler function. T is the data type returned if the operation was a success
type HandlerReturn<T> = Result<(StatusCode, BackendResponse<T>), AppError>;

/// Healthcheck route. Returns a `Hello World.` message if healthy.
pub async fn healthcheck() -> HandlerReturn<()> {
    Ok(BackendResponse::ok("Hello, World.".into(), ()))
}

/// Fetches all the unapproved papers.
pub async fn get_unapproved(State(state): HandlerState) -> HandlerReturn<Vec<AdminDashboardQP>> {
    let papers = state.db.get_unapproved_papers().await?;

    let papers = papers
        .into_iter()
        .map(|paper| paper.with_url(&state.env_vars))
        .collect::<Result<Vec<qp::AdminDashboardQP>, color_eyre::eyre::Error>>()?;

    Ok(BackendResponse::ok(
        format!("Successfully fetched {} papers.", papers.len()),
        papers,
    ))
}

/// Gets all papers which have been soft-deleted.
pub async fn get_trash(State(state): HandlerState) -> HandlerReturn<Vec<AdminDashboardQP>> {
    let papers = state.db.get_soft_deleted_papers().await?;

    let papers = papers
        .into_iter()
        .map(|paper| paper.with_url(&state.env_vars))
        .collect::<Result<Vec<qp::AdminDashboardQP>, color_eyre::eyre::Error>>()?;

    Ok(BackendResponse::ok(
        format!("Successfully fetched {} papers.", papers.len()),
        papers,
    ))
}

/// Fetches a paper by id.
pub async fn get_paper_details(
    State(state): HandlerState,
    Query(params): Query<HashMap<String, String>>,
) -> HandlerReturn<AdminDashboardQP> {
    if let Some(id) = params.get("id") {
        if let Ok(id) = id.parse::<i32>() {
            let paper = state.db.get_paper_by_id(id).await?;
            let paper_with_url = paper.with_url(&state.env_vars)?;
            Ok(BackendResponse::ok(
                "Successfully fetched the paper.".into(),
                paper_with_url,
            ))
        } else {
            Ok(BackendResponse::error(
                "Invalid `id` URL parameter.".into(),
                StatusCode::BAD_REQUEST,
            ))
        }
    } else {
        Ok(BackendResponse::error(
            "`id` URL parameter is required.".into(),
            StatusCode::BAD_REQUEST,
        ))
    }
}

/// Searches for question papers given a query and optional CBIT domain filters (regulation, branch, semester, exam, academic year).
///
/// # Request Query Parameters
/// * `query`: The query string to search in the question papers (searches course name or code)
/// * `exam` (optional): A comma-separated string of exam types to filter (mid1, mid2, see, supplementary).
/// * `branch` (optional): The department/branch to filter by (e.g. CSE, IT, ECE).
/// * `regulation` (optional): The academic regulation to filter by (e.g. R20, R22).
/// * `semester` (optional): The semester to filter by (1..8, or "odd" / "even").
/// * `academic_year` (optional): The academic year (e.g. 2023-2024).
/// * `year` (optional): Examination calendar year (e.g. 2024).
pub async fn search(
    State(state): HandlerState,
    Query(params): Query<HashMap<String, String>>,
) -> HandlerReturn<Vec<qp::BaseQP>> {
    let clean_param = |key: &str| {
        params.get(key).and_then(|val| {
            let trimmed = val.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("all")
                || trimmed.eq_ignore_ascii_case("undefined")
                || trimmed.eq_ignore_ascii_case("null")
            {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
    };

    let query_str = params
        .get("query")
        .or_else(|| params.get("course"))
        .map(|s| s.trim())
        .unwrap_or("");

    let exam_query_str = params
        .get("exam")
        .map(|value| value.as_str())
        .unwrap_or("");

    let exam_filter = if exam_query_str.is_empty()
        || exam_query_str.eq_ignore_ascii_case("all")
        || exam_query_str.eq_ignore_ascii_case("undefined")
        || exam_query_str.eq_ignore_ascii_case("null")
    {
        Vec::new()
    } else {
        match exam_query_str
            .split(',')
            .filter(|val| !val.trim().is_empty())
            .map(Exam::try_from)
            .collect::<Result<Vec<Exam>, _>>()
        {
            Ok(exams) => exams,
            Err(_) => {
                return Ok(BackendResponse::error(
                    "Invalid `exam` URL parameter.".into(),
                    StatusCode::BAD_REQUEST,
                ));
            }
        }
    };

    let search_params = crate::db::queries::SearchQueryParams {
        exam_filter,
        branch: clean_param("branch").map(|b| qp::normalize_branches(&b)),
        regulation: clean_param("regulation").map(|r| qp::canonicalize_regulation(&r)),
        semester: clean_param("semester"),
        academic_year: clean_param("academic_year"),
        year: clean_param("year").and_then(|y| y.parse::<i32>().ok()),
        session: clean_param("session"),
        exam_set: clean_param("exam_set"),
    };

    let papers = state
        .db
        .search_papers(query_str, &search_params)
        .await?
        .into_iter()
        .map(|paper| paper.with_url(&state.env_vars))
        .collect::<Result<Vec<qp::BaseQP>, color_eyre::eyre::Error>>()?;

    Ok(BackendResponse::ok(
        format!("Successfully fetched {} papers.", papers.len()),
        papers,
    ))
}

#[derive(Deserialize)]
/// The request format for the OAuth endpoint
pub struct OAuthReq {
    code: String,
}

#[derive(Serialize)]
/// The response format for the OAuth endpoint
pub struct OAuthRes {
    token: String,
}

/// Takes a Github OAuth code and returns a JWT auth token to log in a user if authorized
///
/// Request format - [`OAuthReq`]
pub async fn oauth(
    State(state): HandlerState,
    Json(body): Json<OAuthReq>,
) -> HandlerReturn<OAuthRes> {
    if let Some(token) = auth::authenticate_user(&body.code, &state.env_vars).await? {
        Ok(BackendResponse::ok(
            "Successfully authorized the user.".into(),
            OAuthRes { token },
        ))
    } else {
        Ok(BackendResponse::error(
            "Error: User unauthorized.".into(),
            StatusCode::UNAUTHORIZED,
        ))
    }
}

#[derive(Serialize)]
/// The response format for the user profile endpoint
pub struct ProfileRes {
    token: String,
    username: String,
}

/// Returns a user's profile (the JWT and username) if authorized and the token is valid. Can be used to check if the user is logged in.
pub async fn profile(Extension(auth): Extension<Auth>) -> HandlerReturn<ProfileRes> {
    Ok(BackendResponse::ok(
        "Successfully authorized the user.".into(),
        ProfileRes {
            token: auth.jwt,
            username: auth.username,
        },
    ))
}

#[derive(Serialize, Deserialize)]
/// The request format for the paper edit endpoint
pub struct EditReq {
    pub id: i32,
    pub course_code: Option<String>,
    pub course_name: Option<String>,
    pub branch: Option<String>,
    pub regulation: Option<String>,
    pub year: Option<i32>,
    pub academic_year: Option<String>,
    pub semester: Option<String>,
    pub exam: Option<String>,
    pub note: Option<String>,
    pub session: Option<String>,
    pub exam_set: Option<String>,
    pub variant: Option<String>,
    pub approve_status: Option<bool>,
    pub replace: Vec<i32>,
}

/// Paper edit endpoint (for admin dashboard)
/// Takes a JSON request body. The `id` field is required.
/// Other optional fields can be set to change that particular value in the paper.
///
/// Request format - [`EditReq`]
pub async fn edit(
    Extension(auth): Extension<Auth>,
    State(state): HandlerState,
    Json(body): Json<EditReq>,
) -> HandlerReturn<AdminDashboardQP> {
    // Validate exam if provided
    if let Some(ref exam_str) = body.exam {
        if Exam::try_from(exam_str.as_str()).is_err() {
            return Ok(BackendResponse::error(
                format!("Invalid examination category '{}'.", exam_str),
                StatusCode::BAD_REQUEST,
            ));
        }
    }

    // Validate semester if provided
    if let Some(ref sem_str) = body.semester {
        if qp::Semester::try_from(sem_str.as_str()).is_err() {
            return Ok(BackendResponse::error(
                format!("Invalid semester '{}'. Expected 1-8.", sem_str),
                StatusCode::BAD_REQUEST,
            ));
        }
    }

    // Regulation integrity: A paper cannot be approved without a valid assigned regulation
    if body.approve_status == Some(true) {
        let is_reg_valid = if let Some(ref reg) = body.regulation {
            qp::is_valid_regulation(reg)
        } else if let Ok(existing) = state.db.get_paper_by_id(body.id).await {
            qp::is_valid_regulation(&existing.qp.regulation)
        } else {
            false
        };

        if !is_reg_valid {
            return Ok(BackendResponse::error(
                "A question paper cannot be approved without a valid assigned regulation (e.g., R22, R20, R18).".into(),
                StatusCode::BAD_REQUEST,
            ));
        }
    }

    // Edit the database entry
    let (tx, old_filelink, new_qp) = match state
        .db
        .edit_paper(body, &auth.username, &state.env_vars)
        .await
    {
        Ok(res) => res,
        Err(e) => {
            let err_str = e.to_string();
            if err_str.contains("contradicts subject catalogue")
                || err_str.contains("not eligible for subject")
                || err_str.contains("incomplete branch mapping")
            {
                return Ok(BackendResponse::error(err_str, StatusCode::BAD_REQUEST));
            }
            return Err(e.into());
        }
    };

    // Copy the actual file
    let old_filepath = state.env_vars.paths.get_path_from_slug(&old_filelink);
    let new_filepath = state.env_vars.paths.get_path_from_slug(&new_qp.qp.filelink);

    if old_filepath != new_filepath {
        if let Err(e) = fs::copy(old_filepath, new_filepath).await {
            tracing::error!("Error copying file: {}", e);

            tx.rollback().await?;
            Ok(BackendResponse::error(
                "Error copying question paper file.".into(),
                StatusCode::INTERNAL_SERVER_ERROR,
            ))
        } else {
            // Commit the transaction
            tx.commit().await?;

            Ok(BackendResponse::ok(
                "Successfully updated paper details.".into(),
                new_qp.with_url(&state.env_vars)?,
            ))
        }
    } else {
        // Commit the transaction
        tx.commit().await?;
        Ok(BackendResponse::ok(
            "Successfully updated paper details.".into(),
            new_qp.with_url(&state.env_vars)?,
        ))
    }
}

#[derive(Serialize, Deserialize)]
/// The details for an uploaded question paper file
pub struct FileDetails {
    pub course_code: String,
    pub course_name: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub regulation: String,
    pub year: i32,
    #[serde(default)]
    pub academic_year: String,
    pub exam: String,
    pub semester: String,
    pub filename: String,
    pub note: String,
    #[serde(default)]
    pub file_hash: String,
    #[serde(default)]
    pub session: String,
    #[serde(default)]
    pub exam_set: String,
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub subject_id: Option<i32>,
}

/// 10 MiB file size limit
const FILE_SIZE_LIMIT: usize = 10 << 20;
#[derive(Serialize)]
/// The status of an uploaded question paper file
pub struct UploadStatus {
    /// The filename
    filename: String,
    /// Whether the file was successfully uploaded
    status: &'static str,
    /// A message describing the status
    message: String,
    /// Duplicate classification result if collision or variant detected
    pub duplicate_classification: Option<DuplicateClassification>,
}

impl UploadStatus {
    fn ok(filename: String, message: String, duplicate_classification: Option<DuplicateClassification>) -> Self {
        Self {
            filename,
            status: "success",
            message,
            duplicate_classification,
        }
    }

    fn error(filename: String, message: String) -> Self {
        Self {
            filename,
            status: "error",
            message,
            duplicate_classification: None,
        }
    }
}

/// Uploads question papers to the server
///
/// Request format - Multipart form with a `file_details` field of the format [`FileDetails`]
pub async fn upload(
    State(state): HandlerState,
    mut multipart: Multipart,
) -> HandlerReturn<Vec<UploadStatus>> {
    let mut files = Vec::<(HeaderMap, Bytes)>::new();
    let mut file_details: String = "".into();

    while let Some(field) = multipart.next_field().await? {
        let name = field
            .name()
            .ok_or(eyre!("Error parsing file upload multipart field."))?
            .to_string();

        if name == "files" {
            files.push((field.headers().clone(), field.bytes().await?));
        } else if name == "file_details" {
            if file_details.is_empty() {
                file_details = field.text().await?;
            } else {
                return Ok(BackendResponse::error(
                    "Error: Multiple `file_details` fields found.".into(),
                    StatusCode::BAD_REQUEST,
                ));
            }
        }
    }

    let files = files;
    let file_details: Vec<FileDetails> = serde_json::from_str(&file_details)?;

    if files.len() > state.env_vars.max_upload_limit {
        return Ok(BackendResponse::error(
            format!(
                "Only upto {} files can be uploaded. Found {}.",
                state.env_vars.max_upload_limit,
                files.len()
            ),
            StatusCode::BAD_REQUEST,
        ));
    }

    if files.len() != file_details.len() {
        return Ok(BackendResponse::error(
            "Error: Number of files and file details array length do not match.".into(),
            StatusCode::BAD_REQUEST,
        ));
    }

    let files_iter = files.into_iter().zip(file_details.into_iter());
    let mut upload_statuses = Vec::<UploadStatus>::new();

    for ((file_headers, file_data), details) in files_iter {
        let filename = details.filename.clone();

        if file_data.len() > FILE_SIZE_LIMIT {
            upload_statuses.push(UploadStatus::error(
                filename,
                format!(
                    "File size too big. Only files upto {} MiB are allowed.",
                    FILE_SIZE_LIMIT >> 20
                ),
            ));
            continue;
        }

        let content_type_str = file_headers
            .get("content-type")
            .and_then(|v| v.to_str().ok());
        if let Err(msg) = crate::storage::validate_pdf_payload(content_type_str, &file_data) {
            upload_statuses.push(UploadStatus::error(filename, msg.into()));
            continue;
        }

        let mut details = details;

        // Regulation integrity: regulation is required for all new CBIT uploads
        if !qp::is_valid_regulation(&details.regulation) {
            upload_statuses.push(UploadStatus::error(
                filename,
                "Regulation is mandatory (e.g. R22, R20, R18).".into(),
            ));
            continue;
        }
        details.regulation = qp::canonicalize_regulation(&details.regulation);

        // Validate and normalize canonical exam type
        let parsed_exam = match Exam::try_from(details.exam.as_str()) {
            Ok(e) => e,
            Err(e) => {
                upload_statuses.push(UploadStatus::error(
                    filename,
                    format!("Invalid examination category: {}", e),
                ));
                continue;
            }
        };
        details.exam = String::from(&parsed_exam);

        // Validate and normalize semester
        let parsed_sem = match qp::Semester::try_from(details.semester.as_str()) {
            Ok(s) => s,
            Err(e) => {
                upload_statuses.push(UploadStatus::error(
                    filename,
                    format!("Invalid semester: {}", e),
                ));
                continue;
            }
        };
        details.semester = String::from(&parsed_sem);

        // Normalize branch into canonical deduplicated list
        details.branch = qp::normalize_branches(&details.branch);

        // Subject catalogue lookup and validation
        if let Ok(Some(cat_subject)) = state.db.get_subject_by_code_and_regulation(&details.course_code, &details.regulation).await {
            if let Err(err) = qp::validate_catalogue_subject(&cat_subject, &details.semester, &details.branch) {
                upload_statuses.push(UploadStatus::error(filename, err.to_string()));
                continue;
            }
            details.subject_id = Some(cat_subject.id);
        } else {
            // Uncatalogued subject or elective: preserve with subject_id = None
            details.subject_id = None;
        }

        // Server-side SHA-256 calculation directly from uploaded bytes
        let mut hasher = Sha256::new();
        hasher.update(&file_data);
        let computed_hash = format!("{:x}", hasher.finalize());
        details.file_hash = computed_hash.clone();

        // Check for duplicate file or academic collision
        let existing_by_hash = state.db.get_paper_by_hash(&computed_hash).await.unwrap_or(None);
        let (classification, upload_msg) = if let Some(ref existing) = existing_by_hash {
            let cls = DuplicateClassification::classify(
                &computed_hash,
                true,
                &details.course_code,
                &details.regulation,
                details.year,
                &details.semester,
                &details.exam,
                &details.session,
                &details.exam_set,
                &details.variant,
                &existing.qp,
            );
            let msg = match cls {
                DuplicateClassification::ConfirmedFileDuplicate => {
                    format!("Confirmed file duplicate of existing paper #{} (identical PDF file). Retained for admin moderation.", existing.qp.id)
                }
                DuplicateClassification::MetadataConflict => {
                    format!("Metadata conflict detected: identical PDF file already exists as paper #{}, but with conflicting academic metadata. Retained for admin moderation.", existing.qp.id)
                }
                _ => "Successfully uploaded paper.".into(),
            };
            (cls, msg)
        } else {
            let similar_papers = state
                .db
                .get_similar_papers(
                    &details.course_code,
                    Some(&details.regulation),
                    if details.branch.is_empty() { None } else { Some(&details.branch) },
                    Some(details.year),
                    Some(&details.semester),
                    Some(&details.exam),
                )
                .await
                .unwrap_or_default();

            if let Some(first_similar) = similar_papers.first() {
                let cls = DuplicateClassification::classify(
                    &computed_hash,
                    true,
                    &details.course_code,
                    &details.regulation,
                    details.year,
                    &details.semester,
                    &details.exam,
                    &details.session,
                    &details.exam_set,
                    &details.variant,
                    &first_similar.qp,
                );
                let msg = match cls {
                    DuplicateClassification::DistinctVariant => {
                        format!("Uploaded distinct examination variant (matches academic metadata of paper #{}, distinct set/session).", first_similar.qp.id)
                    }
                    DuplicateClassification::PossibleAcademicDuplicate => {
                        format!("Possible academic duplicate of paper #{} (matching academic metadata, different PDF file). Flagged for moderation.", first_similar.qp.id)
                    }
                    _ => "Successfully uploaded paper.".into(),
                };
                (cls, msg)
            } else {
                (DuplicateClassification::None, "Successfully uploaded paper.".into())
            }
        };

        // Insert the db entry
        let (mut tx, id) = state.db.insert_new_uploaded_qp(details).await?;

        if let Some(ref storage) = state.storage {
            let object_key = match crate::storage::build_object_key(id, &computed_hash) {
                Ok(k) => k,
                Err(err) => {
                    let _ = tx.rollback().await;
                    tracing::error!(paper_id = id, error = %err, "Failed to build Supabase object key");
                    upload_statuses.push(UploadStatus::error(
                        filename,
                        "Error preparing storage key.".into(),
                    ));
                    continue;
                }
            };

            if state
                .db
                .update_filelink(&mut tx, id, &object_key)
                .await
                .is_err()
            {
                let _ = tx.rollback().await;
                upload_statuses.push(UploadStatus::error(
                    filename,
                    "Error updating the filelink".into(),
                ));
                continue;
            }

            if let Err(err) = storage.upload_pdf(&object_key, &file_data).await {
                let _ = tx.rollback().await;
                tracing::error!(
                    paper_id = id,
                    object_key = %object_key,
                    error = %err,
                    "Supabase Storage upload failed; rolled back DB transaction"
                );
                upload_statuses.push(UploadStatus::error(
                    filename,
                    "Error uploading PDF to persistent storage.".into(),
                ));
                continue;
            }

            if tx.commit().await.is_ok() {
                upload_statuses.push(UploadStatus::ok(
                    filename,
                    upload_msg,
                    Some(classification),
                ));
                continue;
            } else {
                // Compensating cleanup: remove newly uploaded object so no orphan remains in Storage
                if let Err(cleanup_err) = storage.delete_pdf(&object_key).await {
                    tracing::error!(
                        paper_id = id,
                        object_key = %object_key,
                        error = %cleanup_err,
                        "Failed compensating cleanup in Supabase Storage after DB commit failure"
                    );
                }
                upload_statuses.push(UploadStatus::error(
                    filename,
                    "Error: Database transaction failed.".into(),
                ));
                continue;
            }
        } else {
            // Local filesystem fallback when Supabase Storage is not configured
            let filelink_slug = state
                .env_vars
                .paths
                .get_slug(&format!("{}.pdf", id), PaperCategory::Unapproved);

            if state
                .db
                .update_filelink(&mut tx, id, &filelink_slug)
                .await
                .is_ok()
            {
                let filepath = state.env_vars.paths.get_path_from_slug(&filelink_slug);

                if fs::write(&filepath, file_data).await.is_ok() {
                    if tx.commit().await.is_ok() {
                        upload_statuses.push(UploadStatus::ok(
                            filename,
                            upload_msg,
                            Some(classification),
                        ));
                        continue;
                    } else {
                        let _ = fs::remove_file(filepath).await;
                        upload_statuses.push(UploadStatus::error(
                            filename,
                            "Error: Database transaction failed.".into(),
                        ));
                        continue;
                    }
                } else {
                    tx.rollback().await?;
                }
            } else {
                tx.rollback().await?;

                upload_statuses.push(UploadStatus::error(
                    filename,
                    "Error updating the filelink".into(),
                ));
                continue;
            }
        }

        upload_statuses.push(UploadStatus::error(filename,
            "THIS SHOULD NEVER HAPPEN. REPORT IMMEDIATELY. ~~ALSO THIS WOULDN'T HAPPEN IF RUST HAD STABLE ASYNC CLOSURES.~~ CORRECTION: ASYNC CLOSURES ARE STABLE. THE ALTERNATIVE IS INSANE. THIS IS BETTER.".into()));
    }

    let total_count = state.db.get_unapproved_papers_count().await?;
    let count = upload_statuses.len();
    let message = format!(
        "🔔 {} uploaded to CBIT Archive!\n\nTotal Unapproved papers: *{}*",
        if count == 1 {
            "A new paper was".into()
        } else {
            format!("{} new papers were", count)
        },
        total_count
    );

    let _ = send_slack_message(&state.env_vars.slack_webhook_url, &message).await;

    Ok(BackendResponse::ok(
        format!("Successfully processed {} files", upload_statuses.len()),
        upload_statuses,
    ))
}

#[derive(Deserialize)]
/// The request format for the delete endpoint
pub struct DeleteReq {
    id: i32,
}

/// (Soft) Deletes a given paper from the Admin queue and cleans up its unreferenced Storage/local file.
///
/// Request format - [`DeleteReq`]
pub async fn delete(State(state): HandlerState, Json(body): Json<DeleteReq>) -> HandlerReturn<()> {
    let paper = match state.db.get_paper_by_id(body.id).await {
        Ok(p) => p,
        _ => {
            return Ok(BackendResponse::error(
                "No paper was changed. Either the paper does not exist, or is already deleted.".into(),
                StatusCode::BAD_REQUEST,
            ));
        }
    };

    let filelink = paper.qp.filelink.clone();
    let remaining_active_refs = if filelink.trim().is_empty() {
        1
    } else {
        state
            .db
            .count_active_papers_by_filelink_excluding_id(&filelink, body.id)
            .await?
    };

    let Some(tx) = state.db.soft_delete_tx(body.id).await? else {
        return Ok(BackendResponse::error(
            "No paper was changed. Either the paper does not exist, or is already deleted.".into(),
            StatusCode::BAD_REQUEST,
        ));
    };

    if remaining_active_refs == 0 {
        if crate::storage::is_supabase_object_key(&filelink) {
            if let Some(ref storage) = state.storage {
                if let Err(err) = storage.delete_pdf(&filelink).await {
                    let _ = tx.rollback().await;
                    tracing::error!(
                        paper_id = body.id,
                        object_key = %filelink,
                        error = %err,
                        "Aborted Admin queue deletion because Supabase Storage cleanup failed"
                    );
                    return Ok(BackendResponse::error(
                        format!(
                            "Failed to delete paper PDF from Supabase Storage ({}): {}",
                            filelink, err
                        ),
                        StatusCode::BAD_GATEWAY,
                    ));
                }
            } else {
                let _ = tx.rollback().await;
                return Ok(BackendResponse::error(
                    "Supabase Storage is not configured; cannot delete cloud PDF object.".into(),
                    StatusCode::SERVICE_UNAVAILABLE,
                ));
            }
        } else if !filelink.trim().is_empty() {
            let filepath = state.env_vars.paths.get_path_from_slug(&filelink);
            if filepath.exists() {
                if let Err(err) = fs::remove_file(&filepath).await {
                    let _ = tx.rollback().await;
                    tracing::error!(
                        paper_id = body.id,
                        filepath = %filepath.display(),
                        error = %err,
                        "Aborted Admin queue deletion because local file removal failed"
                    );
                    return Ok(BackendResponse::error(
                        format!("Failed to delete local PDF file: {}", err),
                        StatusCode::INTERNAL_SERVER_ERROR,
                    ));
                }
            }
        }
    } else {
        tracing::info!(
            paper_id = body.id,
            object_key = %filelink,
            remaining_active_refs = remaining_active_refs,
            "Skipped storage deletion because other active records still reference this object"
        );
    }

    if let Err(err) = tx.commit().await {
        tracing::error!(
            paper_id = body.id,
            error = %err,
            "Failed to commit Admin queue deletion transaction"
        );
        return Ok(BackendResponse::error(
            "Error committing the deletion transaction.".into(),
            StatusCode::INTERNAL_SERVER_ERROR,
        ));
    }

    Ok(BackendResponse::ok(
        "Successfully deleted the paper.".into(),
        (),
    ))
}

#[derive(Deserialize)]
/// The request format for the hard delete endpoint
pub struct HardDeleteReq {
    ids: Vec<i32>,
}

#[derive(Serialize)]
/// The status of a paper to be deleted
pub struct DeleteStatus {
    id: i32,
    status: &'static str,
    message: &'static str,
}

impl DeleteStatus {
    fn ok(id: i32) -> Self {
        Self {
            id,
            status: "success",
            message: "Successfully hard deleted the paper.",
        }
    }

    fn error(id: i32, message: &'static str) -> Self {
        Self {
            id,
            status: "error",
            message,
        }
    }
}

/// Hard deletes papers from a list of ids.
///
/// Request format - [`HardDeleteReq`]
pub async fn hard_delete(
    State(state): HandlerState,
    Json(body): Json<HardDeleteReq>,
) -> HandlerReturn<Vec<DeleteStatus>> {
    let mut delete_statuses = Vec::<DeleteStatus>::new();
    let mut deleted_count = 0;
    for id in body.ids {
        if let Ok(paper) = state.db.get_paper_by_id(id).await {
            let remaining_refs = state
                .db
                .count_papers_by_filelink_excluding_id(&paper.qp.filelink, id)
                .await
                .unwrap_or(1);

            if crate::storage::is_supabase_object_key(&paper.qp.filelink) {
                let tx = state.db.hard_delete(id).await?;

                if remaining_refs == 0 {
                    if let Some(ref storage) = state.storage {
                        if let Err(err) = storage.delete_pdf(&paper.qp.filelink).await {
                            let _ = tx.rollback().await;
                            tracing::error!(
                                paper_id = id,
                                object_key = %paper.qp.filelink,
                                error = %err,
                                "Rolled back hard delete because Supabase Storage object deletion failed"
                            );
                            delete_statuses
                                .push(DeleteStatus::error(id, "Failed to delete file from storage."));
                            continue;
                        }
                    } else {
                        let _ = tx.rollback().await;
                        delete_statuses
                            .push(DeleteStatus::error(id, "Storage client is not configured."));
                        continue;
                    }
                } else {
                    tracing::info!(
                        paper_id = id,
                        object_key = %paper.qp.filelink,
                        remaining_refs = remaining_refs,
                        "Skipped Supabase Storage deletion because other records still reference this object"
                    );
                }

                if tx.commit().await.is_err() {
                    delete_statuses
                        .push(DeleteStatus::error(id, "Error committing the transaction."));
                    continue;
                }

                delete_statuses.push(DeleteStatus::ok(id));
                deleted_count += 1;
            } else {
                let tx = state.db.hard_delete(id).await?;
                let filepath = state.env_vars.paths.get_path_from_slug(&paper.qp.filelink);
                let remove_ok = if remaining_refs == 0 && filepath.exists() {
                    fs::remove_file(&filepath).await.is_ok()
                } else {
                    true
                };
                if remove_ok {
                    if tx.commit().await.is_ok() {
                        delete_statuses.push(DeleteStatus::ok(id));
                        deleted_count += 1;
                    } else {
                        delete_statuses
                            .push(DeleteStatus::error(id, "Error committing the transaction."));
                    }
                } else {
                    tx.rollback().await?;
                    delete_statuses.push(DeleteStatus::error(id, "Failed to delete file."));
                }
            }
        }
    }

    let message = if deleted_count > 0 {
        format!("Successfully hard deleted {} papers.", deleted_count)
    } else {
        "No papers were deleted.".into()
    };

    Ok(BackendResponse::ok(message, delete_statuses))
}

#[derive(Serialize)]
/// Dry-run report of orphaned Supabase Storage objects under `papers/`.
pub struct StorageOrphanReport {
    total_storage_objects: usize,
    active_db_references: usize,
    orphaned_objects: Vec<String>,
}

/// Admin-only dry-run endpoint that compares Supabase Storage objects under `papers/`
/// against active (`is_deleted = false`) database `filelink` references without deleting anything.
pub async fn get_storage_orphans(State(state): HandlerState) -> HandlerReturn<StorageOrphanReport> {
    let Some(ref storage) = state.storage else {
        return Ok(BackendResponse::error(
            "Supabase Storage is not configured.".into(),
            StatusCode::SERVICE_UNAVAILABLE,
        ));
    };

    let storage_keys = storage.list_objects("papers").await.map_err(|e| {
        color_eyre::eyre::eyre!("Failed to list Supabase Storage objects: {}", e)
    })?;
    let active_links: std::collections::HashSet<String> =
        state.db.get_active_filelinks().await?.into_iter().collect();

    let orphaned_objects: Vec<String> = storage_keys
        .iter()
        .filter(|k| !active_links.contains(*k))
        .cloned()
        .collect();

    Ok(BackendResponse::ok(
        format!("Found {} orphaned storage object(s).", orphaned_objects.len()),
        StorageOrphanReport {
            total_storage_objects: storage_keys.len(),
            active_db_references: active_links.len(),
            orphaned_objects,
        },
    ))
}

#[derive(Deserialize)]
/// Request format for confirmed orphan cleanup.
pub struct OrphanCleanupReq {
    confirm: bool,
    object_keys: Option<Vec<String>>,
}

#[derive(Serialize)]
/// Result of confirmed orphan cleanup.
pub struct OrphanCleanupResult {
    deleted: Vec<String>,
    skipped_referenced: Vec<String>,
    failed: Vec<String>,
}

/// Admin-only endpoint to clean up orphaned Supabase Storage objects.
/// Requires `confirm: true` and re-verifies each object has zero active DB references before deleting.
pub async fn cleanup_storage_orphans(
    State(state): HandlerState,
    Json(body): Json<OrphanCleanupReq>,
) -> HandlerReturn<OrphanCleanupResult> {
    if !body.confirm {
        return Ok(BackendResponse::error(
            "Explicit confirmation (`confirm: true`) is required before deleting orphaned objects."
                .into(),
            StatusCode::BAD_REQUEST,
        ));
    }

    let Some(ref storage) = state.storage else {
        return Ok(BackendResponse::error(
            "Supabase Storage is not configured.".into(),
            StatusCode::SERVICE_UNAVAILABLE,
        ));
    };

    let candidates = match body.object_keys {
        Some(keys) => keys,
        None => storage.list_objects("papers").await.map_err(|e| {
            color_eyre::eyre::eyre!("Failed to list Supabase Storage objects: {}", e)
        })?,
    };

    let active_links: std::collections::HashSet<String> =
        state.db.get_active_filelinks().await?.into_iter().collect();

    let mut deleted = Vec::new();
    let mut skipped_referenced = Vec::new();
    let mut failed = Vec::new();

    for key in candidates {
        if !crate::storage::is_supabase_object_key(&key) || active_links.contains(&key) {
            skipped_referenced.push(key);
            continue;
        }
        match storage.delete_pdf(&key).await {
            Ok(()) => deleted.push(key),
            Err(err) => {
                tracing::error!(object_key = %key, error = %err, "Failed to delete orphaned storage object");
                failed.push(key);
            }
        }
    }

    Ok(BackendResponse::ok(
        format!("Cleaned up {} orphaned storage object(s).", deleted.len()),
        OrphanCleanupResult {
            deleted,
            skipped_referenced,
            failed,
        },
    ))
}

/// Fetches all question papers that match one or more properties specified.
/// In CBIT, matching is regulation-aware so papers under different regulations are not considered duplicates.
///
/// # Request Query Parameters
/// * `course_code`: The course code of the question paper. (required)
/// * `regulation` (optional): The academic regulation (R20, R22, etc.)
/// * `year` (optional): The exam year of the question paper.
/// * `semester` (optional): The semester (1..8)
/// * `exam` (optional): The exam field (mid1, mid2, see, supplementary)
pub async fn similar(
    State(state): HandlerState,
    Query(body): Query<HashMap<String, String>>,
) -> HandlerReturn<Vec<AdminDashboardQP>> {
    if !body.contains_key("course_code") {
        return Ok(BackendResponse::error(
            "Error: `course_code` is required.".into(),
            StatusCode::BAD_REQUEST,
        ));
    }

    let course_code = body.get("course_code").context("Expected course code.")?;
    let regulation_canonical = body.get("regulation").map(|r| qp::canonicalize_regulation(r));
    let regulation = regulation_canonical.as_ref();
    let branch_normalized = body.get("branch").map(|b| qp::normalize_branches(b));
    let branch = branch_normalized.as_ref();
    let year = body.get("year").map(|y| y.parse::<i32>()).transpose()?;
    let semester = body.get("semester");
    let exam = body.get("exam");
    let session = body.get("session").cloned().unwrap_or_default();
    let exam_set = body.get("exam_set").cloned().unwrap_or_default();
    let variant = body.get("variant").cloned().unwrap_or_default();
    let paper_id = body.get("id").and_then(|id_str| id_str.parse::<i32>().ok());

    // Security: Never trust client-supplied file_hash as authoritative proof of file identity.
    // If paper_id is supplied, resolve the authoritative stored hash from the database.
    // If no paper_id is supplied, client-supplied hashes are untrusted and cannot independently
    // establish CONFIRMED_FILE_DUPLICATE.
    let (trusted_hash, hash_trusted) = if let Some(id) = paper_id {
        if let Ok(existing_paper) = state.db.get_paper_by_id(id).await {
            (existing_paper.qp.file_hash, true)
        } else {
            ("".to_string(), false)
        }
    } else {
        ("".to_string(), false)
    };

    let mut papers = state
        .db
        .get_similar_papers(course_code, regulation, branch, year, semester, exam)
        .await?;

    // If a verified, trusted file_hash exists, ensure the paper with that hash is included for duplicate evaluation
    if hash_trusted && !trusted_hash.is_empty() {
        if let Ok(Some(by_hash)) = state.db.get_paper_by_hash(&trusted_hash).await {
            if !papers.iter().any(|p| p.qp.id == by_hash.qp.id) {
                papers.push(by_hash);
            }
        }
    }

    // Filter out the paper itself if inspecting an existing paper ID
    if let Some(id) = paper_id {
        papers.retain(|p| p.qp.id != id);
    }

    let papers_with_classification = papers
        .into_iter()
        .map(|mut paper| {
            let cls = DuplicateClassification::classify(
                &trusted_hash,
                hash_trusted,
                course_code,
                regulation.map(|s| s.as_str()).unwrap_or(""),
                year.unwrap_or(0),
                semester.map(|s| s.as_str()).unwrap_or(""),
                exam.map(|s| s.as_str()).unwrap_or(""),
                &session,
                &exam_set,
                &variant,
                &paper.qp,
            );
            paper.qp.duplicate_classification = Some(cls);
            paper.with_url(&state.env_vars)
        })
        .collect::<Result<Vec<AdminDashboardQP>>>()?;

    Ok(BackendResponse::ok(
        format!("Found {} similar papers.", papers_with_classification.len()),
        papers_with_classification,
    ))
}

/// Serves a PDF stored in the private Supabase Storage bucket through the backend.
///
/// Never exposes direct Supabase URLs or credentials to the frontend.
pub async fn serve_supabase_pdf(
    State(state): HandlerState,
    AxumPath((id, object_file)): AxumPath<(i32, String)>,
) -> impl IntoResponse {
    let raw_key = format!("papers/{}/{}", id, object_file);
    let object_key = match crate::storage::validate_object_key(&raw_key) {
        Ok(k) => k,
        Err(_) => {
            return (StatusCode::BAD_REQUEST, "Invalid paper object path").into_response();
        }
    };

    let Some(ref storage) = state.storage else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Persistent PDF storage is not configured",
        )
            .into_response();
    };

    let paper = match state.db.get_paper_by_id(id).await {
        Ok(p) => p,
        Err(_) => {
            return (StatusCode::NOT_FOUND, "Question paper not found").into_response();
        }
    };

    if paper.qp.filelink != object_key {
        return (StatusCode::NOT_FOUND, "Question paper object not found").into_response();
    }

    match storage.download_pdf(&object_key).await {
        Ok(bytes) => {
            let filename = crate::storage::sanitize_download_filename(
                &paper.qp.course_code,
                &paper.qp.course_name,
                &paper.qp.regulation,
                paper.qp.year,
            );
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("application/pdf"),
            );
            if let Ok(disp) = header::HeaderValue::from_str(&format!(
                "inline; filename=\"{}\"",
                filename
            )) {
                headers.insert(header::CONTENT_DISPOSITION, disp);
            }
            headers.insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("private, max-age=300"),
            );
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                header::HeaderValue::from_static("nosniff"),
            );
            (StatusCode::OK, headers, bytes).into_response()
        }
        Err(crate::storage::StorageError::NotFound(_)) => {
            tracing::warn!(
                paper_id = id,
                object_key = %object_key,
                "PDF object missing from Supabase Storage"
            );
            (StatusCode::NOT_FOUND, "Question paper file not found").into_response()
        }
        Err(err) => {
            tracing::error!(
                paper_id = id,
                object_key = %object_key,
                error = %err,
                "Failed to retrieve PDF from Supabase Storage"
            );
            (
                StatusCode::BAD_GATEWAY,
                "Failed to retrieve PDF from storage",
            )
                .into_response()
        }
    }
}

#[derive(Serialize)]
pub struct Stats {
    total_papers: i64,
    total_courses: i64,
}

/// Get statistics about the database
pub async fn get_stats(State(state): HandlerState) -> HandlerReturn<Stats> {
    let total_papers = state.db.get_approved_count().await?;
    let total_courses = state.db.get_total_courses_count().await?;
    Ok(BackendResponse::ok(format!("Found {} papers.", total_papers), Stats { total_papers, total_courses }))
}

#[derive(Serialize)]
pub struct RegulationOption {
    pub value: String,
    pub title: String,
}

fn parse_reg_key(s: &str) -> (Option<u32>, String) {
    let trimmed = s.trim();
    let without_r = if trimmed.starts_with('R') || trimmed.starts_with('r') {
        &trimmed[1..]
    } else {
        trimmed
    };

    let digits: String = without_r.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        if let Ok(num) = digits.parse::<u32>() {
            let suffix = without_r[digits.len()..].to_uppercase();
            return (Some(num), suffix);
        }
    }
    (None, trimmed.to_uppercase())
}

pub fn sort_regulations(regs: &mut [String]) {
    regs.sort_by(|a, b| {
        let (num_a, suffix_a) = parse_reg_key(a);
        let (num_b, suffix_b) = parse_reg_key(b);

        match (num_a, num_b) {
            (Some(na), Some(nb)) => {
                if na != nb {
                    nb.cmp(&na) // Descending numeric order: R25 before R22 before R20
                } else {
                    suffix_a.cmp(&suffix_b) // Base regulation first, then variants: R22 before R22A
                }
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.to_uppercase().cmp(&b.to_uppercase()),
        }
    });
}

/// Returns the distinct regulations present on approved question papers in the archive.
pub async fn get_regulations(State(state): HandlerState) -> HandlerReturn<Vec<RegulationOption>> {
    let raw_regs: Vec<String> = state
        .db
        .get_distinct_regulations()
        .await
        .unwrap_or_default();

    // Deduplicate case-insensitively while preserving trimmed representation
    let mut unique_regs: Vec<String> = Vec::new();
    for r in raw_regs {
        let trimmed = r.trim().to_string();
        if !trimmed.is_empty()
            && !unique_regs.iter().any(|existing| existing.eq_ignore_ascii_case(&trimmed))
        {
            unique_regs.push(trimmed);
        }
    }

    sort_regulations(&mut unique_regs);

    let items: Vec<RegulationOption> = unique_regs
        .into_iter()
        .map(|code| RegulationOption {
            title: code.clone(),
            value: code,
        })
        .collect();

    Ok(BackendResponse::ok("Retrieved regulations.".into(), items))
}

/// Machine-readable vision extraction result data.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum VisionExtractData {
    Success {
        metadata: NormalizedMetadataResult,
        execution: ProviderExecutionMetadata,
    },
    VisionUnavailable {
        reason: String,
    },
}

/// Vision OCR extraction endpoint.
///
/// Accepts a single PDF file in multipart form data (field `file`, `pdf`, or `files`).
/// Validates MIME type, file size limit (10 MiB), and PDF syntax.
/// Renders page 1 only and dispatches to the configured VisionProviderManager.
/// If vision is disabled or no providers have API keys, returns `vision_unavailable`.
/// Never writes to disk, never modifies database records.
pub async fn vision_extract(
    State(state): HandlerState,
    mut multipart: Multipart,
) -> HandlerReturn<VisionExtractData> {
    let mut pdf_file: Option<(HeaderMap, Bytes)> = None;

    while let Some(field) = multipart.next_field().await? {
        let name = field
            .name()
            .ok_or(eyre!("Error parsing multipart field name."))?
            .to_string();

        if name == "file" || name == "pdf" || name == "files" {
            if pdf_file.is_some() {
                return Ok(BackendResponse::custom(
                    "error",
                    "Only one PDF file can be extracted per request.".to_string(),
                    None,
                    StatusCode::BAD_REQUEST,
                ));
            }
            pdf_file = Some((field.headers().clone(), field.bytes().await?));
        }
    }

    let (headers, bytes) = match pdf_file {
        Some(f) => f,
        None => {
            return Ok(BackendResponse::custom(
                "error",
                "Missing 'file' field in multipart form data.".to_string(),
                None,
                StatusCode::BAD_REQUEST,
            ));
        }
    };

    if bytes.len() > FILE_SIZE_LIMIT {
        return Ok(BackendResponse::custom(
            "error",
            format!(
                "File size too big. Only files up to {} MiB are allowed.",
                FILE_SIZE_LIMIT >> 20
            ),
            None,
            StatusCode::PAYLOAD_TOO_LARGE,
        ));
    }

    if let Some(content_type) = headers.get("content-type") {
        let ct_str = content_type.to_str().unwrap_or("");
        if !ct_str.is_empty()
            && !ct_str.starts_with("application/pdf")
            && ct_str != "application/octet-stream"
        {
            return Ok(BackendResponse::custom(
                "error",
                "Only PDF files are supported.".to_string(),
                None,
                StatusCode::BAD_REQUEST,
            ));
        }
    }

    if bytes.len() < 5 || !bytes.starts_with(b"%PDF-") {
        return Ok(BackendResponse::custom(
            "error",
            "Corrupt or invalid PDF file (missing %PDF- header).".to_string(),
            None,
            StatusCode::UNPROCESSABLE_ENTITY,
        ));
    }

    let candidates = state.vision_manager.select_candidate_providers().await;
    if candidates.is_empty() {
        let reason = if !state.vision_manager.config().enabled {
            "Vision OCR globally disabled".to_string()
        } else {
            "No active vision AI providers configured with valid API keys".to_string()
        };
        return Ok(BackendResponse::custom(
            "vision_unavailable",
            format!("Vision AI extraction is unavailable: {reason}"),
            Some(VisionExtractData::VisionUnavailable { reason }),
            StatusCode::OK,
        ));
    }

    let prep_config = state.vision_manager.config().preprocessing.clone();
    let image_input = match crate::vision::preprocessing::render_first_page_to_image(&bytes, Some(&prep_config)) {
        Ok(img) => img,
        Err(err) => {
            tracing::warn!("Failed to render PDF page 1: {:?}", err);
            return Ok(BackendResponse::custom(
                "error",
                format!("Failed to render PDF first page: {err}"),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
            ));
        }
    };

    match state.vision_manager.extract_metadata(&image_input).await {
        Ok(result) => {
            let execution = result.provider_metadata.clone().unwrap_or(ProviderExecutionMetadata {
                provider_id: "unknown".to_string(),
                model_name: "unknown".to_string(),
                duration_ms: 0,
                attempts: 1,
            });
            Ok(BackendResponse::ok(
                "Metadata extracted successfully".to_string(),
                VisionExtractData::Success {
                    metadata: result,
                    execution,
                },
            ))
        }
        Err(failover_error) => {
            tracing::warn!("Vision extraction failed across all providers: {}", failover_error);
            let reason = format!("All vision providers failed: {}", failover_error);
            Ok(BackendResponse::custom(
                "vision_unavailable",
                format!("Vision AI extraction failed: {reason}"),
                Some(VisionExtractData::VisionUnavailable { reason }),
                StatusCode::OK,
            ))
        }
    }
}
