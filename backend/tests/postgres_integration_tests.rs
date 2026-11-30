//! Real PostgreSQL Database Migration and API Integration Tests for CBIT IQPS.
//!
//! Connects to the local PostgreSQL instance and verifies:
//! 1. Fresh database initialization.
//! 2. Repeated migration application idempotency.
//! 3. Migration failure and atomic rollback.
//! 4. Legacy paper and library record survival through migration (columns, defaults, filelinks).
//! 5. Direct API request validation (upload, approval, search, and duplicate detection).

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use iqps_backend::{
    auth,
    db::{self, migrations},
    env::EnvVars,
    routing::{get_router, EditReq, FileDetails},
};
use serde_json::Value;
use sqlx::{PgPool, Row};
use tempfile::tempdir;
use tower::ServiceExt; // for oneshot()

const TEST_DB_URL: &str = "postgres://postgres@127.0.0.1:54333/postgres";

async fn get_test_pool() -> Option<PgPool> {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(std::time::Duration::from_secs(2))
        .connect(TEST_DB_URL)
        .await
        .ok()
}

#[tokio::test]
async fn test_real_postgres_migrations_fresh_and_idempotent() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => {
            println!("Skipping real postgres test: PostgreSQL not reachable at {}", TEST_DB_URL);
            return;
        }
    };

    // Clean up test tables if they exist
    sqlx::query("DROP TABLE IF EXISTS subject_branches CASCADE").execute(&pool).await.unwrap();
    sqlx::query("DROP TABLE IF EXISTS subjects CASCADE").execute(&pool).await.unwrap();
    sqlx::query("DROP TABLE IF EXISTS iqps CASCADE").execute(&pool).await.unwrap();
    sqlx::query("DROP TABLE IF EXISTS _schema_migrations CASCADE").execute(&pool).await.unwrap();

    // 1. Fresh Database Initialization
    migrations::run_migrations(&pool).await.expect("Fresh migrations must succeed");

    // Verify _schema_migrations tracking table
    let versions: Vec<i32> = sqlx::query("SELECT version FROM _schema_migrations ORDER BY version ASC")
        .fetch_all(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.get("version"))
        .collect();
    assert_eq!(versions, vec![1, 2, 3, 4, 5], "All 5 versioned migrations must be recorded");

    // Verify subject_id column exists on iqps
    let col_exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = 'iqps' AND column_name = 'subject_id')")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(col_exists, "subject_id column must exist on iqps after migration 4");

    // Verify is_institution_wide column exists on subjects
    let inst_col_exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = 'subjects' AND column_name = 'is_institution_wide')")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(inst_col_exists, "is_institution_wide column must exist on subjects after migration 5");

    // 2. Repeated Migration Idempotency
    migrations::run_migrations(&pool).await.expect("Re-running migrations must be idempotent");

    let count: i64 = sqlx::query("SELECT COUNT(*) FROM _schema_migrations")
        .fetch_one(&pool)
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 5, "No duplicate migrations should be recorded on re-run");
}

#[tokio::test]
async fn test_migration_failure_rolls_back_cleanly() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    // Setup tracking table
    sqlx::query(migrations::CREATE_MIGRATIONS_TABLE).execute(&pool).await.unwrap();

    let initial_count: i64 = sqlx::query("SELECT COUNT(*) FROM _schema_migrations")
        .fetch_one(&pool)
        .await
        .unwrap()
        .get(0);

    // Run a faulty migration inside a transaction
    let mut tx = pool.begin().await.unwrap();
    let faulty_sql = "THIS IS NOT VALID SQL SYNTAX;";
    let exec_res = sqlx::query(faulty_sql).execute(&mut *tx).await;
    assert!(exec_res.is_err(), "Invalid SQL must fail");
    tx.rollback().await.unwrap();

    let after_count: i64 = sqlx::query("SELECT COUNT(*) FROM _schema_migrations")
        .fetch_one(&pool)
        .await
        .unwrap()
        .get(0);
    assert_eq!(initial_count, after_count, "Failed migration must roll back and not record in tracking table");
}

