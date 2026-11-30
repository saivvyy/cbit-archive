//! Unit tests for CBIT Curriculum Catalogue Ingestion and Validation Engine.

use iqps_backend::catalogue::{
    self, CatalogueRecordInput, RecordValidationError,
};

#[test]
fn test_csv_catalogue_parsing_valid() {
    let csv_data = "course_code,course_name,regulation,semester,eligible_branches,is_open_elective,is_institution_wide
22CSC01,Data Structures,R22,2,\"CSE, IT\",false,false
22MTC01,Linear Algebra,R22,1,,false,true
22OEC01,Disaster Management,R22,6,,true,false
";
    let records = catalogue::parse_catalogue_csv(csv_data).expect("Valid CSV must parse");
    assert_eq!(records.len(), 3);

    // Record 1: Department subject
    assert_eq!(records[0].course_code, "22CSC01");
    assert_eq!(records[0].course_name, "Data Structures");
    assert_eq!(records[0].regulation, "R22");
    assert_eq!(records[0].semester, "2");
    assert_eq!(records[0].eligible_branches, vec!["CSE", "IT"]);
    assert!(!records[0].is_open_elective);
    assert!(!records[0].is_institution_wide);

    // Record 2: Institution-wide subject
    assert_eq!(records[1].course_code, "22MTC01");
    assert!(records[1].eligible_branches.is_empty());
    assert!(records[1].is_institution_wide);

    // Record 3: Open elective
    assert_eq!(records[2].course_code, "22OEC01");
    assert!(records[2].is_open_elective);
    assert!(!records[2].is_institution_wide);
}

#[test]
fn test_json_catalogue_parsing_valid() {
    let json_data = r#"[
        {
            "course_code": "20CSC05",
            "course_name": "Operating Systems",
            "regulation": "R20",
            "semester": "4",
            "eligible_branches": ["CSE", "IT", "AI&DS"],
            "is_open_elective": false,
            "is_institution_wide": false
        },
        {
            "course_code": "20EGC01",
            "course_name": "Technical English",
            "regulation": "R20",
            "semester": "1",
            "eligible_branches": [],
            "is_open_elective": false,
            "is_institution_wide": true
        }
    ]"#;
    let records = catalogue::parse_catalogue_json(json_data).expect("Valid JSON must parse");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].course_code, "20CSC05");
    assert_eq!(records[0].eligible_branches, vec!["CSE", "IT", "AI&DS"]);
    assert!(records[1].is_institution_wide);
}

#[test]
fn test_wrapped_json_catalogue_parsing() {
    let wrapped_json = r#"{
        "subjects": [
            {
                "course_code": "20CSC08",
                "course_name": "Compiler Design",
                "regulation": "R20",
                "semester": "6",
                "eligible_branches": ["CSE"],
                "is_open_elective": false,
                "is_institution_wide": false
            }
        ]
    }"#;
    let records = catalogue::parse_catalogue_json(wrapped_json).expect("Wrapped JSON must parse");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].course_code, "20CSC08");
}

#[test]
fn test_invalid_regulations_rejection() {
    let invalid_regs = vec!["", " ", "R", "REGULATION_WAY_TOO_LONG_1234567890", "R22@#"];
    for reg in invalid_regs {
        let input = CatalogueRecordInput {
            course_code: "22CSC01".into(),
            course_name: "Test Subject".into(),
            regulation: reg.into(),
            semester: "1".into(),
            eligible_branches: vec!["CSE".into()],
            is_open_elective: false,
            is_institution_wide: false,
        };
        let res = catalogue::validate_record(&input);
        assert!(
            matches!(res, Err(RecordValidationError::InvalidRegulation(_))),
            "Regulation '{}' must be rejected",
            reg
        );
    }
}

#[test]
fn test_invalid_semesters_rejection() {
    let invalid_sems = vec!["0", "9", "10", "unknown", "abc", "", "-1"];
    for sem in invalid_sems {
        let input = CatalogueRecordInput {
            course_code: "22CSC01".into(),
            course_name: "Test Subject".into(),
            regulation: "R22".into(),
            semester: sem.into(),
            eligible_branches: vec!["CSE".into()],
            is_open_elective: false,
            is_institution_wide: false,
        };
        let res = catalogue::validate_record(&input);
        assert!(
            matches!(res, Err(RecordValidationError::InvalidSemester(_))),
            "Semester '{}' must be rejected",
            sem
        );
    }
}

