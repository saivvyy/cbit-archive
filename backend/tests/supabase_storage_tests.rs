//! Unit and end-to-end integration tests for Supabase Storage PDF persistence.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::Router;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tempfile::tempdir;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tower::ServiceExt;

use iqps_backend::auth;
use iqps_backend::db::{self, migrations};
use iqps_backend::env::EnvVars;
use iqps_backend::routing::{get_router_with_storage, FileDetails};
use iqps_backend::storage::{
    build_object_key, is_supabase_object_key, sanitize_download_filename, validate_object_key,
    validate_pdf_payload, StorageError, SupabaseStorageClient, SupabaseStorageConfig,
};
use iqps_backend::vision::{VisionProviderManager, VisionSystemConfig};

async fn spawn_mock_storage(
    store: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    fail_uploads: Arc<std::sync::atomic::AtomicBool>,
    expected_secret: &'static str,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{}", port);

    let app = Router::new().fallback(move |req: Request| {
        let store = store.clone();
        let fail_uploads = fail_uploads.clone();
        async move {
            let auth = req
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let apikey = req
                .headers()
                .get("apikey")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");

            if auth != format!("Bearer {}", expected_secret) || apikey != expected_secret {
                return (
                    StatusCode::UNAUTHORIZED,
                    json!({ "error": "Unauthorized" }).to_string(),
                )
                    .into_response();
            }

            let method = req.method().clone();
            let path = req.uri().path().to_string();

            if method == axum::http::Method::GET && path == "/storage/v1/bucket/question-papers" {
                return (
                    StatusCode::OK,
                    json!({ "id": "question-papers", "name": "question-papers", "public": false })
                        .to_string(),
                )
                    .into_response();
            }

            if let Some(obj_key) = path.strip_prefix("/storage/v1/object/question-papers/") {
                if method == axum::http::Method::POST {
                    if fail_uploads.load(std::sync::atomic::Ordering::SeqCst) {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!(
                                "Simulated upstream failure with Bearer {} token",
                                expected_secret
                            ),
                        )
                            .into_response();
                    }
                    let body = to_bytes(req.into_body(), usize::MAX).await.unwrap();
                    store.lock().await.insert(obj_key.to_string(), body.to_vec());
                    return (
                        StatusCode::OK,
                        json!({ "Key": format!("question-papers/{}", obj_key) }).to_string(),
                    )
                        .into_response();
                }

                if method == axum::http::Method::GET {
                    let guard = store.lock().await;
                    if let Some(bytes) = guard.get(obj_key) {
                        return (StatusCode::OK, bytes.clone()).into_response();
                    }
                    return (
                        StatusCode::NOT_FOUND,
                        json!({ "statusCode": "404", "error": "not_found", "message": "Object not found" })
                            .to_string(),
                    )
                        .into_response();
                }
            }

            if method == axum::http::Method::DELETE && path == "/storage/v1/object/question-papers" {
                let body = to_bytes(req.into_body(), usize::MAX).await.unwrap();
                let parsed: Value = serde_json::from_slice(&body).unwrap_or_default();
                if let Some(prefixes) = parsed["prefixes"].as_array() {
                    let mut guard = store.lock().await;
                    for p in prefixes {
                        if let Some(k) = p.as_str() {
                            guard.remove(k);
                        }
                    }
                }
                return (StatusCode::OK, json!([]).to_string()).into_response();
            }

            (StatusCode::NOT_FOUND, "Unknown storage route").into_response()
        }
    });

    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (base_url, handle)
}

#[test]
fn test_object_key_generation_and_traversal_prevention() {
    let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let key = build_object_key(42, hash).expect("Valid key");
    assert_eq!(
        key,
        "papers/42/e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855.pdf"
    );
    assert!(is_supabase_object_key(&key));
    assert!(!is_supabase_object_key("iqps/uploaded/unapproved/42.pdf"));

    // Reject traversal, invalid IDs, spaces, queries, non-pdf
    assert!(validate_object_key("../secret.pdf").is_err());
    assert!(validate_object_key("papers/42/../../etc/passwd.pdf").is_err());
    assert!(validate_object_key("papers/abc/e3b0c44298fc1c14.pdf").is_err());
    assert!(validate_object_key("/papers/42/e3b0c44298fc1c14.pdf").is_err());
    assert!(validate_object_key("papers/42/e3b0c44298fc1c14.txt").is_err());
    assert!(validate_object_key("papers/42/e3b0.pdf?download=1").is_err());
    assert!(build_object_key(0, hash).is_err());
    assert!(build_object_key(1, "not_hex_!@#").is_err());
}

