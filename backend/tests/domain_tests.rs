//! Comprehensive CBIT Domain Model Tests
//!
//! Tests:
//! 1. Regulation separation & identity.
//! 2. Empty or unknown regulation handling.
//! 3. Legacy record compatibility.
//! 4. Cross-regulation duplicate prevention.
//! 5. Cross-branch duplicate prevention.
//! 6. Different examination categories for the same subject.
//! 7. Academic year and examination year independence.
//! 8. Natural semester classification (Odd / Even).
//! 9. Ambiguous exam rejection and canonical exam normalization.
//! 10. Database migration sequentiality and tracking.

use iqps_backend::db::migrations;
use iqps_backend::db::queries::{self, SearchQueryParams};
use iqps_backend::qp::{self, BaseQP, Exam, Semester, SemesterClassification};
use iqps_backend::routing::sort_regulations;

#[test]
fn test_dynamic_regulation_sorting() {
    let mut regs = vec![
        "R18".to_string(),
        "R22A".to_string(),
        "R22".to_string(),
        "R20".to_string(),
        "R25".to_string(),
        "CBCS".to_string(),
    ];
    sort_regulations(&mut regs);
    assert_eq!(
        regs,
        vec![
            "R25".to_string(),
            "R22".to_string(),
            "R22A".to_string(),
            "R20".to_string(),
            "R18".to_string(),
            "CBCS".to_string(),
        ]
    );
}

#[test]
fn test_cbit_semester_classification() {
    // 1. Odd Semesters (1, 3, 5, 7)
    let odd_cases = ["1", "3", "5", "7", "sem1", "sem3", "sem5", "sem7", "i", "iii", "v", "vii"];
    for case in odd_cases {
        let sem = Semester::try_from(case).expect("Should parse odd semester");
        assert_eq!(
            sem.classification(),
            Some(SemesterClassification::Odd),
            "Semester '{}' must classify as Odd",
            case
        );
        assert!(sem.number().unwrap() % 2 == 1);
    }

    // 2. Even Semesters (2, 4, 6, 8)
    let even_cases = ["2", "4", "6", "8", "sem2", "sem4", "sem6", "sem8", "ii", "iv", "vi", "viii"];
    for case in even_cases {
        let sem = Semester::try_from(case).expect("Should parse even semester");
        assert_eq!(
            sem.classification(),
            Some(SemesterClassification::Even),
            "Semester '{}' must classify as Even",
            case
        );
        assert!(sem.number().unwrap() % 2 == 0);
    }

    // 3. Natural Derived Classification Property (not a separate semester number)
    assert_eq!(Semester::Sem1.number(), Some(1));
    assert_eq!(Semester::Sem8.number(), Some(8));
    assert_eq!(Semester::Unknown.number(), None);
    assert_eq!(Semester::Unknown.classification(), None);

    // 4. String representations
    assert_eq!(String::from(&Semester::Sem1), "1");
    assert_eq!(String::from(&Semester::Sem4), "4");
    assert_eq!(String::from(&Semester::Sem8), "8");
    assert_eq!(String::from(&Semester::Unknown), "");
}