#[test]
fn test_unknown_branches_rejection() {
    let unknown_branches = vec!["AEROSPACE", "ROBOTICS", "UNKNOWN_BRANCH", "CS"];
    for bad_b in unknown_branches {
        let input = CatalogueRecordInput {
            course_code: "22CSC01".into(),
            course_name: "Test Subject".into(),
            regulation: "R22".into(),
            semester: "3".into(),
            eligible_branches: vec!["CSE".into(), bad_b.into()],
            is_open_elective: false,
            is_institution_wide: false,
        };
        let res = catalogue::validate_record(&input);
        assert!(
            matches!(res, Err(RecordValidationError::UnknownBranch(_))),
            "Unknown branch '{}' must be rejected",
            bad_b
        );
    }
}

#[test]
fn test_contradictory_institution_wide_with_branches() {
    // If is_institution_wide is true, specifying specific branches is contradictory
    let input = CatalogueRecordInput {
        course_code: "22MTC01".into(),
        course_name: "Calculus".into(),
        regulation: "R22".into(),
        semester: "1".into(),
        eligible_branches: vec!["CSE".into()], // Contradiction!
        is_open_elective: false,
        is_institution_wide: true,
    };
    let res = catalogue::validate_record(&input);
    assert!(
        matches!(res, Err(RecordValidationError::ContradictoryInstitutionWideWithBranches { .. })),
        "Institution-wide subject with specific branches must be rejected"
    );
}

#[test]
fn test_department_subject_missing_branches_rejection() {
    // If not institution-wide and not open elective, branches CANNOT be empty
    let input = CatalogueRecordInput {
        course_code: "22CSC01".into(),
        course_name: "Operating Systems".into(),
        regulation: "R22".into(),
        semester: "4".into(),
        eligible_branches: vec![], // Missing branches!
        is_open_elective: false,
        is_institution_wide: false,
    };
    let res = catalogue::validate_record(&input);
    assert!(
        matches!(res, Err(RecordValidationError::DepartmentSubjectMissingBranches)),
        "Department subject with empty branch list must be rejected"
    );
}

#[test]
fn test_duplicate_entries_in_batch_detected() {
    let records = vec![
        CatalogueRecordInput {
            course_code: "22CSC01".into(),
            course_name: "Operating Systems".into(),
            regulation: "R22".into(),
            semester: "4".into(),
            eligible_branches: vec!["CSE".into()],
            is_open_elective: false,
            is_institution_wide: false,
        },
        CatalogueRecordInput {
            course_code: "22CSC01".into(), // Duplicate in same batch!
            course_name: "Operating Systems Duplicate".into(),
            regulation: "R22".into(),
            semester: "4".into(),
            eligible_branches: vec!["IT".into()],
            is_open_elective: false,
            is_institution_wide: false,
        },
    ];
    let (valid, errors) = catalogue::validate_catalogue_batch(&records);
    assert_eq!(valid.len(), 1);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, 2); // Row 2 is the duplicate
    assert!(matches!(errors[0].1, RecordValidationError::DuplicateInBatch { .. }));
}

#[test]
fn test_open_elective_restricted_to_cse_it_rejecting_ece() {
    let input = CatalogueRecordInput {
        course_code: "22OEC02".into(),
        course_name: "Quantum Computing".into(),
        regulation: "R22".into(),
        semester: "7".into(),
        eligible_branches: vec!["CSE".into(), "IT".into()],
        is_open_elective: true,
        is_institution_wide: false,
    };
    let valid = catalogue::validate_record(&input).expect("Restricted open elective must validate");
    assert_eq!(valid.eligible_branches, vec!["CSE", "IT"]);

    let cat_subject = iqps_backend::qp::SubjectWithBranches {
        id: 101,
        course_code: valid.course_code,
        course_name: valid.course_name,
        regulation: valid.regulation,
        semester: valid.semester,
        is_open_elective: valid.is_open_elective,
        is_institution_wide: valid.is_institution_wide,
        branches: valid.eligible_branches,
    };

    // CSE and IT are eligible
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_subject, "7", "CSE").is_ok());
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_subject, "7", "IT").is_ok());
    assert!(iqps_backend::qp::validate_catalogue_subject(&cat_subject, "7", "CSE, IT").is_ok());

    // ECE is ineligible and must be rejected
    let res = iqps_backend::qp::validate_catalogue_subject(&cat_subject, "7", "ECE");
    assert!(matches!(res, Err(iqps_backend::qp::CatalogueValidationError::IneligibleBranch { branch, .. }) if branch == "ECE"));
}