#[test]
fn test_filename_sanitization_and_pdf_validation() {
    let fname = sanitize_download_filename("22CHE20", "../../Process Intensification\r\n", "R22", 2025);
    assert!(!fname.contains(".."));
    assert!(!fname.contains('/'));
    assert!(!fname.contains('\r'));
    assert!(fname.ends_with(".pdf"));

    assert!(validate_pdf_payload(Some("application/pdf"), b"%PDF-1.4\nhello").is_ok());
    assert!(validate_pdf_payload(Some("application/pdf; charset=binary"), b"%PDF-1.7\n").is_ok());
    assert!(validate_pdf_payload(Some("text/plain"), b"%PDF-1.4\n").is_err());
    assert!(validate_pdf_payload(Some("application/pdf"), b"NOT_A_PDF").is_err());
    assert!(validate_pdf_payload(None, b"%PDF-1.4\n").is_err());
    assert!(validate_pdf_payload(Some("application/pdf"), b"").is_err());
}

#[tokio::test]
async fn test_supabase_storage_client_privacy_and_secret_redaction() {
    let store = Arc::new(Mutex::new(HashMap::new()));
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let secret = "sb_secret_super_private_token_999999";
    let (base_url, _server) = spawn_mock_storage(store.clone(), fail.clone(), secret).await;

    let cfg = SupabaseStorageConfig::new(base_url, secret, "question-papers");
    let debug_str = format!("{:?}", cfg);
    assert!(!debug_str.contains(secret));
    assert!(debug_str.contains("[REDACTED]"));

    let client = SupabaseStorageClient::new(cfg);
    let bucket_meta = client.get_bucket_metadata().await.expect("Bucket metadata fetched");
    assert_eq!(bucket_meta.public, Some(false));

    let key = build_object_key(7, "0123456789abcdef0123456789abcdef").unwrap();
    let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\n".to_vec();
    client.upload_pdf(&key, &pdf_bytes).await.expect("Upload succeeds");
    assert_eq!(client.download_pdf(&key).await.unwrap(), pdf_bytes);

    // Simulated upstream 500 error must redact secret
    fail.store(true, std::sync::atomic::Ordering::SeqCst);
    let key2 = build_object_key(8, "0123456789abcdef0123456789abcdef").unwrap();
    let err = client.upload_pdf(&key2, &pdf_bytes).await.unwrap_err();
    let err_str = err.to_string();
    assert!(!err_str.contains(secret), "Secret leaked in StorageError: {}", err_str);
    assert!(err_str.contains("[REDACTED]"));

    // Delete & 404 handling
    client.delete_pdf(&key).await.expect("Delete succeeds");
    assert!(matches!(client.download_pdf(&key).await, Err(StorageError::NotFound(_))));
}

async fn connect_local_test_pg() -> Option<PgPool> {
    for url in [
        "postgres://postgres@127.0.0.1:5432/iqps_local",
        "postgres://postgres@127.0.0.1:54333/postgres",
    ] {
        if let Ok(pool) = sqlx::postgres::PgPoolOptions::new()
            .max_connections(3)
            .acquire_timeout(std::time::Duration::from_secs(2))
            .connect(url)
            .await
        {
            return Some(pool);
        }
    }
    None
}