#[tokio::test]
async fn test_legacy_data_survival_through_cbit_migration() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    // Reset tables
    sqlx::query("DROP TABLE IF EXISTS iqps CASCADE").execute(&pool).await.unwrap();
    sqlx::query("DROP TABLE IF EXISTS _schema_migrations CASCADE").execute(&pool).await.unwrap();

    // 1. Create Raw Legacy IQPS Schema (before CBIT changes)
    let legacy_init = "
        CREATE TABLE iqps (
            id integer primary key GENERATED ALWAYS AS identity,
            course_code TEXT NOT NULL DEFAULT '',
            course_name TEXT NOT NULL DEFAULT '',
            year INTEGER NOT NULL,
            exam TEXT NOT NULL DEFAULT '',
            semester VARCHAR NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '',
            filelink TEXT NOT NULL,
            from_library BOOLEAN DEFAULT FALSE,
            upload_timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            approve_status BOOLEAN DEFAULT FALSE,
            approved_by TEXT DEFAULT '',
            is_deleted BOOLEAN DEFAULT FALSE
        );
    ";
    sqlx::query(legacy_init).execute(&pool).await.unwrap();

    // 2. Insert Legacy Records
    // Record 1: Legacy unapproved student upload
    sqlx::query("
        INSERT INTO iqps (course_code, course_name, year, exam, semester, note, filelink, from_library, approve_status)
        VALUES ('CS10001', 'Programming & Data Structures', 2021, 'midsem', 'autumn', 'Slot A', 'iqps/uploaded/unapproved/legacy_100.pdf', false, false)
    ").execute(&pool).await.unwrap();

    // Record 2: Legacy approved library paper
    sqlx::query("
        INSERT INTO iqps (course_code, course_name, year, exam, semester, note, filelink, from_library, approve_status)
        VALUES ('MA20001', 'Linear Algebra', 2022, 'endsem', 'spring', '', 'peqp/qp/legacy_200.pdf', true, true)
    ").execute(&pool).await.unwrap();

    // 3. Run CBIT Versioned Migrations
    migrations::run_migrations(&pool).await.expect("CBIT migration over legacy table must succeed");

    // 4. Verify Legacy Records Survived with Intact Properties
    let rows = sqlx::query("SELECT id, course_code, course_name, branch, regulation, academic_year, year, semester, exam, filelink, from_library, approve_status, file_hash, session, exam_set, variant, subject_id FROM iqps ORDER BY id ASC")
        .fetch_all(&pool)
        .await
        .unwrap();

    assert_eq!(rows.len(), 2);

    // Record 1 verification
    let r1 = &rows[0];
    assert_eq!(r1.get::<String, _>("course_code"), "CS10001");
    assert_eq!(r1.get::<String, _>("filelink"), "iqps/uploaded/unapproved/legacy_100.pdf");
    assert_eq!(r1.get::<bool, _>("from_library"), false);
    assert_eq!(r1.get::<bool, _>("approve_status"), false);
    // New CBIT domain columns default to empty strings without data loss
    assert_eq!(r1.get::<String, _>("branch"), "");
    assert_eq!(r1.get::<String, _>("regulation"), "");
    assert_eq!(r1.get::<String, _>("academic_year"), "");
    assert_eq!(r1.get::<String, _>("file_hash"), "");
    assert_eq!(r1.get::<String, _>("session"), "");
    assert_eq!(r1.get::<String, _>("exam_set"), "");
    assert_eq!(r1.get::<String, _>("variant"), "");
    assert_eq!(r1.get::<Option<i32>, _>("subject_id"), None, "Legacy record must have subject_id = NULL");

    // Record 2 verification
    let r2 = &rows[1];
    assert_eq!(r2.get::<String, _>("course_code"), "MA20001");
    assert_eq!(r2.get::<String, _>("filelink"), "peqp/qp/legacy_200.pdf");
    assert_eq!(r2.get::<bool, _>("from_library"), true);
    assert_eq!(r2.get::<bool, _>("approve_status"), true);
    assert_eq!(r2.get::<String, _>("regulation"), "");

    // Verify unclassified detection on legacy records
    assert!(r1.get::<String, _>("regulation").is_empty(), "Legacy records are unclassified");
}

#[tokio::test]
async fn test_api_integration_upload_approval_and_search() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    // Clean table for isolated test execution
    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();

    let admin_jwt = auth::generate_token("admin", &env_vars).await.unwrap();
    let router = get_router(env_vars, database);

    // 1. Direct API Upload Test: Missing Regulation Rejection
    // An upload with empty regulation must be rejected
    let invalid_upload_details = vec![FileDetails {
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CSE".to_string(),
        regulation: "".to_string(), // Empty regulation
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "4".to_string(),
        filename: "test.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];

    // Construct multipart payload
    let boundary = "---------------------------974767299852498929531610575";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"test.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 sample content\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&invalid_upload_details).unwrap()
    );

    let req = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = router.clone().oneshot(req).await.unwrap();
    let body_bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let resp_json: Value = serde_json::from_slice(&body_bytes).expect(&format!("Invalid json: {}", String::from_utf8_lossy(&body_bytes)));
    println!("Invalid upload response: {:?}", resp_json);
    let statuses = resp_json["data"].as_array().expect(&format!("data should be array, got: {:?}", resp_json));
    assert_eq!(statuses[0]["status"], "error");
    assert!(statuses[0]["message"].as_str().unwrap().contains("Regulation is mandatory"));

    // 2. Direct API Upload Test: Valid CBIT Upload
    let valid_upload_details = vec![FileDetails {
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "4".to_string(),
        filename: "valid.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];

    let valid_body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"valid.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 sample content\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&valid_upload_details).unwrap()
    );

    let valid_req = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(valid_body))
        .unwrap();

    let valid_resp = router.clone().oneshot(valid_req).await.unwrap();
    let valid_bytes = to_bytes(valid_resp.into_body(), usize::MAX).await.unwrap();
    let valid_json: Value = serde_json::from_slice(&valid_bytes).unwrap();
    let valid_statuses = valid_json["data"].as_array().unwrap();
    assert_eq!(valid_statuses[0]["status"], "success");

    // 3. Direct API Edit Test: Approving without regulation must fail
    // Fetch newly created paper ID
    let unapproved_req = Request::builder()
        .method("GET")
        .uri("/unapproved")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    let unapproved_resp = router.clone().oneshot(unapproved_req).await.unwrap();
    let unapproved_bytes = to_bytes(unapproved_resp.into_body(), usize::MAX).await.unwrap();
    let unapproved_json: Value = serde_json::from_slice(&unapproved_bytes).unwrap();
    let uploaded_id = unapproved_json["data"][0]["id"].as_i64().unwrap() as i32;

    // Try approving while stripping regulation to empty string
    let illegal_approval = EditReq {
        id: uploaded_id,
        course_code: None,
        course_name: None,
        branch: None,
        regulation: Some("".to_string()), // strip regulation
        year: None,
        academic_year: None,
        semester: None,
        exam: None,
        note: None,
        session: None,
        exam_set: None,
        variant: None,
        approve_status: Some(true),
        replace: vec![],
    };

    let approve_req = Request::builder()
        .method("POST")
        .uri("/edit")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_string(&illegal_approval).unwrap()))
        .unwrap();

    let approve_resp = router.clone().oneshot(approve_req).await.unwrap();
    let approve_bytes = to_bytes(approve_resp.into_body(), usize::MAX).await.unwrap();
    let approve_json: Value = serde_json::from_slice(&approve_bytes).unwrap();
    assert_eq!(approve_json["status"], "error");
    assert!(approve_json["message"].as_str().unwrap().contains("A question paper cannot be approved without a valid assigned regulation"));

    // 4. Legitimate Approval with Regulation
    let legal_approval = EditReq {
        id: uploaded_id,
        course_code: None,
        course_name: None,
        branch: None,
        regulation: Some("R20".to_string()),
        year: None,
        academic_year: None,
        semester: None,
        exam: None,
        note: None,
        session: None,
        exam_set: None,
        variant: None,
        approve_status: Some(true),
        replace: vec![],
    };

    let legal_req = Request::builder()
        .method("POST")
        .uri("/edit")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_string(&legal_approval).unwrap()))
        .unwrap();

    let legal_resp = router.clone().oneshot(legal_req).await.unwrap();
    let legal_bytes = to_bytes(legal_resp.into_body(), usize::MAX).await.unwrap();
    let legal_json: Value = serde_json::from_slice(&legal_bytes).unwrap();
    assert_eq!(legal_json["status"], "success");

    // 5. Direct API Search Test: Regulation Isolation
    let search_r20_req = Request::builder()
        .method("GET")
        .uri("/search?query=Operating&regulation=R20")
        .body(Body::empty())
        .unwrap();
    let search_r20_resp = router.clone().oneshot(search_r20_req).await.unwrap();
    let search_bytes = to_bytes(search_r20_resp.into_body(), usize::MAX).await.unwrap();
    let search_json: Value = serde_json::from_slice(&search_bytes).unwrap();
    assert_eq!(search_json["status"], "success");
    let papers = search_json["data"].as_array().unwrap();
    assert_eq!(papers.len(), 1);
    assert_eq!(papers[0]["regulation"], "R20");

    // Search with R18 must return 0 results (no cross-regulation leakage)
    let search_r18_req = Request::builder()
        .method("GET")
        .uri("/search?query=Operating&regulation=R18")
        .body(Body::empty())
        .unwrap();
    let search_r18_resp = router.clone().oneshot(search_r18_req).await.unwrap();
    let search_r18_bytes = to_bytes(search_r18_resp.into_body(), usize::MAX).await.unwrap();
    let search_r18_json: Value = serde_json::from_slice(&search_r18_bytes).unwrap();
    let r18_papers = search_r18_json["data"].as_array().unwrap();
    assert_eq!(r18_papers.len(), 0, "R18 search must never return R20 paper");
}