#[test]
fn test_explicitly_institution_wide_open_elective_accepting_all_configured_branches() {
    let input = CatalogueRecordInput {
        course_code: "22OEC01".into(),
        course_name: "Disaster Mitigation".into(),
        regulation: "R22".into(),
        semester: "5".into(),
        eligible_branches: vec![],
        is_open_elective: true,
        is_institution_wide: true,
    };
    let valid = catalogue::validate_record(&input).expect("Institution-wide open elective must validate");
    assert!(valid.eligible_branches.is_empty());
    assert!(valid.is_institution_wide);
    assert!(valid.is_open_elective);

    let cat_subject = iqps_backend::qp::SubjectWithBranches {
        id: 102,
        course_code: valid.course_code,
        course_name: valid.course_name,
        regulation: valid.regulation,
        semester: valid.semester,
        is_open_elective: valid.is_open_elective,
        is_institution_wide: valid.is_institution_wide,
        branches: valid.eligible_branches,
    };

    // Accepts all configured CBIT branches
    let configured_branches = vec!["CSE", "IT", "ECE", "EEE", "MECH", "CIVIL", "CHEM", "BIOTECH", "MCA", "MBA"];
    for b in configured_branches {
        assert!(
            iqps_backend::qp::validate_catalogue_subject(&cat_subject, "5", b).is_ok(),
            "Branch '{}' must be accepted for institution-wide open elective",
            b
        );
    }
}

#[test]
fn test_open_elective_missing_branches_and_not_institution_wide_rejection() {
    // If an open elective is NOT institution-wide, it must specify eligible branches
    let input = CatalogueRecordInput {
        course_code: "22OEC03".into(),
        course_name: "Cyber Law".into(),
        regulation: "R22".into(),
        semester: "6".into(),
        eligible_branches: vec![], // Missing branches and not marked institution-wide!
        is_open_elective: true,
        is_institution_wide: false,
    };
    let res = catalogue::validate_record(&input);
    assert!(
        matches!(res, Err(RecordValidationError::DepartmentSubjectMissingBranches)),
        "Open elective without branches and not marked institution-wide must be rejected"
    );
}

#[test]
fn test_unknown_branch_aliases() {
    // Known aliases: AIDS -> AI&DS, AIML -> CSE-AIML, IOT -> CSE-IOT
    let valid_alias_input = CatalogueRecordInput {
        course_code: "22CSC10".into(),
        course_name: "Deep Learning".into(),
        regulation: "R22".into(),
        semester: "6".into(),
        eligible_branches: vec!["AIDS".into(), "AIML".into(), "IOT".into()],
        is_open_elective: false,
        is_institution_wide: false,
    };
    let valid = catalogue::validate_record(&valid_alias_input).expect("Known aliases must canonicalize");
    assert_eq!(valid.eligible_branches, vec!["AIDS", "CSM", "CET"]);

    // Unknown alias: "CS", "ROBO", "CYBER" (unless configured)
    let unknown_alias_input = CatalogueRecordInput {
        course_code: "22CSC11".into(),
        course_name: "Robotics".into(),
        regulation: "R22".into(),
        semester: "6".into(),
        eligible_branches: vec!["CSE".into(), "UNKNOWN_ALIAS".into()],
        is_open_elective: false,
        is_institution_wide: false,
    };
    let res = catalogue::validate_record(&unknown_alias_input);
    assert!(
        matches!(res, Err(RecordValidationError::UnknownBranch(b)) if b == "UNKNOWN_ALIAS"),
        "Unknown branch alias must be rejected"
    );
}

#[test]
fn test_adding_newly_configured_programme_without_modifying_application_logic() {
    let mut custom_registry = catalogue::BranchRegistry::default_cbit();

    // Before: MTECH-CS is unknown
    assert!(!custom_registry.is_valid_branch("MTECH-CS"));
    assert!(!custom_registry.is_valid_branch("MCS"));

    // Add new verified programme via configuration
    let _ = custom_registry.add_programme(catalogue::ProgrammeConfig {
        code: "MTECH-CS".into(),
        name: "M.Tech in Computer Science".into(),
        aliases: vec!["MCS".into()],
    });

    // After: Both canonical code and alias are recognized without modifying application code
    assert!(custom_registry.is_valid_branch("MTECH-CS"));
    assert!(custom_registry.is_valid_branch("MCS"));
    assert_eq!(custom_registry.canonicalize("MCS"), Some("MTECH-CS".into()));
    assert_eq!(
        custom_registry.get_display_name("MTECH-CS"),
        Some("M.Tech in Computer Science")
    );
}