#[tokio::test]
async fn test_end_to_end_upload_retrieve_cleanup_and_shared_delete_with_supabase_mock() {
    let Some(pool) = connect_local_test_pg().await else {
        println!("Skipping DB-backed Supabase storage integration test: no local PostgreSQL running");
        return;
    };
    migrations::run_migrations(&pool).await.unwrap();

    let tmp = tempdir().unwrap();
    let storage_root = tmp.path();
    std::fs::create_dir_all(storage_root.join("iqps/uploaded")).unwrap();
    std::fs::create_dir_all(storage_root.join("peqp/qp")).unwrap();

    let mut env_vars = EnvVars::for_test("5432", storage_root).unwrap();
    env_vars.cors_allowed_origins = "*".to_string();

    let store = Arc::new(Mutex::new(HashMap::new()));
    let fail_uploads = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let secret = "sb_secret_e2e_test_key_000111";
    let (mock_url, _server) =
        spawn_mock_storage(store.clone(), fail_uploads.clone(), secret).await;

    let storage_client = Arc::new(SupabaseStorageClient::new(SupabaseStorageConfig::new(
        mock_url,
        secret,
        "question-papers",
    )));
    let vision_manager = Arc::new(VisionProviderManager::new(VisionSystemConfig::default()));
    let db = db::Database::from_pool(pool.clone());
    let jwt = auth::generate_token("test_admin", &env_vars).await.unwrap();
    let router = get_router_with_storage(env_vars, db, vision_manager, Some(storage_client.clone()));

    let unique_code = "22SUP99";
    let pdf_a = b"%PDF-1.4\n%VariantA\n1 0 obj\n<<>>\nendobj\n".to_vec();
    let pdf_b = b"%PDF-1.4\n%VariantB\n1 0 obj\n<<>>\nendobj\n".to_vec();

    // Helper to build multipart /upload request
    let make_upload_req = |filename: &str, exam_set: &str, bytes: &[u8]| {
        let details = vec![FileDetails {
            course_code: unique_code.to_string(),
            course_name: "Supabase Storage Integration".to_string(),
            branch: "CSE".to_string(),
            regulation: "R22".to_string(),
            year: 2026,
            academic_year: "2025-2026".to_string(),
            exam: "see".to_string(),
            semester: "6".to_string(),
            filename: filename.to_string(),
            note: "".to_string(),
            file_hash: "".to_string(),
            session: "FN".to_string(),
            exam_set: exam_set.to_string(),
            variant: "".to_string(),
            subject_id: None,
        }];
        let boundary = "----SupabaseBoundary12345";
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{filename}\"\r\nContent-Type: application/pdf\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(
            format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
                serde_json::to_string(&details).unwrap()
            )
            .as_bytes(),
        );
        Request::builder()
            .method("POST")
            .uri("/upload")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap()
    };

    // 1. Upload Variant A -> succeeds & stores in private bucket
    let resp_a = router
        .clone()
        .oneshot(make_upload_req("orig_a.pdf", "A", &pdf_a))
        .await
        .unwrap();
    assert_eq!(resp_a.status(), StatusCode::OK);
    let json_a: Value = serde_json::from_slice(&to_bytes(resp_a.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_a["data"][0]["status"], "success");

    // 2. Upload Variant B -> distinct ID & key, does not overwrite Variant A
    let resp_b = router
        .clone()
        .oneshot(make_upload_req("orig_b.pdf", "B", &pdf_b))
        .await
        .unwrap();
    assert_eq!(resp_b.status(), StatusCode::OK);

    let rows = sqlx::query("SELECT id, filelink FROM iqps WHERE course_code = $1 ORDER BY id ASC")
        .bind(unique_code)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    let id_a: i32 = rows[0].get("id");
    let link_a: String = rows[0].get("filelink");
    let id_b: i32 = rows[1].get("id");
    let link_b: String = rows[1].get("filelink");
    assert_ne!(link_a, link_b);
    assert!(link_a.starts_with(&format!("papers/{}/", id_a)));
    assert!(link_b.starts_with(&format!("papers/{}/", id_b)));

    // 3. Retrieve Variant A through backend proxy (/files/papers/{id}/{hash}.pdf)
    let get_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/files/{}", link_a))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    assert_eq!(
        get_resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/pdf"
    );
    assert!(get_resp
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains(".pdf"));
    let served_bytes = to_bytes(get_resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(served_bytes.as_ref(), pdf_a.as_slice());

    // 4. Failed storage upload rolls back DB transaction (no orphaned DB rows)
    fail_uploads.store(true, std::sync::atomic::Ordering::SeqCst);
    let resp_fail = router
        .clone()
        .oneshot(make_upload_req("fail.pdf", "C", &pdf_a))
        .await
        .unwrap();
    let json_fail: Value = serde_json::from_slice(&to_bytes(resp_fail.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_fail["data"][0]["status"], "error");
    let count_after_fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM iqps WHERE course_code = $1")
        .bind(unique_code)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count_after_fail, 2, "Failed upload must not leave orphaned DB record");
    fail_uploads.store(false, std::sync::atomic::Ordering::SeqCst);

    // 5. Missing storage object returns 404 gracefully
    store.lock().await.remove(&link_b);
    let missing_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/files/{}", link_b))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

    // 6. Hard delete removes DB rows and deletes object from private Storage
    let del_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/harddelete")
                .header(header::AUTHORIZATION, format!("Bearer {}", jwt))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "ids": [id_a, id_b] }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::OK);
    assert!(!store.lock().await.contains_key(&link_a));

    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM iqps WHERE course_code = $1")
        .bind(unique_code)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
}