#[tokio::test]
async fn test_file_level_duplicate_detection_and_conflict() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let router = get_router(env_vars, database);

    let boundary = "---------------------------11223344556677889900";
    let identical_file_content = "%PDF-1.4 fixed content for hashing test\nstream\nXYZ123\nendstream\n";

    // 1. Initial Upload of paper A
    let initial_details = vec![FileDetails {
        course_code: "20CSC02".to_string(),
        course_name: "Data Structures".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "3".to_string(),
        filename: "ds_original.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];

    let body1 = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"ds_original.pdf\"\r\nContent-Type: application/pdf\r\n\r\n{identical_file_content}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&initial_details).unwrap()
    );

    let req1 = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body1))
        .unwrap();

    let resp1 = router.clone().oneshot(req1).await.unwrap();
    let bytes1 = to_bytes(resp1.into_body(), usize::MAX).await.unwrap();
    let json1: Value = serde_json::from_slice(&bytes1).unwrap();
    let stat1 = &json1["data"].as_array().unwrap()[0];
    assert_eq!(stat1["status"], "success");
    assert_eq!(stat1["duplicate_classification"], "NONE");

    // 2. Second Upload: Identical PDF bytes and identical academic metadata -> CONFIRMED_FILE_DUPLICATE
    let duplicate_details = vec![FileDetails {
        course_code: "20CSC02".to_string(),
        course_name: "Data Structures".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "3".to_string(),
        filename: "ds_uploaded_again.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];

    let body2 = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"ds_uploaded_again.pdf\"\r\nContent-Type: application/pdf\r\n\r\n{identical_file_content}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&duplicate_details).unwrap()
    );

    let req2 = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body2))
        .unwrap();

    let resp2 = router.clone().oneshot(req2).await.unwrap();
    let bytes2 = to_bytes(resp2.into_body(), usize::MAX).await.unwrap();
    let json2: Value = serde_json::from_slice(&bytes2).unwrap();
    let stat2 = &json2["data"].as_array().unwrap()[0];
    assert_eq!(stat2["status"], "success");
    assert_eq!(stat2["duplicate_classification"], "CONFIRMED_FILE_DUPLICATE");
    assert!(stat2["message"].as_str().unwrap().contains("Confirmed file duplicate"));

    // 3. Third Upload: Identical PDF bytes, but CONFLICTING academic metadata (different year and course) -> METADATA_CONFLICT
    let conflicting_details = vec![FileDetails {
        course_code: "20ITC05".to_string(), // Conflicting course code
        course_name: "Web Programming".to_string(),
        branch: "IT".to_string(),
        regulation: "R20".to_string(),
        year: 2024, // Conflicting exam year
        academic_year: "2024-2025".to_string(),
        exam: "see".to_string(),
        semester: "5".to_string(),
        filename: "conflicting_claim.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];

    let body3 = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"conflicting_claim.pdf\"\r\nContent-Type: application/pdf\r\n\r\n{identical_file_content}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&conflicting_details).unwrap()
    );

    let req3 = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body3))
        .unwrap();

    let resp3 = router.clone().oneshot(req3).await.unwrap();
    let bytes3 = to_bytes(resp3.into_body(), usize::MAX).await.unwrap();
    let json3: Value = serde_json::from_slice(&bytes3).unwrap();
    let stat3 = &json3["data"].as_array().unwrap()[0];
    assert_eq!(stat3["status"], "success");
    assert_eq!(stat3["duplicate_classification"], "METADATA_CONFLICT");
    assert!(stat3["message"].as_str().unwrap().contains("Metadata conflict detected"));

    // Verify all 3 records are preserved in database without destructive overwrites
    let total_unapproved: i64 = sqlx::query("SELECT COUNT(*) FROM iqps WHERE is_deleted=false")
        .fetch_one(&pool)
        .await
        .unwrap()
        .get(0);
    assert_eq!(total_unapproved, 3, "All records must be preserved for admin review");
}

#[tokio::test]
async fn test_academic_paper_variants_set_and_session() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let _admin_jwt = auth::generate_token("admin", &env_vars).await.unwrap();
    let router = get_router(env_vars, database);

    let boundary = "---------------------------44556677889900112233";

    // Upload Set A (FN)
    let set_a_details = vec![FileDetails {
        course_code: "20CSC03".to_string(),
        course_name: "Discrete Mathematics".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "see".to_string(),
        semester: "3".to_string(),
        filename: "dm_set_a.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "FN".to_string(),
        exam_set: "A".to_string(),
        variant: "Series 1".to_string(),
        subject_id: None,
    }];

    let body_a = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"dm_set_a.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 discrete math set A content\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&set_a_details).unwrap()
    );

    let req_a = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body_a))
        .unwrap();

    let resp_a = router.clone().oneshot(req_a).await.unwrap();
    let bytes_a = to_bytes(resp_a.into_body(), usize::MAX).await.unwrap();
    let json_a: Value = serde_json::from_slice(&bytes_a).unwrap();
    assert_eq!(json_a["data"][0]["status"], "success");

    // Upload Set B (FN) - different PDF content, same academic identity, different set
    let set_b_details = vec![FileDetails {
        course_code: "20CSC03".to_string(),
        course_name: "Discrete Mathematics".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "see".to_string(),
        semester: "3".to_string(),
        filename: "dm_set_b.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "FN".to_string(),
        exam_set: "B".to_string(),
        variant: "Series 2".to_string(),
        subject_id: None,
    }];

    let body_b = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"dm_set_b.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 discrete math set B DIFFERENT content\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&set_b_details).unwrap()
    );

    let req_b = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body_b))
        .unwrap();

    let resp_b = router.clone().oneshot(req_b).await.unwrap();
    let bytes_b = to_bytes(resp_b.into_body(), usize::MAX).await.unwrap();
    let json_b: Value = serde_json::from_slice(&bytes_b).unwrap();
    let stat_b = &json_b["data"][0];
    assert_eq!(stat_b["status"], "success");
    assert_eq!(stat_b["duplicate_classification"], "DISTINCT_VARIANT");

    // Approve both papers so they become searchable
    sqlx::query("UPDATE iqps SET approve_status=true WHERE is_deleted=false")
        .execute(&pool)
        .await
        .unwrap();

    // Search specifically for exam_set=A
    let search_a_req = Request::builder()
        .method("GET")
        .uri("/search?query=Discrete&exam_set=A")
        .body(Body::empty())
        .unwrap();
    let search_a_resp = router.clone().oneshot(search_a_req).await.unwrap();
    let search_a_bytes = to_bytes(search_a_resp.into_body(), usize::MAX).await.unwrap();
    let search_a_json: Value = serde_json::from_slice(&search_a_bytes).unwrap();
    let results_a = search_a_json["data"].as_array().unwrap();
    assert_eq!(results_a.len(), 1, "Searching for exam_set=A must return exactly Set A");
    assert_eq!(results_a[0]["exam_set"], "A");

    // Search without exam_set returns both variants
    let search_all_req = Request::builder()
        .method("GET")
        .uri("/search?query=Discrete")
        .body(Body::empty())
        .unwrap();
    let search_all_resp = router.clone().oneshot(search_all_req).await.unwrap();
    let search_all_bytes = to_bytes(search_all_resp.into_body(), usize::MAX).await.unwrap();
    let search_all_json: Value = serde_json::from_slice(&search_all_bytes).unwrap();
    let results_all = search_all_json["data"].as_array().unwrap();
    assert_eq!(results_all.len(), 2, "General search must return all available variants");
}