#[test]
fn test_cbit_examination_categories() {
    // 1. Mid 1 and Mid 2 are strictly distinct categories and must NEVER be merged
    let mid1 = Exam::try_from("mid1").expect("Should parse mid1");
    let mid2 = Exam::try_from("mid2").expect("Should parse mid2");
    assert_eq!(mid1, Exam::Mid1);
    assert_eq!(mid2, Exam::Mid2);
    assert_ne!(mid1, mid2, "Mid 1 and Mid 2 must never be equal or merged");

    // Aliases
    assert_eq!(Exam::try_from("cie1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("cie2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("midsem1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("midsem2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("i-mid").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("ii-mid").unwrap(), Exam::Mid2);

    // Class Test 1 (CT1) maps to Mid 1
    assert_eq!(Exam::try_from("ct1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("ct-1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("ct 1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("class_test_1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("class-test-i").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("class test 1").unwrap(), Exam::Mid1);
    assert_eq!(Exam::try_from("class test-i").unwrap(), Exam::Mid1);

    // Class Test 2 (CT2) maps to Mid 2
    assert_eq!(Exam::try_from("ct2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("ct-2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("ct 2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("class_test_2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("class-test-ii").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("class test 2").unwrap(), Exam::Mid2);
    assert_eq!(Exam::try_from("class test-ii").unwrap(), Exam::Mid2);

    // 2. Semester End Examination (SEE), including CBIT Main/Backlog & Backlog regular convention
    let see = Exam::try_from("see").expect("Should parse see");
    assert_eq!(see, Exam::SEE);
    assert_eq!(Exam::try_from("endsem").unwrap(), Exam::SEE);
    assert_eq!(Exam::try_from("main").unwrap(), Exam::SEE);
    assert_eq!(Exam::try_from("regular").unwrap(), Exam::SEE);
    assert_eq!(Exam::try_from("backlog").unwrap(), Exam::SEE);

    // 3. Supplementary Examination
    let supply = Exam::try_from("supplementary").expect("Should parse supplementary");
    assert_eq!(supply, Exam::Supplementary);
    assert_eq!(Exam::try_from("supply").unwrap(), Exam::Supplementary);

    // 3b. Deterministic heading normalization regression cases (Main / Backlog -> see, Supplementary / Backlog -> supplementary)
    use iqps_backend::qp::normalize_exam_category;
    assert_eq!(
        normalize_exam_category("B.E. / B.Tech I Sem (Main / Backlog) Examination January 2025"),
        Some("see")
    );
    assert_eq!(normalize_exam_category("Main / Backlog Examination"), Some("see"));
    assert_eq!(normalize_exam_category("Main & Backlog Examination"), Some("see"));
    assert_eq!(normalize_exam_category("Main (Backlog)"), Some("see"));
    assert_eq!(normalize_exam_category("Regular / Backlog Examination"), Some("see"));
    assert_eq!(normalize_exam_category("Main Examination"), Some("see"));
    assert_eq!(normalize_exam_category("Regular Examination"), Some("see"));
    assert_eq!(normalize_exam_category("Backlog Examination"), Some("see"));
    assert_eq!(normalize_exam_category("Supplementary Examination"), Some("supplementary"));
    assert_eq!(normalize_exam_category("Supply Examination"), Some("supplementary"));
    assert_eq!(normalize_exam_category("Supplementary / Backlog Examination"), Some("supplementary"));

    // 4. Extensibility without database redesign
    let future_exam = Exam::try_from("practical_viva").expect("Should parse custom exam");
    match &future_exam {
        Exam::Other(name) => assert_eq!(name, "practical_viva"),
        _ => panic!("Expected Exam::Other for custom category"),
    }
    assert_eq!(String::from(&future_exam), "practical_viva");
}

#[test]
fn test_ambiguous_and_invalid_exam_types() {
    // Bare "midsem", "cie", "ct", "class_test" without 1 or 2 is ambiguous for CBIT and must be rejected
    assert!(
        Exam::try_from("midsem").is_err(),
        "Bare 'midsem' must be rejected as ambiguous"
    );
    assert!(
        Exam::try_from("cie").is_err(),
        "Bare 'cie' must be rejected as ambiguous"
    );
    assert!(
        Exam::try_from("ct").is_err(),
        "Bare 'ct' must be rejected as ambiguous"
    );
    assert!(
        Exam::try_from("class_test").is_err(),
        "Bare 'class_test' must be rejected as ambiguous"
    );
    assert!(
        Exam::try_from("class test").is_err(),
        "Bare 'class test' must be rejected as ambiguous"
    );

    // Malformed strings with invalid characters must be rejected
    assert!(Exam::try_from("invalid exam!@#$").is_err());
    assert!(Exam::try_from("a").is_err(), "Too short category must be rejected");
}

#[test]
fn test_empty_or_unknown_regulation_handling() {
    // Empty regulation is invalid for verified records
    assert!(!qp::is_valid_regulation(""));
    assert!(!qp::is_valid_regulation("   "));
    assert!(!qp::is_valid_regulation("!@#$"));

    // Valid CBIT regulations
    assert!(qp::is_valid_regulation("R22"));
    assert!(qp::is_valid_regulation("R22A"));
    assert!(qp::is_valid_regulation("R20"));
    assert!(qp::is_valid_regulation("R18"));
    assert!(qp::is_valid_regulation("R16"));
    assert!(qp::is_valid_regulation("R13"));

    // Open/extensible regulation validation (accepts new/future regulations)
    assert!(qp::is_valid_regulation("R25"));
    assert!(qp::is_valid_regulation("R25A"));
    assert!(qp::is_valid_regulation("R26"));
    assert!(qp::is_valid_regulation("AUTONOMOUS-2025"));

    // Canonicalization preservation - distinct regulations must never be collapsed
    assert_eq!(qp::canonicalize_regulation("R22"), "R22");
    assert_eq!(qp::canonicalize_regulation("R22A"), "R22A");
    assert_eq!(qp::canonicalize_regulation("r22a"), "R22A");
    assert_eq!(qp::canonicalize_regulation("R-22A"), "R22A");
    assert_eq!(qp::canonicalize_regulation("R20"), "R20");
    assert_eq!(qp::canonicalize_regulation("R25A"), "R25A");
    assert_eq!(qp::canonicalize_regulation("R26"), "R26");
    assert_eq!(qp::canonicalize_regulation("AUTONOMOUS-2025"), "AUTONOMOUS-2025");

    // BaseQP unclassified detection
    let unclassified_paper = BaseQP {
        id: 1,
        filelink: "slug".to_string(),
        from_library: false,
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CSE".to_string(),
        regulation: "".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        semester: Semester::Sem4,
        exam: Exam::Mid1,
        note: "".to_string(),
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
        duplicate_classification: None,
    };
    assert!(
        unclassified_paper.is_unclassified(),
        "Paper with empty regulation must be flagged as unclassified"
    );

    let classified_paper = BaseQP {
        regulation: "R20".to_string(),
        ..unclassified_paper
    };
    assert!(
        !classified_paper.is_unclassified(),
        "Paper with valid regulation must not be flagged as unclassified"
    );
}

#[test]
fn test_legacy_record_compatibility() {
    // Legacy autumn and spring semesters map gracefully to Sem 1 and Sem 2
    assert_eq!(Semester::try_from("autumn").unwrap(), Semester::Sem1);
    assert_eq!(Semester::try_from("spring").unwrap(), Semester::Sem2);

    // Legacy endsem maps to canonical SEE
    assert_eq!(Exam::try_from("endsem").unwrap(), Exam::SEE);

    // Search query with no regulation filter allows all papers (including legacy records)
    let params_all = SearchQueryParams::default();
    let sql_all = queries::get_qp_search_query(&params_all);
    assert!(
        !sql_all.contains("UPPER(regulation)"),
        "Open search without regulation filter must not exclude legacy records: {}",
        sql_all
    );
}

#[test]
fn test_cross_regulation_and_cross_branch_duplicate_prevention() {
    // Duplicate definition query:
    // When regulation and branch are specified, query MUST bind regulation ($2) and branch ($3)
    let sim_query = queries::get_similar_papers_query(true, true, true, true, true);
    assert!(
        sim_query.contains("AND regulation=$2"),
        "Similarity query must match regulation ($2): {}",
        sim_query
    );
    assert!(
        sim_query.contains("LOWER($3)"),
        "Similarity query must match branch ($3): {}",
        sim_query
    );
    assert!(
        sim_query.contains("AND year=$4"),
        "Similarity query must match year ($4): {}",
        sim_query
    );
    assert!(
        sim_query.contains("AND semester=$5"),
        "Similarity query must match semester ($5): {}",
        sim_query
    );
    assert!(
        sim_query.contains("AND exam=$6"),
        "Similarity query must match exam ($6): {}",
        sim_query
    );

    // If different regulations, R18 and R20 papers for the same course code will never collide
    // because $2 differs between them.
    // If different branches, CSE and ECE papers will never collide because $3 differs.
}

#[test]
fn test_academic_year_and_examination_year_independence() {
    // Academic year format validation
    assert!(qp::is_valid_academic_year("2023-2024"));
    assert!(qp::is_valid_academic_year("2024-2025"));
    assert!(!qp::is_valid_academic_year("2023-2025"), "Gap != 1 is invalid");
    assert!(!qp::is_valid_academic_year("2023"), "Single calendar year is not an academic year cycle");

    // Search query with both independent filters using parameterized query builder
    let params = SearchQueryParams {
        academic_year: Some("2023-2024".to_string()),
        year: Some(2024),
        ..Default::default()
    };
    let (sql, binds) = queries::build_parameterized_search_query(&params);
    assert!(
        sql.contains("academic_year = $2"),
        "Search query must filter academic_year via parameter: {}",
        sql
    );
    assert!(
        sql.contains("year = $3"),
        "Search query must filter calendar exam year via parameter: {}",
        sql
    );
    assert_eq!(
        binds,
        vec![
            queries::SearchBindValue::String("2023-2024".into()),
            queries::SearchBindValue::Int(2024),
        ]
    );
}

#[test]
fn test_regulation_aware_search_queries() {
    let params_r20 = SearchQueryParams {
        exam_filter: vec![Exam::Mid1, Exam::Mid2],
        branch: Some("CSE".to_string()),
        regulation: Some("R20".to_string()),
        semester: Some("3".to_string()),
        academic_year: Some("2023-2024".to_string()),
        year: Some(2023),
        ..Default::default()
    };
    let (query_sql, binds) = queries::build_parameterized_search_query(&params_r20);

    assert!(query_sql.contains("exam = $2 OR exam = $3"));
    assert!(query_sql.contains("regexp_split_to_array(LOWER(branch), '\\s*[,/]\\s*') && ARRAY["));
    assert!(query_sql.contains("UPPER(regulation) = UPPER("));
    assert!(query_sql.contains("semester = "));
    assert!(query_sql.contains("academic_year = "));
    assert!(query_sql.contains("year = "));

    assert!(binds.contains(&queries::SearchBindValue::String("mid1".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("mid2".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("cse".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("R20".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("3".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("2023-2024".into())));
    assert!(binds.contains(&queries::SearchBindValue::Int(2023)));

    // Odd / Even classification expansion
    let params_odd = SearchQueryParams {
        semester: Some("odd".to_string()),
        regulation: Some("R22".to_string()),
        ..Default::default()
    };
    let sql_odd = queries::get_qp_search_query(&params_odd);
    assert!(sql_odd.contains("semester IN ('1', '3', '5', '7')"));

    let params_even = SearchQueryParams {
        semester: Some("even".to_string()),
        ..Default::default()
    };
    let sql_even = queries::get_qp_search_query(&params_even);
    assert!(sql_even.contains("semester IN ('2', '4', '6', '8')"));
}

#[test]
fn test_versioned_migrations_definition() {
    // Verify migration tracking table SQL
    assert!(migrations::CREATE_MIGRATIONS_TABLE.contains("CREATE TABLE IF NOT EXISTS _schema_migrations"));
    assert!(migrations::CREATE_MIGRATIONS_TABLE.contains("version INTEGER PRIMARY KEY"));

    // Verify sequential migrations
    assert!(!migrations::MIGRATIONS.is_empty());
    for (i, migration) in migrations::MIGRATIONS.iter().enumerate() {
        assert_eq!(
            migration.version,
            (i + 1) as i32,
            "Migrations must be strictly sequential"
        );
        assert!(!migration.name.is_empty());
        assert!(!migration.sql.is_empty());
    }

    // Verify migration 2 contains academic identity index
    let m2 = &migrations::MIGRATIONS[1];
    assert!(m2.sql.contains("idx_iqps_academic_identity"));
    assert!(m2.sql.contains("course_code, regulation, branch, semester, exam, year"));

    // Verify migration 3 contains file hash index, variants, and normalized subjects tables
    let m3 = &migrations::MIGRATIONS[2];
    assert!(m3.sql.contains("file_hash"));
    assert!(m3.sql.contains("session"));
    assert!(m3.sql.contains("exam_set"));
    assert!(m3.sql.contains("variant"));
    assert!(m3.sql.contains("idx_iqps_file_hash"));
    assert!(m3.sql.contains("idx_iqps_variants"));
    assert!(m3.sql.contains("CREATE TABLE IF NOT EXISTS subjects"));
    assert!(m3.sql.contains("CREATE TABLE IF NOT EXISTS subject_branches"));
}

#[test]
fn test_duplicate_classification_matrix() {
    use qp::DuplicateClassification;

    let existing = BaseQP {
        id: 10,
        filelink: "iqps/10.pdf".to_string(),
        from_library: false,
        course_code: "20CSC01".to_string(),
        course_name: "Operating Systems".to_string(),
        branch: "CSE".to_string(),
        regulation: "R20".to_string(),
        year: 2023,
        academic_year: "2023-2024".to_string(),
        semester: Semester::Sem4,
        exam: Exam::Mid1,
        note: "".to_string(),
        file_hash: "abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234".to_string(),
        session: "FN".to_string(),
        exam_set: "A".to_string(),
        variant: "".to_string(),
        subject_id: None,
        duplicate_classification: None,
    };

    // 1. Confirmed File Duplicate: Identical hash, matching academic metadata (trusted hash)
    let cls1 = DuplicateClassification::classify(
        "abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234",
        true,
        "20CSC01",
        "R20",
        2023,
        "4",
        "mid1",
        "FN",
        "A",
        "",
        &existing,
    );
    assert_eq!(cls1, DuplicateClassification::ConfirmedFileDuplicate);

    // 1b. Security Check: Untrusted client-supplied hash CANNOT establish ConfirmedFileDuplicate
    let cls_untrusted = DuplicateClassification::classify(
        "abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234",
        false, // Untrusted client hash!
        "20CSC01",
        "R20",
        2023,
        "4",
        "mid1",
        "FN",
        "A",
        "",
        &existing,
    );
    assert_eq!(
        cls_untrusted,
        DuplicateClassification::PossibleAcademicDuplicate,
        "Untrusted client hash must never establish ConfirmedFileDuplicate"
    );

    // 2. Metadata Conflict: Identical file hash, but conflicting year (2024 instead of 2023)
    let cls2 = DuplicateClassification::classify(
        "abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234",
        true,
        "20CSC01",
        "R20",
        2024, // Conflicting year!
        "4",
        "mid1",
        "FN",
        "A",
        "",
        &existing,
    );
    assert_eq!(cls2, DuplicateClassification::MetadataConflict);

    // 3. Metadata Conflict: Identical file hash, but conflicting course code (20ITC01 instead of 20CSC01)
    let cls3 = DuplicateClassification::classify(
        "abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234abcd1234",
        true,
        "20ITC01", // Conflicting course!
        "R20",
        2023,
        "4",
        "mid1",
        "FN",
        "A",
        "",
        &existing,
    );
    assert_eq!(cls3, DuplicateClassification::MetadataConflict);

    // 4. Distinct Variant: Different hash, matching metadata, but Set B instead of Set A
    let cls4 = DuplicateClassification::classify(
        "different_hash_99999999999999999999999999999999999999999999999999",
        true,
        "20CSC01",
        "R20",
        2023,
        "4",
        "mid1",
        "FN",
        "B", // Distinct exam set!
        "",
        &existing,
    );
    assert_eq!(cls4, DuplicateClassification::DistinctVariant);

    // 5. Distinct Variant: Different hash, matching metadata, but AN session instead of FN
    let cls5 = DuplicateClassification::classify(
        "different_hash_88888888888888888888888888888888888888888888888888",
        true,
        "20CSC01",
        "R20",
        2023,
        "4",
        "mid1",
        "AN", // Distinct session!
        "A",
        "",
        &existing,
    );
    assert_eq!(cls5, DuplicateClassification::DistinctVariant);

    // 6. Possible Academic Duplicate: Different hash, identical metadata, no distinct variant
    let cls6 = DuplicateClassification::classify(
        "different_hash_77777777777777777777777777777777777777777777777777",
        true,
        "20CSC01",
        "R20",
        2023,
        "4",
        "mid1",
        "FN",
        "A", // Same set and session
        "",
        &existing,
    );
    assert_eq!(cls6, DuplicateClassification::PossibleAcademicDuplicate);

    // 7. Legacy Record Compatibility: Existing record has empty file_hash
    let legacy_existing = BaseQP {
        file_hash: "".to_string(),
        session: "".to_string(),
        exam_set: "".to_string(),
        variant: "".to_string(),
        subject_id: None,
        ..existing.clone()
    };
    let cls7 = DuplicateClassification::classify(
        "any_hash_1111111111111111111111111111111111111111111111111111111",
        true,
        "20CSC01",
        "R20",
        2023,
        "4",
        "mid1",
        "",
        "",
        "",
        &legacy_existing,
    );
    assert_eq!(cls7, DuplicateClassification::PossibleAcademicDuplicate);

    // 8. No collision: completely different course code and different hash
    let cls8 = DuplicateClassification::classify(
        "totally_new_hash_000000000000000000000000000000000000000000000000",
        true,
        "22MTC01",
        "R22",
        2022,
        "1",
        "see",
        "",
        "",
        "",
        &existing,
    );
    assert_eq!(cls8, DuplicateClassification::None);
}

#[test]
fn test_shared_subjects_multi_branch_eligibility() {
    // 1. Multi-branch comma-separated list
    let branches = "CSE, IT, ECE, EEE";
    assert!(qp::is_branch_eligible(branches, "CSE"));
    assert!(qp::is_branch_eligible(branches, "IT"));
    assert!(qp::is_branch_eligible(branches, "ECE"));
    assert!(qp::is_branch_eligible(branches, "EEE"));
    assert!(!qp::is_branch_eligible(branches, "MECH"));
    assert!(!qp::is_branch_eligible(branches, "CIVIL"));

    // Case insensitivity and whitespace tolerance
    assert!(qp::is_branch_eligible(" cse , it ", "CSE"));
    assert!(qp::is_branch_eligible(" cse , it ", "it"));

    // Universal / Open subjects with empty branch
    assert!(qp::is_branch_eligible("", "CSE"));
    assert!(qp::is_branch_eligible("", "MECH"));
}

#[test]
fn test_variant_and_multibranch_search_query_generation() {
    let params = SearchQueryParams {
        branch: Some("CSE".to_string()),
        session: Some("FN".to_string()),
        exam_set: Some("A".to_string()),
        ..Default::default()
    };
    let (sql, binds) = queries::build_parameterized_search_query(&params);

    // Verify multi-branch support in WHERE clause using parameterized placeholder
    assert!(sql.contains("regexp_split_to_array(LOWER(branch), '\\s*[,/]\\s*') && ARRAY["));

    // Verify session and set filters using parameterized placeholders
    assert!(sql.contains("UPPER(session) = UPPER("));
    assert!(sql.contains("UPPER(exam_set) = UPPER("));

    assert!(binds.contains(&queries::SearchBindValue::String("cse".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("FN".into())));
    assert!(binds.contains(&queries::SearchBindValue::String("A".into())));

    // Verify that omitting session or set does NOT add restrictive conditions
    let open_params = SearchQueryParams {
        branch: Some("ECE".to_string()),
        ..Default::default()
    };
    let open_sql = queries::get_qp_search_query(&open_params);
    assert!(!open_sql.contains("session ="));
    assert!(!open_sql.contains("exam_set ="));
}

#[test]
fn test_catalogue_subject_validation_semantics() {
    // 1. Explicitly Institution-wide subject: accepts any branch
    let inst_subject = qp::SubjectWithBranches {
        id: 1,
        course_code: "22MTC01".into(),
        course_name: "Linear Algebra & Calculus".into(),
        regulation: "R22".into(),
        semester: "1".into(),
        is_open_elective: false,
        is_institution_wide: true,
        branches: vec![],
    };
    assert!(qp::validate_catalogue_subject(&inst_subject, "1", "CSE").is_ok());
    assert!(qp::validate_catalogue_subject(&inst_subject, "1", "MECH").is_ok());
    assert!(qp::validate_catalogue_subject(&inst_subject, "1", "CIVIL").is_ok());

    // 2a. Explicitly Institution-wide Open Elective: accepts any branch
    let inst_open_elective = qp::SubjectWithBranches {
        id: 2,
        course_code: "20OEC01".into(),
        course_name: "Disaster Mitigation".into(),
        regulation: "R20".into(),
        semester: "6".into(),
        is_open_elective: true,
        is_institution_wide: true,
        branches: vec![],
    };
    assert!(qp::validate_catalogue_subject(&inst_open_elective, "6", "CSE").is_ok());
    assert!(qp::validate_catalogue_subject(&inst_open_elective, "6", "ECE").is_ok());
    assert!(qp::validate_catalogue_subject(&inst_open_elective, "6", "MECH").is_ok());

    // 2b. Restricted Open Elective: enforces specified eligible branches (CSE and IT), rejects ECE
    let restricted_open_elective = qp::SubjectWithBranches {
        id: 20,
        course_code: "20OEC02".into(),
        course_name: "Quantum Computing".into(),
        regulation: "R20".into(),
        semester: "6".into(),
        is_open_elective: true,
        is_institution_wide: false,
        branches: vec!["CSE".into(), "IT".into()],
    };
    assert!(qp::validate_catalogue_subject(&restricted_open_elective, "6", "CSE").is_ok());
    assert!(qp::validate_catalogue_subject(&restricted_open_elective, "6", "IT").is_ok());
    let restricted_err = qp::validate_catalogue_subject(&restricted_open_elective, "6", "ECE");
    assert!(matches!(restricted_err, Err(qp::CatalogueValidationError::IneligibleBranch { .. })));

    // 3. Department-specific subject with explicit branches
    let dept_subject = qp::SubjectWithBranches {
        id: 3,
        course_code: "20CSC01".into(),
        course_name: "Operating Systems".into(),
        regulation: "R20".into(),
        semester: "4".into(),
        is_open_elective: false,
        is_institution_wide: false,
        branches: vec!["CSE".into(), "IT".into()],
    };
    assert!(qp::validate_catalogue_subject(&dept_subject, "4", "CSE").is_ok());
    assert!(qp::validate_catalogue_subject(&dept_subject, "4", "IT").is_ok());
    assert!(qp::validate_catalogue_subject(&dept_subject, "4", "CSE, IT").is_ok());
    let ineligible = qp::validate_catalogue_subject(&dept_subject, "4", "MECH");
    assert!(matches!(ineligible, Err(qp::CatalogueValidationError::IneligibleBranch { .. })));

    // 4. Incomplete catalogue entry: department subject with NO mapped branches and NOT institution-wide
    let incomplete_subject = qp::SubjectWithBranches {
        id: 4,
        course_code: "20CSC99".into(),
        course_name: "Unmapped Subject".into(),
        regulation: "R20".into(),
        semester: "5".into(),
        is_open_elective: false,
        is_institution_wide: false,
        branches: vec![],
    };
    let incomplete_res = qp::validate_catalogue_subject(&incomplete_subject, "5", "CSE");
    assert!(matches!(incomplete_res, Err(qp::CatalogueValidationError::IncompleteBranchMapping { .. })));

    // 5. Contradictory semester
    let wrong_sem = qp::validate_catalogue_subject(&dept_subject, "6", "CSE");
    assert!(matches!(wrong_sem, Err(qp::CatalogueValidationError::ContradictorySemester { .. })));
}

#[test]
fn test_search_query_defense_in_depth_sanitization() {
    // When clients send "undefined", "null", or "all", they must NOT be treated as literal filter values
    let params_poisoned = SearchQueryParams {
        branch: Some("undefined".to_string()),
        regulation: Some("null".to_string()),
        semester: Some("all".to_string()),
        academic_year: Some("".to_string()),
        ..Default::default()
    };
    let (query_sql, binds) = queries::build_parameterized_search_query(&params_poisoned);

    assert!(!query_sql.contains("LOWER($2)"), "Must not bind 'undefined' branch");
    assert!(!query_sql.contains("UPPER(regulation)"), "Must not bind 'null' regulation");
    assert!(!query_sql.contains("semester ="), "Must not bind 'all' semester");
    assert!(binds.is_empty(), "Poisoned or empty filter params must not produce binds: {:?}", binds);

    // Verify safe to_tsquery syntax guard prevents syntax error on empty queries
    assert!(query_sql.contains("websearch_to_tsquery('simple', $1)::text = '' THEN ''::tsquery"));
    assert!(query_sql.contains("WHERE ($1 = '' OR ranked.id IS NOT NULL)"));
}

#[test]
fn test_archive_statistics_queries() {
    // 1. Paper count must only count approved, published, non-deleted papers
    let paper_count_sql = queries::GET_APPROVED_COUNT;
    assert!(paper_count_sql.contains("approve_status = true"), "Must require approve_status = true");
    assert!(paper_count_sql.contains("is_deleted = false"), "Must require is_deleted = false");

    // 2. Course count must only count distinct courses with at least one approved, published, non-deleted paper
    let course_count_sql = queries::GET_TOTAL_COURSES_COUNT;
    assert!(course_count_sql.contains("approve_status = true"), "Must require approve_status = true");
    assert!(course_count_sql.contains("is_deleted = false"), "Must require is_deleted = false");
    assert!(course_count_sql.contains("is_deleted = false"), "Must filter out deleted papers");

    // 3. In CBIT, courses are identified distinctly by (course_code, regulation)
    assert!(course_count_sql.contains("course_code"), "Must contain course_code");
    assert!(course_count_sql.contains("regulation"), "Must contain regulation to prevent merging across regulations");
    assert!(course_count_sql.contains("DISTINCT"), "Must use DISTINCT aggregation");
}

#[test]
fn test_database_url_masking_and_security() {
    use iqps_backend::env::mask_database_url;

    // 1. Password masking for credentials in URL
    let url_with_pass = "postgres://archive_user:super_secret_pw123@aws-rds.cbit.ac.in:5432/cbit_iqps";
    let masked = mask_database_url(url_with_pass);
    assert!(!masked.contains("super_secret_pw123"), "Masked URL must never expose password");
    assert!(masked.contains("*****"), "Password should be replaced with asterisks");
    assert!(masked.contains("archive_user"), "Username is preserved");
    assert!(masked.contains("aws-rds.cbit.ac.in:5432/cbit_iqps"), "Host/database preserved");

    // 2. URL with URL-encoded characters in password
    let url_encoded = "postgres://user:p%40ss%23word@db.neon.tech:5432/iqps?sslmode=require";
    let masked_encoded = mask_database_url(url_encoded);
    assert!(!masked_encoded.contains("p%40ss%23word"));
    assert!(masked_encoded.contains("*****"));
    assert!(masked_encoded.contains("sslmode=require"));

    // 3. URL without password (local dev passwordless)
    let url_no_pass = "postgres://postgres@127.0.0.1:5432/iqps_local";
    let masked_no_pass = mask_database_url(url_no_pass);
    assert_eq!(masked_no_pass, "postgres://postgres@127.0.0.1:5432/iqps_local");

    // 4. Invalid URL fallback
    let invalid = "not-a-valid-url";
    let masked_invalid = mask_database_url(invalid);
    assert_eq!(masked_invalid, "postgres://[redacted]");
}

#[test]
fn test_app_env_representation() {
    use iqps_backend::env::AppEnv;

    assert_eq!(AppEnv::Development.to_string(), "development");
    assert_eq!(AppEnv::Staging.to_string(), "staging");
    assert_eq!(AppEnv::Production.to_string(), "production");
}

#[test]
fn test_cse_iot_csbct_normalizes_to_cet_and_preserves_unrelated_branches() {
    use iqps_backend::db::queries::{build_parameterized_search_query, SearchQueryParams};
    use iqps_backend::qp::{is_branch_eligible, normalize_branches, parse_branches};
    use iqps_backend::registry::canonicalize_branch;

    // Direct variants -> CET
    assert_eq!(canonicalize_branch("CSE (IoT, CSBCT)"), "CET");
    assert_eq!(canonicalize_branch("CSE(IOT, CSBCT)"), "CET");
    assert_eq!(canonicalize_branch("cse ( iot , csbct )"), "CET");
    assert_eq!(canonicalize_branch("CSE (IoT & CSBCT)"), "CET");
    assert_eq!(canonicalize_branch("csbct"), "CET");

    // Multi-branch list with parentheses must NOT split inside (IoT, CSBCT)
    assert_eq!(
        normalize_branches("IT, AI, DS, CSE(IOT, CSBCT)"),
        "IT, AI, DS, CET"
    );
    assert_eq!(
        parse_branches("CET, IT, CSE (IoT, CSBCT)"),
        vec!["CET".to_string(), "IT".to_string()]
    );

    // Unrelated branches must remain untouched and NOT map to CET
    assert_eq!(canonicalize_branch("CSE"), "CSE");
    assert_eq!(canonicalize_branch("CSM"), "CSM");
    assert_eq!(canonicalize_branch("IT"), "IT");
    assert_eq!(canonicalize_branch("AI"), "AI");
    assert_eq!(canonicalize_branch("DS"), "DS");
    assert_eq!(canonicalize_branch("CSE(AIML)"), "CSM");

    // CET eligibility and parameterized search query include normalized CET papers and exclude unrelated ones
    assert!(is_branch_eligible("IT, AI, DS, CSE(IOT, CSBCT)", "CET"));
    assert!(is_branch_eligible("IT, AI, DS, CET", "CET"));
    assert!(!is_branch_eligible("CSE, CSM, IT, AI, DS", "CET"));

    let (sql, binds) = build_parameterized_search_query(&SearchQueryParams {
        branch: Some("CET".to_string()),
        ..Default::default()
    });
    assert!(sql.contains("regexp_split_to_array(LOWER(branch), '\\s*[,/]\\s*') && ARRAY["));
    let bind_strings: Vec<String> = binds
        .iter()
        .filter_map(|b| match b {
            iqps_backend::db::queries::SearchBindValue::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert!(bind_strings.iter().any(|s| s == "cet"));
    assert!(bind_strings.iter().any(|s| s == "cse (iot, csbct)"));
}

#[test]
fn test_aids_branch_normalization_and_filter_mapping() {
    use iqps_backend::db::queries::{build_parameterized_search_query, SearchQueryParams};
    use iqps_backend::qp::{is_branch_eligible, normalize_branches, parse_branches};
    use iqps_backend::registry::canonicalize_branch;

    // Recognized AI&DS variants -> AIDS
    assert_eq!(canonicalize_branch("AI&DS"), "AIDS");
    assert_eq!(canonicalize_branch("AI & DS"), "AIDS");
    assert_eq!(canonicalize_branch("AI AND DS"), "AIDS");
    assert_eq!(
        canonicalize_branch("Artificial Intelligence & Data Science"),
        "AIDS"
    );
    assert_eq!(
        canonicalize_branch("Artificial Intelligence and Data Science"),
        "AIDS"
    );

    // Compound header with CSE (IoT & CSBCT) -> IT, AIDS, CET
    assert_eq!(
        normalize_branches("IT, AI&DS and CSE (IoT & CSBCT)"),
        "IT, AIDS, CET"
    );
    assert_eq!(
        normalize_branches("B.E. (IT, AI&DS and CSE (IoT & CSBCT))".trim_start_matches("B.E. ")),
        "IT, AIDS, CET"
    );
    assert_eq!(
        parse_branches("IT, AI & DS and CSE (IoT & CSBCT)"),
        vec!["IT".to_string(), "AIDS".to_string(), "CET".to_string()]
    );

    // Standalone AI, DS, and unrelated branches must NOT be merged or remapped
    assert_eq!(canonicalize_branch("AI"), "AI");
    assert_eq!(canonicalize_branch("DS"), "DS");
    assert_eq!(canonicalize_branch("CSE"), "CSE");
    assert_eq!(canonicalize_branch("CSM"), "CSM");
    assert_eq!(canonicalize_branch("IT"), "IT");
    assert_eq!(parse_branches("AI, DS"), vec!["AI".to_string(), "DS".to_string()]);
    assert_eq!(
        normalize_branches("CSE, CSM, IT, DS"),
        "CSE, CSM, IT, DS"
    );

    // Department filter / eligibility for AIDS matches AI&DS variants
    assert!(is_branch_eligible("IT, AI&DS, CET", "AIDS"));
    assert!(is_branch_eligible("IT, AIDS, CET", "AIDS"));
    assert!(is_branch_eligible("AI & DS", "AIDS"));
    assert!(!is_branch_eligible("CSE, CSM, IT, DS", "AIDS"));

    let (sql, binds) = build_parameterized_search_query(&SearchQueryParams {
        branch: Some("AIDS".to_string()),
        ..Default::default()
    });
    assert!(sql.contains("regexp_split_to_array(LOWER(branch), '\\s*[,/]\\s*') && ARRAY["));
    let bind_strings: Vec<String> = binds
        .iter()
        .filter_map(|b| match b {
            iqps_backend::db::queries::SearchBindValue::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert!(bind_strings.iter().any(|s| s == "aids"));
    assert!(bind_strings.iter().any(|s| s == "ai&ds"));
    assert!(bind_strings.iter().any(|s| s == "ai & ds"));
    assert!(bind_strings.iter().any(|s| s == "ai and ds"));
    assert!(bind_strings.iter().any(|s| s == "artificial intelligence & data science"));
}