#[test]
fn test_unknown_regulation_rejection() {
    // Arbitrary pattern like R99 or BOGUS is rejected
    let input = CatalogueRecordInput {
        course_code: "99CSC01".into(),
        course_name: "Future Computing".into(),
        regulation: "R99".into(),
        semester: "1".into(),
        eligible_branches: vec!["CSE".into()],
        is_open_elective: false,
        is_institution_wide: false,
    };
    let res = catalogue::validate_record(&input);
    assert!(
        matches!(res, Err(RecordValidationError::InvalidRegulation(r)) if r == "R99"),
        "Unconfigured regulation 'R99' must be rejected"
    );

    // Dynamic configuration: add R24 to a registry
    let mut reg_registry = catalogue::RegulationRegistry::default_cbit();
    assert!(!reg_registry.is_valid_regulation("R24"));

    let _ = reg_registry.add_regulation(catalogue::RegulationConfig {
        code: "R24".into(),
        name: "CBIT Academic Regulation 2024".into(),
        effective_year: Some(2024),
        aliases: vec!["2024".into()],
    });
    assert!(reg_registry.is_valid_regulation("R24"));
    assert!(reg_registry.is_valid_regulation("2024"));
    assert_eq!(reg_registry.canonicalize("2024"), Some("R24".into()));
}

#[test]
fn test_registry_missing_file_error() {
    use iqps_backend::registry::{BranchRegistry, RegulationRegistry};
    let non_existent = std::path::Path::new("config/non_existent_file_definitely_missing.json");
    let branch_res = BranchRegistry::from_file(non_existent);
    assert!(branch_res.is_err());
    let err_msg = branch_res.err().unwrap().to_string();
    assert!(err_msg.contains("not found"), "Error must state file not found: {}", err_msg);

    let reg_res = RegulationRegistry::from_file(non_existent);
    assert!(reg_res.is_err());
    let err_msg = reg_res.err().unwrap().to_string();
    assert!(err_msg.contains("not found"), "Error must state file not found: {}", err_msg);
}

#[test]
fn test_registry_malformed_json_error() {
    use iqps_backend::registry::{BranchRegistry, RegulationRegistry};
    let bad_json = r#"{"programmes": [ broken json syntax"#;
    let branch_res = BranchRegistry::from_json_str(bad_json);
    assert!(branch_res.is_err());
    let err_msg = branch_res.err().unwrap().to_string();
    assert!(err_msg.contains("Failed to parse"), "Error must state JSON parse failure: {}", err_msg);

    let reg_res = RegulationRegistry::from_json_str(bad_json);
    assert!(reg_res.is_err());
    let err_msg = reg_res.err().unwrap().to_string();
    assert!(err_msg.contains("Failed to parse"), "Error must state JSON parse failure: {}", err_msg);
}

#[test]
fn test_registry_duplicate_canonical_code_rejected() {
    use iqps_backend::registry::{BranchRegistry, RegulationRegistry};
    let dup_prog_json = r#"[
        {"code": "CSE", "name": "Computer Science", "aliases": []},
        {"code": "cse", "name": "Duplicate Computer Science", "aliases": []}
    ]"#;
    let branch_res = BranchRegistry::from_json_str(dup_prog_json);
    assert!(branch_res.is_err());
    let err = branch_res.err().unwrap();
    assert!(err.to_string().to_uppercase().contains("DUPLICATE CANONICAL CODE"), "{}", err);

    let dup_reg_json = r#"[
        {"code": "R22", "name": "Regulation 2022", "aliases": []},
        {"code": "r22", "name": "Duplicate Regulation", "aliases": []}
    ]"#;
    let reg_res = RegulationRegistry::from_json_str(dup_reg_json);
    assert!(reg_res.is_err());
    let err = reg_res.err().unwrap();
    assert!(err.to_string().to_uppercase().contains("DUPLICATE CANONICAL CODE"), "{}", err);
}

#[test]
fn test_registry_alias_collision_between_programmes_rejected() {
    use iqps_backend::registry::BranchRegistry;
    // Both CSE and IT try to claim alias "COMP"
    let collision_json = r#"[
        {"code": "CSE", "name": "Computer Science", "aliases": ["COMP"]},
        {"code": "IT", "name": "Information Technology", "aliases": ["comp"]}
    ]"#;
    let res = BranchRegistry::from_json_str(collision_json);
    assert!(res.is_err());
    let err = res.err().unwrap();
    assert!(err.to_string().contains("Alias collision"), "{}", err);
    assert!(err.to_string().to_uppercase().contains("COMP"), "{}", err);
}