#[tokio::test]
async fn test_shared_subjects_across_multiple_branches() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let router = get_router(env_vars, database);

    let boundary = "---------------------------55667788990011223344";

    // Upload Common Subject shared across CSE, IT, ECE
    let shared_details = vec![FileDetails {
        course_code: "20MTC01".to_string(),
        course_name: "Engineering Mathematics I".to_string(),
        branch: "CSE, IT, ECE".to_string(),
        regulation: "R20".to_string(),
        year: 2021,
        academic_year: "2020-2021".to_string(),
        exam: "see".to_string(),
        semester: "1".to_string(),
        filename: "m1_common.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];

    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"m1_common.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 engineering math content\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&shared_details).unwrap()
    );

    let req = Request::builder()
        .method("POST")
        .uri("/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(body))
        .unwrap();

    let resp = router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Approve the paper
    sqlx::query("UPDATE iqps SET approve_status=true WHERE is_deleted=false")
        .execute(&pool)
        .await
        .unwrap();

    // 1. Search for CSE -> matches
    let cse_req = Request::builder().method("GET").uri("/search?query=Mathematics&branch=CSE").body(Body::empty()).unwrap();
    let cse_resp = router.clone().oneshot(cse_req).await.unwrap();
    let cse_json: Value = serde_json::from_slice(&to_bytes(cse_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(cse_json["data"].as_array().unwrap().len(), 1, "CSE must match shared paper");

    // 2. Search for IT -> matches
    let it_req = Request::builder().method("GET").uri("/search?query=Mathematics&branch=IT").body(Body::empty()).unwrap();
    let it_resp = router.clone().oneshot(it_req).await.unwrap();
    let it_json: Value = serde_json::from_slice(&to_bytes(it_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(it_json["data"].as_array().unwrap().len(), 1, "IT must match shared paper");

    // 3. Search for ECE -> matches
    let ece_req = Request::builder().method("GET").uri("/search?query=Mathematics&branch=ECE").body(Body::empty()).unwrap();
    let ece_resp = router.clone().oneshot(ece_req).await.unwrap();
    let ece_json: Value = serde_json::from_slice(&to_bytes(ece_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(ece_json["data"].as_array().unwrap().len(), 1, "ECE must match shared paper");

    // 4. Search for MECH -> does not match
    let mech_req = Request::builder().method("GET").uri("/search?query=Mathematics&branch=MECH").body(Body::empty()).unwrap();
    let mech_resp = router.clone().oneshot(mech_req).await.unwrap();
    let mech_json: Value = serde_json::from_slice(&to_bytes(mech_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(mech_json["data"].as_array().unwrap().len(), 0, "MECH must not match paper shared only to CSE, IT, ECE");
}

#[tokio::test]
async fn test_catalogue_validation_and_subject_id_linking() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    // Clean up
    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    // 1. Seed verified catalogue subject: 20CSC01 (R20, Sem 4, Operating Systems) eligible for CSE, IT
    let cat_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective)
         VALUES ('20CSC01', 'Operating Systems', 'R20', '4', false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO subject_branches (subject_id, branch) VALUES ($1, 'CSE'), ($1, 'IT')")
        .bind(cat_id)
        .execute(&pool)
        .await
        .unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let router = get_router(env_vars, database);
    let boundary = "---------------------------cat11223344556677";

    // Scenario A: Valid catalogue upload -> matches catalogue, assigns subject_id
    let valid_details = vec![FileDetails {
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "4".to_string(), // Matches catalogue!
        filename: "valid_os.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_a = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"valid_os.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 os valid\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&valid_details).unwrap()
    );
    let req_a = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_a)).unwrap();
    let resp_a = router.clone().oneshot(req_a).await.unwrap();
    assert_eq!(resp_a.status(), StatusCode::OK);
    let json_a: Value = serde_json::from_slice(&to_bytes(resp_a.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_a["data"][0]["status"], "success");

    // Verify subject_id is assigned in database
    let assigned_subject_id: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE course_code = '20CSC01'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(assigned_subject_id, Some(cat_id), "Valid upload must link to catalogue subject_id");

    // Scenario B: Contradictory semester (e.g. Sem 6 for Sem 4 subject) -> rejected
    let contradictory_sem_details = vec![FileDetails {
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "6".to_string(), // CONTRADICTS catalogue (4)
        filename: "wrong_sem.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_b = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"wrong_sem.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 os wrong sem\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&contradictory_sem_details).unwrap()
    );
    let req_b = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_b)).unwrap();
    let resp_b = router.clone().oneshot(req_b).await.unwrap();
    let json_b: Value = serde_json::from_slice(&to_bytes(resp_b.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_b["data"][0]["status"], "error");
    assert!(json_b["data"][0]["message"].as_str().unwrap().contains("contradicts subject catalogue definition"));

    // Scenario C: Ineligible branch (e.g. CIVIL for CSE/IT subject) -> rejected
    let ineligible_branch_details = vec![FileDetails {
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CIVIL".to_string(), // INELIGIBLE BRANCH
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "4".to_string(),
        filename: "civil_os.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_c = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"civil_os.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 os civil\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&ineligible_branch_details).unwrap()
    );
    let req_c = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_c)).unwrap();
    let resp_c = router.clone().oneshot(req_c).await.unwrap();
    let json_c: Value = serde_json::from_slice(&to_bytes(resp_c.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_c["data"][0]["status"], "error");
    assert!(json_c["data"][0]["message"].as_str().unwrap().contains("not eligible for subject"));

    // Scenario D: Uncatalogued elective upload -> succeeds with subject_id = NULL
    let uncatalogued_details = vec![FileDetails {
        course_code: "22OEC05".to_string(), // Uncatalogued open elective
        course_name: "Quantum Computing".to_string(),
        branch: "CSE".to_string(),
        regulation: "R22".to_string(),
        year: 2024,
        academic_year: "2024-2025".to_string(),
        exam: "see".to_string(),
        semester: "7".to_string(),
        filename: "quantum.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_d = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"quantum.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 quantum elective\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&uncatalogued_details).unwrap()
    );
    let req_d = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_d)).unwrap();
    let resp_d = router.clone().oneshot(req_d).await.unwrap();
    let json_d: Value = serde_json::from_slice(&to_bytes(resp_d.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_d["data"][0]["status"], "success");

    let uncat_subject_id: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE course_code = '22OEC05'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(uncat_subject_id, None, "Uncatalogued subject must have subject_id = NULL");

    // Scenario E: Explicitly institution-wide subject -> upload with any branch succeeds and links subject_id
    let inst_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('22MTC01', 'Linear Algebra & Calculus', 'R22', '1', false, true) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let inst_details = vec![FileDetails {
        course_code: "22MTC01".to_string(),
        course_name: "Linear Algebra & Calculus".to_string(),
        branch: "CIVIL".to_string(), // Any branch accepted for institution-wide subject
        regulation: "R22".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "see".to_string(),
        semester: "1".to_string(),
        filename: "math_civil.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_e = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"math_civil.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 math civil\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&inst_details).unwrap()
    );
    let req_e = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_e)).unwrap();
    let resp_e = router.clone().oneshot(req_e).await.unwrap();
    let json_e: Value = serde_json::from_slice(&to_bytes(resp_e.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_e["data"][0]["status"], "success");

    let assigned_inst_id: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE course_code = '22MTC01'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(assigned_inst_id, Some(inst_id), "Institution-wide paper must link to subject_id");

    // Scenario F: Incomplete catalogue data (not institution-wide and branches empty) -> rejected
    let _incomplete_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20CSC99', 'Incomplete Course', 'R20', '5', false, false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let incomplete_details = vec![FileDetails {
        course_code: "20CSC99".to_string(),
        course_name: "Incomplete Course".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "5".to_string(),
        filename: "incomplete.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_f = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"incomplete.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4 incomplete\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&incomplete_details).unwrap()
    );
    let req_f = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_f)).unwrap();
    let resp_f = router.clone().oneshot(req_f).await.unwrap();
    let json_f: Value = serde_json::from_slice(&to_bytes(resp_f.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_f["data"][0]["status"], "error");
    assert!(json_f["data"][0]["message"].as_str().unwrap().contains("incomplete branch mapping"));
}

#[tokio::test]
async fn test_admin_similarity_server_side_hash_trust() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let admin_jwt = auth::generate_token("admin", &env_vars).await.unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let router = get_router(env_vars, database);
    let boundary = "---------------------------simsec11223344";

    // 1. Upload Paper 1
    let content_1 = "%PDF-1.4 content paper 1\nfirst stream\n";
    let details_1 = vec![FileDetails {
        course_code: "20CSC05".to_string(),
        course_name: "Algorithms".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "4".to_string(),
        filename: "algo_1.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "FN".to_string(),
        exam_set: "A".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_1 = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"algo_1.pdf\"\r\nContent-Type: application/pdf\r\n\r\n{content_1}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&details_1).unwrap()
    );
    let req_1 = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_1)).unwrap();
    let resp_1 = router.clone().oneshot(req_1).await.unwrap();
    assert_eq!(resp_1.status(), StatusCode::OK);

    // Get paper 1 ID and hash from DB
    let (id_1, hash_1): (i32, String) = sqlx::query_as("SELECT id, file_hash FROM iqps WHERE is_deleted=false LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();

    // 2. Upload Paper 2 (DIFFERENT content, same academic metadata)
    let content_2 = "%PDF-1.4 content paper 2 DIFFERENT BYTES\nsecond stream\n";
    let details_2 = vec![FileDetails {
        course_code: "20CSC05".to_string(),
        course_name: "Algorithms".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        exam: "mid1".to_string(),
        semester: "4".to_string(),
        filename: "algo_2.pdf".to_string(),
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "FN".to_string(),
        exam_set: "A".to_string(),
        variant: "".to_string(),
        subject_id: None,
    }];
    let body_2 = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"algo_2.pdf\"\r\nContent-Type: application/pdf\r\n\r\n{content_2}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file_details\"\r\n\r\n{}\r\n--{boundary}--\r\n",
        serde_json::to_string(&details_2).unwrap()
    );
    let req_2 = Request::builder().method("POST").uri("/upload").header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(Body::from(body_2)).unwrap();
    let resp_2 = router.clone().oneshot(req_2).await.unwrap();
    let json_2: Value = serde_json::from_slice(&to_bytes(resp_2.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(json_2["data"][0]["duplicate_classification"], "POSSIBLE_ACADEMIC_DUPLICATE");

    // 3. Security Test: Check similarity using paper ID -> Server uses authoritative hash
    let sim_req = Request::builder()
        .method("GET")
        .uri(format!("/similar?course_code=20CSC05&regulation=R20&year=2023&semester=4&exam=mid1&id={id_1}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    let sim_resp = router.clone().oneshot(sim_req).await.unwrap();
    assert_eq!(sim_resp.status(), StatusCode::OK);
    let sim_json: Value = serde_json::from_slice(&to_bytes(sim_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let similar_papers = sim_json["data"].as_array().unwrap();
    assert_eq!(similar_papers.len(), 1);
    // Paper 2 has different bytes -> Classified as POSSIBLE_ACADEMIC_DUPLICATE
    assert_eq!(similar_papers[0]["duplicate_classification"], "POSSIBLE_ACADEMIC_DUPLICATE");

    // 4. Security Test: Untrusted client forged hash query WITHOUT valid paper id cannot establish CONFIRMED_FILE_DUPLICATE
    let forged_req = Request::builder()
        .method("GET")
        .uri(format!("/similar?course_code=20CSC05&regulation=R20&year=2023&semester=4&exam=mid1&file_hash={hash_1}"))
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .body(Body::empty())
        .unwrap();
    let forged_resp = router.clone().oneshot(forged_req).await.unwrap();
    assert_eq!(forged_resp.status(), StatusCode::OK);
    let forged_json: Value = serde_json::from_slice(&to_bytes(forged_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    for p in forged_json["data"].as_array().unwrap() {
        assert_ne!(p["duplicate_classification"], "CONFIRMED_FILE_DUPLICATE", "Forged client hash must not establish CONFIRMED_FILE_DUPLICATE");
    }
}

#[tokio::test]
async fn test_admin_edit_subject_id_recalculation_and_invalidation() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    // Clean up
    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    // 1. Seed two catalogue subjects:
    // Sub 1: 20CSC01 (Operating Systems, R20, Sem 4, eligible for CSE, IT)
    let sub1_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20CSC01', 'Operating Systems', 'R20', '4', false, false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO subject_branches (subject_id, branch) VALUES ($1, 'CSE'), ($1, 'IT')")
        .bind(sub1_id)
        .execute(&pool)
        .await
        .unwrap();

    // Sub 2: 20CSC02 (Database Systems, R20, Sem 4, eligible for CSE, IT, ECE)
    let sub2_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20CSC02', 'Database Systems', 'R20', '4', false, false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO subject_branches (subject_id, branch) VALUES ($1, 'CSE'), ($1, 'IT'), ($1, 'ECE')")
        .bind(sub2_id)
        .execute(&pool)
        .await
        .unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let admin_jwt = auth::generate_token("admin", &env_vars).await.unwrap();

    let initial_slug = env_vars.paths.get_slug("1.pdf", iqps_backend::pathutils::PaperCategory::Unapproved);
    let initial_disk_path = env_vars.paths.get_path_from_slug(&initial_slug);
    std::fs::create_dir_all(initial_disk_path.parent().unwrap()).unwrap();
    std::fs::write(&initial_disk_path, b"%PDF-1.4 test paper content").unwrap();

    // 2. Insert initial paper linked to 20CSC01
    let paper_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, note, filelink, subject_id)
         VALUES ('20CSC01', 'Operating Systems', 'CSE', 'R20', 2023, '2023-2024', 'mid1', '4', '', $1, $2)
         RETURNING id"
    )
    .bind(&initial_slug)
    .bind(sub1_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let router = get_router(env_vars, database);

    // Step A: Admin edits course_code to 20CSC02 -> subject_id must recalculate to sub2_id
    let edit_req_1 = EditReq {
        id: paper_id,
        course_code: Some("20CSC02".into()),
        course_name: Some("Database Systems".into()),
        branch: None,
        regulation: None,
        year: None,
        academic_year: None,
        semester: None,
        exam: None,
        note: None,
        session: None,
        exam_set: None,
        variant: None,
        approve_status: None,
        replace: vec![],
    };
    let req_1 = Request::builder()
        .method("POST")
        .uri("/edit")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_string(&edit_req_1).unwrap()))
        .unwrap();
    let resp_1 = router.clone().oneshot(req_1).await.unwrap();
    assert_eq!(resp_1.status(), StatusCode::OK);

    let updated_subject_id_1: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(updated_subject_id_1, Some(sub2_id), "Editing course code must recalculate subject_id to Sub 2");

    // Step B: Admin edits to uncatalogued course -> subject_id must become NULL
    let edit_req_2 = EditReq {
        id: paper_id,
        course_code: Some("20UNCAT99".into()),
        course_name: Some("Uncatalogued Special Course".into()),
        branch: None,
        regulation: None,
        year: None,
        academic_year: None,
        semester: None,
        exam: None,
        note: None,
        session: None,
        exam_set: None,
        variant: None,
        approve_status: None,
        replace: vec![],
    };
    let req_2 = Request::builder()
        .method("POST")
        .uri("/edit")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_string(&edit_req_2).unwrap()))
        .unwrap();
    let resp_2 = router.clone().oneshot(req_2).await.unwrap();
    assert_eq!(resp_2.status(), StatusCode::OK);

    let updated_subject_id_2: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(updated_subject_id_2, None, "Editing to uncatalogued subject must set subject_id to NULL");

    // Step C: Admin attempts invalid edit (e.g. contradictory semester for 20CSC01) -> rejected with HTTP 400
    let edit_req_invalid_sem = EditReq {
        id: paper_id,
        course_code: Some("20CSC01".into()), // Sem 4 subject
        course_name: Some("Operating Systems".into()),
        branch: Some("CSE".into()),
        regulation: Some("R20".into()),
        year: None,
        academic_year: None,
        semester: Some("6".into()), // Contradicts Sem 4!
        exam: None,
        note: None,
        session: None,
        exam_set: None,
        variant: None,
        approve_status: None,
        replace: vec![],
    };
    let req_3 = Request::builder()
        .method("POST")
        .uri("/edit")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_string(&edit_req_invalid_sem).unwrap()))
        .unwrap();
    let resp_3 = router.clone().oneshot(req_3).await.unwrap();
    assert_eq!(resp_3.status(), StatusCode::BAD_REQUEST, "Contradictory semester edit must return HTTP 400");
    let json_3: Value = serde_json::from_slice(&to_bytes(resp_3.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert!(json_3["message"].as_str().unwrap().contains("contradicts subject catalogue definition"));

    // Step D: Admin attempts invalid edit (ineligible branch) -> rejected with HTTP 400
    let edit_req_invalid_branch = EditReq {
        id: paper_id,
        course_code: Some("20CSC01".into()), // Eligible for CSE, IT
        course_name: Some("Operating Systems".into()),
        branch: Some("CIVIL".into()), // Ineligible!
        regulation: Some("R20".into()),
        year: None,
        academic_year: None,
        semester: Some("4".into()),
        exam: None,
        note: None,
        session: None,
        exam_set: None,
        variant: None,
        approve_status: None,
        replace: vec![],
    };
    let req_4 = Request::builder()
        .method("POST")
        .uri("/edit")
        .header(header::AUTHORIZATION, format!("Bearer {admin_jwt}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_string(&edit_req_invalid_branch).unwrap()))
        .unwrap();
    let resp_4 = router.clone().oneshot(req_4).await.unwrap();
    assert_eq!(resp_4.status(), StatusCode::BAD_REQUEST, "Ineligible branch edit must return HTTP 400");
    let json_4: Value = serde_json::from_slice(&to_bytes(resp_4.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert!(json_4["message"].as_str().unwrap().contains("not eligible for subject"));
}

#[tokio::test]
async fn test_branch_matching_edge_cases() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();

    let temp_storage = tempdir().unwrap();
    let env_vars = EnvVars::for_test("54333", temp_storage.path()).unwrap();
    let database = db::Database::from_url(TEST_DB_URL).await.unwrap();
    let router = get_router(env_vars, database);

    // Insert test papers:
    // Paper 1: Shared subject (CSE, IT, ECE)
    sqlx::query(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, approve_status)
         VALUES ('20MTC05', 'Probability & Statistics', 'CSE, IT, ECE', 'R20', 2023, '2023-2024', 'see', '3', 'p1.pdf', true)"
    ).execute(&pool).await.unwrap();

    // Paper 2: Department-specific CSE
    sqlx::query(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, approve_status)
         VALUES ('20CSC01', 'Operating Systems', 'CSE', 'R20', 2023, '2023-2024', 'see', '4', 'p2.pdf', true)"
    ).execute(&pool).await.unwrap();

    // Paper 3: Distinct specialization CSE-AIML
    sqlx::query(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, approve_status)
         VALUES ('20AIC01', 'Artificial Intelligence', 'CSE-AIML', 'R20', 2023, '2023-2024', 'see', '4', 'p3.pdf', true)"
    ).execute(&pool).await.unwrap();

    // Paper 4: Universal / Institution-wide paper (empty branch)
    sqlx::query(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, approve_status)
         VALUES ('20EGC01', 'English Communication', '', 'R20', 2023, '2023-2024', 'see', '1', 'p4.pdf', true)"
    ).execute(&pool).await.unwrap();

    // 1. Search for 'CSE' under query 'R20':
    // Matches Paper 1 ('CSE, IT, ECE'), Paper 2 ('CSE'), and Paper 4 ('')
    // MUST NOT match Paper 3 ('CSE-AIML')
    let cse_req = Request::builder().method("GET").uri("/search?query=R20&branch=CSE").body(Body::empty()).unwrap();
    let cse_resp = router.clone().oneshot(cse_req).await.unwrap();
    let cse_json: Value = serde_json::from_slice(&to_bytes(cse_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let cse_papers = cse_json["data"].as_array().unwrap();
    let cse_codes: Vec<&str> = cse_papers.iter().map(|p| p["course_code"].as_str().unwrap()).collect();
    assert!(cse_codes.contains(&"20MTC05"), "CSE must match shared paper 'CSE, IT, ECE'");
    assert!(cse_codes.contains(&"20CSC01"), "CSE must match CSE paper");
    assert!(cse_codes.contains(&"20EGC01"), "CSE must match institution-wide paper with empty branch");
    assert!(!cse_codes.contains(&"20AIC01"), "CSE must NOT match CSE-AIML");

    // 2. Search for 'IT, CSE' (Commutative match for multi-branch paper):
    let it_cse_req = Request::builder().method("GET").uri("/search?query=R20&branch=IT,%20CSE").body(Body::empty()).unwrap();
    let it_cse_resp = router.clone().oneshot(it_cse_req).await.unwrap();
    let it_cse_json: Value = serde_json::from_slice(&to_bytes(it_cse_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let it_cse_papers = it_cse_json["data"].as_array().unwrap();
    let it_cse_codes: Vec<&str> = it_cse_papers.iter().map(|p| p["course_code"].as_str().unwrap()).collect();
    assert!(it_cse_codes.contains(&"20MTC05"), "IT, CSE must match 'CSE, IT, ECE'");
    assert!(it_cse_codes.contains(&"20EGC01"), "IT, CSE must match empty branch paper");

    // 3. Search with whitespace and lowercase normalization ('  cse , it  '):
    let norm_req = Request::builder().method("GET").uri("/search?query=R20&branch=%20%20cse%20,%20it%20%20").body(Body::empty()).unwrap();
    let norm_resp = router.clone().oneshot(norm_req).await.unwrap();
    let norm_json: Value = serde_json::from_slice(&to_bytes(norm_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let norm_papers = norm_json["data"].as_array().unwrap();
    let norm_codes: Vec<&str> = norm_papers.iter().map(|p| p["course_code"].as_str().unwrap()).collect();
    assert!(norm_codes.contains(&"20MTC05"), "Whitespace and lowercase branch must match 'CSE, IT, ECE'");
    assert!(norm_codes.contains(&"20CSC01"), "Whitespace and lowercase branch must match 'CSE'");

    // 4. Search with duplicate tokens ('CSE, CSE'):
    let dup_req = Request::builder().method("GET").uri("/search?query=R20&branch=CSE,%20CSE").body(Body::empty()).unwrap();
    let dup_resp = router.clone().oneshot(dup_req).await.unwrap();
    let dup_json: Value = serde_json::from_slice(&to_bytes(dup_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let dup_papers = dup_json["data"].as_array().unwrap();
    let dup_codes: Vec<&str> = dup_papers.iter().map(|p| p["course_code"].as_str().unwrap()).collect();
    assert!(dup_codes.contains(&"20CSC01"), "Duplicate branch tokens must match correctly");
    assert!(dup_codes.contains(&"20MTC05"), "Duplicate branch tokens must match shared paper");

    // 5. Search with no branch filter (open search):
    let all_req = Request::builder().method("GET").uri("/search?query=R20").body(Body::empty()).unwrap();
    let all_resp = router.clone().oneshot(all_req).await.unwrap();
    let all_json: Value = serde_json::from_slice(&to_bytes(all_resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(all_json["data"].as_array().unwrap().len(), 4, "No-filter search matches all 4 papers");
}

#[tokio::test]
async fn test_foreign_key_cascade_on_delete_subject() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    // 1. Seed subject with branches
    let sub_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20CSC08', 'Compiler Design', 'R20', '6', false, false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO subject_branches (subject_id, branch) VALUES ($1, 'CSE')")
        .bind(sub_id)
        .execute(&pool)
        .await
        .unwrap();

    // 2. Insert paper referencing subject_id
    let paper_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20CSC08', 'Compiler Design', 'CSE', 'R20', 2023, '2023-2024', 'see', '6', 'compiler.pdf', $1)
         RETURNING id"
    )
    .bind(sub_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 3. Delete the subject from subjects table
    sqlx::query("DELETE FROM subjects WHERE id = $1")
        .bind(sub_id)
        .execute(&pool)
        .await
        .unwrap();

    // 4. Verify ON DELETE SET NULL on iqps table:
    // The paper must NOT be deleted, and its subject_id must become NULL
    let (exists, assigned_subject_id): (bool, Option<i32>) = sqlx::query_as(
        "SELECT true, subject_id FROM iqps WHERE id = $1"
    )
    .bind(paper_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert!(exists, "Paper must survive deletion of subject in catalogue");
    assert_eq!(assigned_subject_id, None, "iqps.subject_id must be set to NULL via ON DELETE SET NULL");

    // 5. Verify ON DELETE CASCADE on subject_branches table:
    let branch_rows_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM subject_branches WHERE subject_id = $1"
    )
    .bind(sub_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(branch_rows_count, 0, "subject_branches rows must be deleted via ON DELETE CASCADE");
}

#[tokio::test]
async fn test_catalogue_import_dry_run_and_commit() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    // Clean up
    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    let csv_content = "course_code,course_name,regulation,semester,eligible_branches,is_open_elective,is_institution_wide
22MTC01,Synthetic Linear Algebra,R22,1,,false,true
22CSC01,Synthetic Programming,R22,1,CSE,false,false
22CSC02,Synthetic Data Structures,R22,2,\"CSE, IT, AI&DS\",false,false
22OEC01,Synthetic Climate Studies,R22,6,,true,true
";
    let raw_records = iqps_backend::catalogue::parse_catalogue_csv(csv_content).unwrap();
    let (valid_records, errors) = iqps_backend::catalogue::validate_catalogue_batch(&raw_records);
    assert_eq!(errors.len(), 0);
    assert_eq!(valid_records.len(), 4);

    // 1. Dry-Run Execution: Transaction must rollback, zero database entries created
    let dry_run_report = iqps_backend::catalogue::import_catalogue_records(
        &pool,
        &valid_records,
        true,  // dry_run
        false, // allow_update
    )
    .await
    .unwrap();

    assert!(dry_run_report.is_dry_run);
    assert!(!dry_run_report.committed);
    assert_eq!(dry_run_report.inserted_subjects.len(), 4);

    let count_after_dry_run: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subjects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count_after_dry_run, 0, "Dry run must rollback and create zero subjects in database");

    // 2. Live Execution: Transaction commits, 4 subjects and branch mappings created
    let live_report = iqps_backend::catalogue::import_catalogue_records(
        &pool,
        &valid_records,
        false, // live
        false, // allow_update
    )
    .await
    .unwrap();

    assert!(!live_report.is_dry_run);
    assert!(live_report.committed);
    assert_eq!(live_report.inserted_subjects.len(), 4);

    let count_after_live: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subjects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count_after_live, 4, "Live import must persist 4 subjects");

    // Verify multi-branch mappings for 22CSC02
    let sub_id_22csc02: i32 = sqlx::query_scalar("SELECT id FROM subjects WHERE course_code = '22CSC02'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let branches: Vec<String> = sqlx::query_scalar("SELECT branch FROM subject_branches WHERE subject_id = $1 ORDER BY branch ASC")
        .bind(sub_id_22csc02)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(branches, vec!["AI&DS", "CSE", "IT"]);

    // Verify institution-wide flag for 22MTC01
    let is_inst: bool = sqlx::query_scalar("SELECT is_institution_wide FROM subjects WHERE course_code = '22MTC01'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(is_inst, "22MTC01 must have is_institution_wide = true");
}

#[tokio::test]
async fn test_catalogue_import_idempotency_and_update() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    let initial_csv = "course_code,course_name,regulation,semester,eligible_branches,is_open_elective,is_institution_wide
22CSC05,Operating Systems,R22,4,\"CSE, IT\",false,false
";
    let raw = iqps_backend::catalogue::parse_catalogue_csv(initial_csv).unwrap();
    let (valid, _) = iqps_backend::catalogue::validate_catalogue_batch(&raw);

    // Initial import
    iqps_backend::catalogue::import_catalogue_records(&pool, &valid, false, false).await.unwrap();
    let original_id: i32 = sqlx::query_scalar("SELECT id FROM subjects WHERE course_code = '22CSC05'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // 1. Repeated import WITHOUT --update: Must skip existing without failing or duplicating
    let repeat_report = iqps_backend::catalogue::import_catalogue_records(&pool, &valid, false, false).await.unwrap();
    assert_eq!(repeat_report.inserted_subjects.len(), 0);
    assert_eq!(repeat_report.skipped_existing.len(), 1);
    assert_eq!(repeat_report.updated_subjects.len(), 0);

    let count_after_repeat: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subjects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count_after_repeat, 1, "Repeated import without update must not duplicate subjects");

    // 2. Import WITH --update: Updates course_name and expands branches to CSE, IT, ECE
    let updated_csv = "course_code,course_name,regulation,semester,eligible_branches,is_open_elective,is_institution_wide
22CSC05,Advanced Operating Systems,R22,4,\"CSE, IT, ECE\",false,false
";
    let raw_updated = iqps_backend::catalogue::parse_catalogue_csv(updated_csv).unwrap();
    let (valid_updated, _) = iqps_backend::catalogue::validate_catalogue_batch(&raw_updated);

    let update_report = iqps_backend::catalogue::import_catalogue_records(&pool, &valid_updated, false, true).await.unwrap();
    assert_eq!(update_report.updated_subjects.len(), 1);
    assert_eq!(update_report.inserted_subjects.len(), 0);

    // Verify subject ID is preserved (does not delete and recreate subject)
    let preserved_id: i32 = sqlx::query_scalar("SELECT id FROM subjects WHERE course_code = '22CSC05'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(preserved_id, original_id, "Update must preserve existing subject ID");

    // Verify course_name updated
    let updated_name: String = sqlx::query_scalar("SELECT course_name FROM subjects WHERE id = $1")
        .bind(original_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(updated_name, "Advanced Operating Systems");

    // Verify branches synchronized
    let updated_branches: Vec<String> = sqlx::query_scalar("SELECT branch FROM subject_branches WHERE subject_id = $1 ORDER BY branch ASC")
        .bind(original_id)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(updated_branches, vec!["CSE", "ECE", "IT"]);
}

#[tokio::test]
async fn test_legacy_paper_backfill_safe_matching_and_ambiguity() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    // 1. Seed Catalogue:
    // Sub 1: 20CSC01 (Operating Systems, R20, Sem 4, eligible for CSE, IT)
    let sub1_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20CSC01', 'Operating Systems', 'R20', '4', false, false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO subject_branches (subject_id, branch) VALUES ($1, 'CSE'), ($1, 'IT')")
        .bind(sub1_id)
        .execute(&pool)
        .await
        .unwrap();

    // 2. Seed Unlinked Papers:
    // Paper A: Matching metadata (20CSC01, R20, Sem 4, CSE) -> should LINK
    let paper_a_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20CSC01', 'Operating Systems', 'CSE', 'R20', 2023, '2023-2024', 'mid1', '4', 'p_a.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Paper B: Contradictory semester (20CSC01, R20, Sem 6, CSE) -> should CONFLICT
    let paper_b_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20CSC01', 'Operating Systems', 'CSE', 'R20', 2023, '2023-2024', 'mid1', '6', 'p_b.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Paper C: Ineligible branch (20CSC01, R20, Sem 4, CIVIL) -> should CONFLICT
    let paper_c_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20CSC01', 'Operating Systems', 'CIVIL', 'R20', 2023, '2023-2024', 'mid1', '4', 'p_c.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Paper D: Uncatalogued course code (20UNK99, R20, Sem 4, CSE) -> should SKIP
    let paper_d_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20UNK99', 'Unknown Course', 'CSE', 'R20', 2023, '2023-2024', 'mid1', '4', 'p_d.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Paper E: Unclassified paper with no catalogue match -> should SKIP
    let _paper_e_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20UNK88', 'Unknown Course 88', 'CSE', '', 2021, '2021-2022', 'mid1', '4', 'p_e.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Paper F: Unclassified paper with candidate match in R20 -> should report AMBIGUOUS
    let paper_f_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20CSC01', 'Operating Systems', 'CSE', '', 2021, '2021-2022', 'mid1', '4', 'p_f.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Paper G: Already-linked paper
    let _paper_g_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20CSC01', 'Operating Systems', 'CSE', 'R20', 2022, '2022-2023', 'mid1', '4', 'p_g.pdf', $1)
         RETURNING id"
    ).bind(sub1_id).fetch_one(&pool).await.unwrap();

    // 3. Dry-Run Backfill Test (unlinked only):
    let dry_run_report = iqps_backend::catalogue::backfill_legacy_papers(&pool, None, true, false).await.unwrap();
    assert_eq!(dry_run_report.total_scanned, 6);
    assert_eq!(dry_run_report.linked_count, 1);       // Paper A
    assert_eq!(dry_run_report.conflicting_count, 2);  // Papers B and C
    assert_eq!(dry_run_report.skipped_count, 2);      // Papers D and E
    assert_eq!(dry_run_report.ambiguous_count, 1);    // Paper F
    assert_eq!(dry_run_report.already_linked_count, 0);

    // Verify database was NOT changed during dry-run
    let paper_a_subj_dry: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_a_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paper_a_subj_dry, None, "Dry run must leave subject_id as NULL");

    // 4. Live Backfill Test (unlinked only):
    let live_report = iqps_backend::catalogue::backfill_legacy_papers(&pool, None, false, false).await.unwrap();
    assert_eq!(live_report.linked_count, 1);
    assert_eq!(live_report.conflicting_count, 2);
    assert_eq!(live_report.skipped_count, 2);
    assert_eq!(live_report.ambiguous_count, 1);

    // Verify Paper A was linked to sub1_id
    let paper_a_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_a_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paper_a_subj, Some(sub1_id), "Matching paper A must be linked to catalogue subject");

    // Verify Conflicting Papers B and C were left with subject_id = NULL
    let paper_b_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_b_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paper_b_subj, None, "Contradictory semester paper must remain subject_id = NULL");

    let paper_c_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_c_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paper_c_subj, None, "Ineligible branch paper must remain subject_id = NULL");

    // Verify Skipped and Ambiguous papers were left with subject_id = NULL
    let paper_d_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_d_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paper_d_subj, None, "Uncatalogued paper must remain subject_id = NULL");

    let paper_f_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(paper_f_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paper_f_subj, None, "Ambiguous unclassified paper must remain subject_id = NULL");

    // 5. Test with include_all = true (preserves Paper G and reports it as already_linked)
    let all_report = iqps_backend::catalogue::backfill_legacy_papers(&pool, None, true, true).await.unwrap();
    assert_eq!(all_report.total_scanned, 7);
    assert_eq!(all_report.already_linked_count, 2); // Paper A (now linked) and Paper G
}

#[tokio::test]
async fn test_backfill_and_upload_identical_eligibility_semantics() {
    let pool = match get_test_pool().await {
        Some(p) => p,
        None => return,
    };

    sqlx::query("DELETE FROM iqps").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subject_branches").execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM subjects").execute(&pool).await.unwrap();

    // 1. Seed restricted open elective: 20OEC05, R20, Sem 6, branches: ["CSE", "IT"]
    let oec_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20OEC05', 'Quantum Computing', 'R20', '6', true, false) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO subject_branches (subject_id, branch) VALUES ($1, 'CSE'), ($1, 'IT')")
        .bind(oec_id)
        .execute(&pool)
        .await
        .unwrap();

    // 2. Seed institution-wide subject: 20MTC01, R20, Sem 1, branches: []
    let mtc_id: i32 = sqlx::query_scalar(
        "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
         VALUES ('20MTC01', 'Calculus', 'R20', '1', false, true) RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let cat_oec = iqps_backend::qp::SubjectWithBranches {
        id: oec_id,
        course_code: "20OEC05".into(),
        course_name: "Quantum Computing".into(),
        regulation: "R20".into(),
        semester: "6".into(),
        is_open_elective: true,
        is_institution_wide: false,
        branches: vec!["CSE".into(), "IT".into()],
    };

    let cat_mtc = iqps_backend::qp::SubjectWithBranches {
        id: mtc_id,
        course_code: "20MTC01".into(),
        course_name: "Calculus".into(),
        regulation: "R20".into(),
        semester: "1".into(),
        is_open_elective: false,
        is_institution_wide: true,
        branches: vec![],
    };

    // Both Upload and Backfill use qp::validate_catalogue_subject.
    // Verify Upload-time validation semantics:
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_oec, "6", "CSE").is_ok());
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_oec, "6", "IT").is_ok());
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_oec, "6", "ECE").is_err());
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_mtc, "1", "CIVIL").is_ok());

    // Verify Backfill-time execution semantics on identical records:
    // Insert unlinked paper 1: 20OEC05 with ineligible branch ECE
    let p1_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20OEC05', 'Quantum Computing', 'ECE', 'R20', 2023, '2023-2024', 'see', '6', 'p1.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Insert unlinked paper 2: 20OEC05 with eligible branch CSE
    let p2_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20OEC05', 'Quantum Computing', 'CSE', 'R20', 2023, '2023-2024', 'see', '6', 'p2.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    // Insert unlinked paper 3: 20MTC01 institution-wide with CIVIL branch
    let p3_id: i32 = sqlx::query_scalar(
        "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, filelink, subject_id)
         VALUES ('20MTC01', 'Calculus', 'CIVIL', 'R20', 2023, '2023-2024', 'mid1', '1', 'p3.pdf', NULL)
         RETURNING id"
    ).fetch_one(&pool).await.unwrap();

    let report = iqps_backend::catalogue::backfill_legacy_papers(&pool, None, false, false).await.unwrap();
    assert_eq!(report.linked_count, 2);      // p2 and p3
    assert_eq!(report.conflicting_count, 1); // p1 (ineligible branch ECE for restricted open elective)

    let p1_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(p1_id).fetch_one(&pool).await.unwrap();
    assert_eq!(p1_subj, None, "Ineligible branch ECE must NOT be linked during backfill");

    let p2_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(p2_id).fetch_one(&pool).await.unwrap();
    assert_eq!(p2_subj, Some(oec_id), "Eligible branch CSE must be linked during backfill");

    let p3_subj: Option<i32> = sqlx::query_scalar("SELECT subject_id FROM iqps WHERE id = $1")
        .bind(p3_id).fetch_one(&pool).await.unwrap();
    assert_eq!(p3_subj, Some(mtc_id), "Institution-wide course must be linked during backfill for CIVIL");
}