#[test]
fn test_registry_alias_collides_with_canonical_code_rejected() {
    use iqps_backend::registry::BranchRegistry;
    // IT tries to claim alias "CSE", which is another programme's canonical code
    let collision_json = r#"[
        {"code": "CSE", "name": "Computer Science", "aliases": []},
        {"code": "IT", "name": "Information Technology", "aliases": ["CSE"]}
    ]"#;
    let res = BranchRegistry::from_json_str(collision_json);
    assert!(res.is_err());
    let err = res.err().unwrap();
    assert!(err.to_string().contains("collides with canonical identifier"), "{}", err);
}

#[test]
fn test_registry_empty_programmes_or_regulations_rejected() {
    use iqps_backend::registry::{BranchRegistry, RegulationRegistry};
    let empty_json = "[]";
    let branch_res = BranchRegistry::from_json_str(empty_json);
    assert!(branch_res.is_err());
    assert!(branch_res.err().unwrap().to_string().contains("cannot be empty"));

    let reg_res = RegulationRegistry::from_json_str(empty_json);
    assert!(reg_res.is_err());
    assert!(reg_res.err().unwrap().to_string().contains("cannot be empty"));
}

#[test]
fn test_branch_alias_normalization_in_parse_branches() {
    use iqps_backend::qp;
    // Test that parse_branches canonicalizes aliases to canonical codes
    let parsed = qp::parse_branches("AIDS, CSE, AIML, IOT");
    assert_eq!(parsed, vec!["AIDS", "CSE", "CSM", "CET"]);

    let normalized = qp::normalize_branches("AIDS, CSE, AIML");
    assert_eq!(normalized, "AIDS, CSE, CSM");

    // Eligibility check handles alias seamlessly
    assert!(qp::is_branch_eligible("AIDS, CSE", "AIDS"));
    assert!(qp::is_branch_eligible("AIDS, CSE", "AI&DS"));
}

#[test]
fn test_regulation_alias_normalization() {
    use iqps_backend::qp;
    assert!(qp::is_valid_regulation("2022"));
    assert_eq!(qp::canonicalize_regulation("2022"), "R22");
    assert_eq!(qp::canonicalize_regulation("r20"), "R20");
    assert_eq!(qp::canonicalize_regulation("2020"), "R20");
    assert_eq!(qp::canonicalize_regulation("2018"), "R18");
}

#[test]
fn test_different_regulations_with_identical_course_codes() {
    use iqps_backend::qp;
    // Course code "20CSC01" exists under R20 and "22CSC01" exists under R22.
    // Even if a subject shares the EXACT same course code across regulations:
    let r20_subj = qp::SubjectWithBranches {
        id: 1,
        course_code: "CSC01".into(),
        course_name: "Programming in C (R20)".into(),
        regulation: "R20".into(),
        semester: "1".into(),
        is_open_elective: false,
        is_institution_wide: false,
        branches: vec!["CSE".into()],
    };
    let r22_subj = qp::SubjectWithBranches {
        id: 2,
        course_code: "CSC01".into(),
        course_name: "Programming for Problem Solving (R22)".into(),
        regulation: "R22".into(),
        semester: "2".into(),
        is_open_elective: false,
        is_institution_wide: false,
        branches: vec!["CSE".into(), "IT".into()],
    };

    // Both validate under their respective regulations and semesters
    assert!(qp::validate_catalogue_subject(&r20_subj, "1", "CSE").is_ok());
    assert!(qp::validate_catalogue_subject(&r22_subj, "2", "CSE").is_ok());
    assert!(qp::validate_catalogue_subject(&r22_subj, "2", "IT").is_ok());

    // R20 fails with semester 2 (which belongs to R22)
    assert!(qp::validate_catalogue_subject(&r20_subj, "2", "CSE").is_err());
    // R20 fails with IT (which is only eligible under R22)
    assert!(qp::validate_catalogue_subject(&r20_subj, "1", "IT").is_err());

    // Batch validation allows identical course codes if their regulations differ
    let records = vec![
        CatalogueRecordInput {
            course_code: "CSC01".into(),
            course_name: "Programming in C".into(),
            regulation: "R20".into(),
            semester: "1".into(),
            eligible_branches: vec!["CSE".into()],
            is_open_elective: false,
            is_institution_wide: false,
        },
        CatalogueRecordInput {
            course_code: "CSC01".into(),
            course_name: "Programming for Problem Solving".into(),
            regulation: "R22".into(),
            semester: "2".into(),
            eligible_branches: vec!["CSE".into(), "IT".into()],
            is_open_elective: false,
            is_institution_wide: false,
        },
    ];
    let (valid, errors) = catalogue::validate_catalogue_batch(&records);
    assert_eq!(valid.len(), 2, "Both records must be valid across different regulations");
    assert_eq!(errors.len(), 0, "No duplicate error when regulations differ");
}
