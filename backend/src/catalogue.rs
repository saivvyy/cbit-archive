//! Curriculum catalogue ingestion and paper backfill module for CBIT.

use color_eyre::eyre::{eyre, Result};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use std::collections::HashSet;
use std::path::Path;

use crate::qp::{self, CatalogueValidationError, Semester, SubjectWithBranches};

pub use crate::registry::{BranchRegistry, ProgrammeConfig, RegulationConfig, RegulationRegistry};

/// Canonical verified CBIT branch identifiers.
pub const VALID_CBIT_BRANCHES: &[&str] = &[
    "CSE",
    "IT",
    "ECE",
    "EEE",
    "MECH",
    "CIVIL",
    "CHEM",
    "BIOTECH",
    "CSE-AIML",
    "CSE-IOT",
    "AI&DS",
    "MCA",
    "MBA",
];

/// Checks whether a branch identifier is in the configured CBIT branch registry (case-insensitive).
pub fn is_valid_cbit_branch(branch: &str) -> bool {
    crate::registry::is_valid_branch(branch)
}

/// Normalizes a branch string into its canonical representation.
pub fn canonicalize_branch(branch: &str) -> String {
    crate::registry::canonicalize_branch(branch)
}

/// Helper deserializer for branches from CSV (comma-separated string) or JSON (array or string).
fn deserialize_branches<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct BranchesVisitor;
    impl<'de> serde::de::Visitor<'de> for BranchesVisitor {
        type Value = Vec<String>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a comma-separated string of branches or a sequence of branch strings")
        }

        fn visit_str<E>(self, value: &str) -> Result<Vec<String>, E>
        where
            E: serde::de::Error,
        {
            Ok(qp::parse_branches(value))
        }

        fn visit_seq<S>(self, mut seq: S) -> Result<Vec<String>, S::Error>
        where
            S: serde::de::SeqAccess<'de>,
        {
            let mut branches = Vec::new();
            while let Some(item) = seq.next_element::<String>()? {
                let trimmed = item.trim().to_uppercase();
                if !trimmed.is_empty() && !branches.contains(&trimmed) {
                    branches.push(trimmed);
                }
            }
            Ok(branches)
        }

        fn visit_none<E>(self) -> Result<Vec<String>, E>
        where
            E: serde::de::Error,
        {
            Ok(Vec::new())
        }

        fn visit_unit<E>(self) -> Result<Vec<String>, E>
        where
            E: serde::de::Error,
        {
            Ok(Vec::new())
        }
    }

    deserializer.deserialize_any(BranchesVisitor)
}

/// Helper deserializer for flexible booleans from strings ("true", "false", "1", "0", "yes", "no") or actual booleans.
fn deserialize_flexible_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct BoolVisitor;
    impl<'de> serde::de::Visitor<'de> for BoolVisitor {
        type Value = bool;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a boolean or string representation of a boolean")
        }

        fn visit_bool<E>(self, value: bool) -> Result<bool, E> {
            Ok(value)
        }

        fn visit_i64<E>(self, value: i64) -> Result<bool, E> {
            Ok(value != 0)
        }

        fn visit_u64<E>(self, value: u64) -> Result<bool, E> {
            Ok(value != 0)
        }

        fn visit_str<E>(self, value: &str) -> Result<bool, E>
        where
            E: serde::de::Error,
        {
            let s = value.trim().to_lowercase();
            match s.as_str() {
                "true" | "yes" | "1" | "y" | "t" => Ok(true),
                "false" | "no" | "0" | "n" | "f" | "" => Ok(false),
                _ => Err(serde::de::Error::custom(format!("Invalid boolean: '{}'", value))),
            }
        }

        fn visit_none<E>(self) -> Result<bool, E> {
            Ok(false)
        }

        fn visit_unit<E>(self) -> Result<bool, E> {
            Ok(false)
        }
    }

    deserializer.deserialize_any(BoolVisitor)
}

/// Raw curriculum catalogue record as parsed from CSV or JSON.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogueRecordInput {
    pub course_code: String,
    pub course_name: String,
    pub regulation: String,
    pub semester: String,
    #[serde(default, deserialize_with = "deserialize_branches")]
    pub eligible_branches: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_flexible_bool")]
    pub is_open_elective: bool,
    #[serde(default, deserialize_with = "deserialize_flexible_bool")]
    pub is_institution_wide: bool,
}

/// A curriculum catalogue record that has been strictly validated.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ValidatedCatalogueRecord {
    pub course_code: String,
    pub course_name: String,
    pub regulation: String,
    pub semester: String,
    pub eligible_branches: Vec<String>,
    pub is_open_elective: bool,
    pub is_institution_wide: bool,
}

/// Errors occurring during record-level or batch validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordValidationError {
    MissingField(&'static str),
    InvalidRegulation(String),
    InvalidSemester(String),
    ContradictoryInstitutionWideWithBranches { branches: Vec<String> },
    DepartmentSubjectMissingBranches,
    UnknownBranch(String),
    DuplicateInBatch { course_code: String, regulation: String },
}

impl std::fmt::Display for RecordValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordValidationError::MissingField(field) => {
                write!(f, "Missing mandatory field '{}'", field)
            }
            RecordValidationError::InvalidRegulation(reg) => {
                let valid_regs = crate::registry::get_regulation_registry()
                    .read()
                    .map(|r| r.canonical_codes())
                    .unwrap_or_else(|_| vec!["R22".into(), "R20".into(), "R18".into(), "R16".into(), "R13".into()]);
                write!(
                    f,
                    "Invalid regulation '{}'. Supported regulations are: {}.",
                    reg,
                    valid_regs.join(", ")
                )
            }
            RecordValidationError::InvalidSemester(sem) => {
                write!(
                    f,
                    "Invalid semester '{}'. Expected a valid semester number 1–8.",
                    sem
                )
            }
            RecordValidationError::ContradictoryInstitutionWideWithBranches { branches } => {
                write!(
                    f,
                    "Contradictory definition: subject is marked institution-wide but explicitly lists specific branches ({}). Remove branches or set is_institution_wide=false.",
                    branches.join(", ")
                )
            }
            RecordValidationError::DepartmentSubjectMissingBranches => {
                write!(
                    f,
                    "Subject is not marked institution-wide, but has no eligible branches specified. If available to all branches, explicitly set is_institution_wide=true. If restricted, specify the eligible branches."
                )
            }
            RecordValidationError::UnknownBranch(branch) => {
                let valid_branches = crate::registry::get_branch_registry()
                    .read()
                    .map(|r| r.canonical_codes())
                    .unwrap_or_else(|_| VALID_CBIT_BRANCHES.iter().map(|s| s.to_string()).collect());
                write!(
                    f,
                    "Unknown branch '{}'. Valid branches are: {}.",
                    branch,
                    valid_branches.join(", ")
                )
            }
            RecordValidationError::DuplicateInBatch {
                course_code,
                regulation,
            } => {
                write!(
                    f,
                    "Duplicate subject definition in input file for course code '{}' under regulation '{}'.",
                    course_code, regulation
                )
            }
        }
    }
}

impl std::error::Error for RecordValidationError {}

/// Validates a single catalogue input record.
pub fn validate_record(record: &CatalogueRecordInput) -> Result<ValidatedCatalogueRecord, RecordValidationError> {
    let course_code = record.course_code.trim().to_uppercase();
    if course_code.is_empty() {
        return Err(RecordValidationError::MissingField("course_code"));
    }

    let course_name = record.course_name.trim().to_string();
    if course_name.len() < 2 {
        return Err(RecordValidationError::MissingField("course_name"));
    }

    let raw_reg = record.regulation.trim();
    if !crate::registry::is_configured_regulation(raw_reg) {
        return Err(RecordValidationError::InvalidRegulation(record.regulation.clone()));
    }
    let regulation = crate::registry::canonicalize_regulation(raw_reg);

    let parsed_sem = Semester::try_from(record.semester.as_str())
        .map_err(|_| RecordValidationError::InvalidSemester(record.semester.clone()))?;
    if parsed_sem.number().is_none() {
        return Err(RecordValidationError::InvalidSemester(record.semester.clone()));
    }
    let semester = String::from(&parsed_sem);

    // Validate institution-wide vs branch list contradictions
    if record.is_institution_wide && !record.eligible_branches.is_empty() {
        return Err(RecordValidationError::ContradictoryInstitutionWideWithBranches {
            branches: record.eligible_branches.clone(),
        });
    }

    // Validate that any subject not explicitly marked institution-wide has explicit eligible branches.
    // Eligibility is never inferred from is_open_elective alone.
    if !record.is_institution_wide && record.eligible_branches.is_empty() {
        return Err(RecordValidationError::DepartmentSubjectMissingBranches);
    }

    // Validate and canonicalize all branch identifiers against the configured registry
    let mut canonical_branches = Vec::new();
    for b in &record.eligible_branches {
        let trimmed = b.trim();
        if !is_valid_cbit_branch(trimmed) {
            return Err(RecordValidationError::UnknownBranch(b.clone()));
        }
        let canonical = canonicalize_branch(trimmed);
        if !canonical_branches.contains(&canonical) {
            canonical_branches.push(canonical);
        }
    }

    Ok(ValidatedCatalogueRecord {
        course_code,
        course_name,
        regulation,
        semester,
        eligible_branches: canonical_branches,
        is_open_elective: record.is_open_elective,
        is_institution_wide: record.is_institution_wide,
    })
}

/// Validates an entire batch of catalogue records, checking record-level constraints and batch-level uniqueness.
pub fn validate_catalogue_batch(
    records: &[CatalogueRecordInput],
) -> (Vec<ValidatedCatalogueRecord>, Vec<(usize, RecordValidationError)>) {
    let mut valid_records = Vec::new();
    let mut errors = Vec::new();
    let mut seen_keys = HashSet::new();

    for (idx, record) in records.iter().enumerate() {
        let row_num = idx + 1;
        match validate_record(record) {
            Ok(valid) => {
                let key = (valid.course_code.clone(), valid.regulation.clone());
                if seen_keys.contains(&key) {
                    errors.push((
                        row_num,
                        RecordValidationError::DuplicateInBatch {
                            course_code: valid.course_code,
                            regulation: valid.regulation,
                        },
                    ));
                } else {
                    seen_keys.insert(key);
                    valid_records.push(valid);
                }
            }
            Err(err) => {
                errors.push((row_num, err));
            }
        }
    }

    (valid_records, errors)
}

/// Parses a CSV string into raw catalogue records.
pub fn parse_catalogue_csv(content: &str) -> Result<Vec<CatalogueRecordInput>> {
    // Strip UTF-8 BOM if present
    let clean_content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut rdr = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(clean_content.as_bytes());

    let mut records = Vec::new();
    for result in rdr.deserialize() {
        let record: CatalogueRecordInput = result.map_err(|e| eyre!("CSV parse error: {}", e))?;
        records.push(record);
    }
    Ok(records)
}

/// Wrapper for parsing JSON objects that could be either a flat array or `{ "subjects": [...] }`.
#[derive(Deserialize)]
struct CatalogueJsonWrapper {
    #[serde(alias = "subjects", alias = "courses", alias = "curriculum")]
    items: Vec<CatalogueRecordInput>,
}

/// Parses a JSON string into raw catalogue records.
pub fn parse_catalogue_json(content: &str) -> Result<Vec<CatalogueRecordInput>> {
    let clean_content = content.strip_prefix('\u{feff}').unwrap_or(content);
    // Try parsing as flat array first
    if let Ok(records) = serde_json::from_str::<Vec<CatalogueRecordInput>>(clean_content) {
        return Ok(records);
    }
    // Try parsing as wrapped object
    if let Ok(wrapper) = serde_json::from_str::<CatalogueJsonWrapper>(clean_content) {
        return Ok(wrapper.items);
    }
    Err(eyre!("JSON parse error: Expected an array of catalogue subjects or an object with a 'subjects' array."))
}

/// Parses a curriculum catalogue file from disk, auto-detecting CSV or JSON format.
pub fn parse_catalogue_file(path: &Path) -> Result<Vec<CatalogueRecordInput>> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| eyre!("Failed to read file '{}': {}", path.display(), e))?;

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();

    if ext == "json" {
        parse_catalogue_json(&content)
    } else if ext == "csv" {
        parse_catalogue_csv(&content)
    } else {
        // Fallback: try JSON then CSV
        if let Ok(records) = parse_catalogue_json(&content) {
            Ok(records)
        } else {
            parse_catalogue_csv(&content)
        }
    }
}

/// Summary report of a catalogue import operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportReport {
    pub total_input_records: usize,
    pub valid_records_count: usize,
    pub validation_errors: Vec<(usize, String)>,
    pub inserted_subjects: Vec<String>,
    pub updated_subjects: Vec<String>,
    pub skipped_existing: Vec<String>,
    pub is_dry_run: bool,
    pub committed: bool,
}

/// Executes catalogue import within an atomic PostgreSQL transaction.
///
/// Rules:
/// - Dry run: validates and simulates the import, reports conflicts, and rolls back transaction.
/// - Insert new subjects and their branch mappings.
/// - If subject exists:
///   - If `allow_update == false`: skips and records existing subject without modifying it.
///   - If `allow_update == true`: updates subject metadata and synchronizes branch mappings without deleting subject ID or detaching papers.
/// - If any database error occurs: rolls back transaction completely.
pub async fn import_catalogue_records(
    pool: &PgPool,
    records: &[ValidatedCatalogueRecord],
    dry_run: bool,
    allow_update: bool,
) -> Result<ImportReport> {
    let mut tx = pool.begin().await?;

    let mut inserted_subjects = Vec::new();
    let mut updated_subjects = Vec::new();
    let mut skipped_existing = Vec::new();

    for record in records {
        let label = format!("{} ({}) - {}", record.course_code, record.regulation, record.course_name);

        // Check if subject already exists
        let existing_id: Option<i32> = sqlx::query_scalar(
            "SELECT id FROM subjects WHERE UPPER(course_code) = UPPER($1) AND UPPER(regulation) = UPPER($2)"
        )
        .bind(&record.course_code)
        .bind(&record.regulation)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(sub_id) = existing_id {
            if allow_update {
                // Update existing subject metadata
                sqlx::query(
                    "UPDATE subjects
                     SET course_name = $1, semester = $2, is_open_elective = $3, is_institution_wide = $4
                     WHERE id = $5"
                )
                .bind(&record.course_name)
                .bind(&record.semester)
                .bind(record.is_open_elective)
                .bind(record.is_institution_wide)
                .bind(sub_id)
                .execute(&mut *tx)
                .await?;

                // Synchronize branches: remove existing and re-insert updated list
                sqlx::query("DELETE FROM subject_branches WHERE subject_id = $1")
                    .bind(sub_id)
                    .execute(&mut *tx)
                    .await?;

                for branch in &record.eligible_branches {
                    sqlx::query(
                        "INSERT INTO subject_branches (subject_id, branch)
                         VALUES ($1, $2)
                         ON CONFLICT (subject_id, branch) DO NOTHING"
                    )
                    .bind(sub_id)
                    .bind(branch)
                    .execute(&mut *tx)
                    .await?;
                }

                updated_subjects.push(label);
            } else {
                skipped_existing.push(format!("{} [Already exists; use --update to allow modification]", label));
            }
        } else {
            // Insert new subject
            let new_sub_id: i32 = sqlx::query_scalar(
                "INSERT INTO subjects (course_code, course_name, regulation, semester, is_open_elective, is_institution_wide)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 RETURNING id"
            )
            .bind(&record.course_code)
            .bind(&record.course_name)
            .bind(&record.regulation)
            .bind(&record.semester)
            .bind(record.is_open_elective)
            .bind(record.is_institution_wide)
            .fetch_one(&mut *tx)
            .await?;

            for branch in &record.eligible_branches {
                sqlx::query(
                    "INSERT INTO subject_branches (subject_id, branch)
                     VALUES ($1, $2)
                     ON CONFLICT (subject_id, branch) DO NOTHING"
                )
                .bind(new_sub_id)
                .bind(branch)
                .execute(&mut *tx)
                .await?;
            }

            inserted_subjects.push(label);
        }
    }

    if dry_run {
        tx.rollback().await?;
        Ok(ImportReport {
            total_input_records: records.len(),
            valid_records_count: records.len(),
            validation_errors: Vec::new(),
            inserted_subjects,
            updated_subjects,
            skipped_existing,
            is_dry_run: true,
            committed: false,
        })
    } else {
        tx.commit().await?;
        Ok(ImportReport {
            total_input_records: records.len(),
            valid_records_count: records.len(),
            validation_errors: Vec::new(),
            inserted_subjects,
            updated_subjects,
            skipped_existing,
            is_dry_run: false,
            committed: true,
        })
    }
}

/// Result for an individual paper evaluated during backfill.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum BackfillPaperResult {
    Linked {
        paper_id: i32,
        course_code: String,
        regulation: String,
        semester: String,
        branch: String,
        subject_id: i32,
    },
    AlreadyLinked {
        paper_id: i32,
        course_code: String,
        regulation: String,
        subject_id: i32,
    },
    Skipped {
        paper_id: i32,
        course_code: String,
        regulation: String,
        reason: String,
    },
    Ambiguous {
        paper_id: i32,
        course_code: String,
        regulation: String,
        reason: String,
        candidate_subject_ids: Vec<i32>,
    },
    Conflicting {
        paper_id: i32,
        course_code: String,
        regulation: String,
        reason: String,
    },
}

/// Summary report of a paper backfill operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackfillReport {
    pub total_scanned: usize,
    pub linked_count: usize,
    pub already_linked_count: usize,
    pub skipped_count: usize,
    pub ambiguous_count: usize,
    pub conflicting_count: usize,
    pub results: Vec<BackfillPaperResult>,
    pub is_dry_run: bool,
    pub committed: bool,
}

/// Backfills question papers lacking `subject_id` by matching verified catalogue definitions.
///
/// Rules:
/// - Matches on `course_code + regulation`.
/// - Never matches by course name alone.
/// - Validates semester and branch eligibility using `qp::validate_catalogue_subject`.
/// - Rejects contradictory semester or branch metadata and leaves `subject_id = NULL`.
/// - Identifies ambiguous records (e.g. unclassified regulations with multiple candidates) and leaves `subject_id = NULL`.
/// - Preserves already-linked papers without modifying them.
/// - Never alters PDF files, hashes, links, or academic metadata columns.
pub async fn backfill_legacy_papers(
    pool: &PgPool,
    regulation_filter: Option<&str>,
    dry_run: bool,
    include_all: bool,
) -> Result<BackfillReport> {
    let mut tx = pool.begin().await?;

    let query_sql = match (include_all, regulation_filter.is_some()) {
        (true, true) => {
            "SELECT id, course_code, course_name, branch, regulation, semester, exam, subject_id
             FROM iqps
             WHERE is_deleted = false AND UPPER(regulation) = UPPER($1)
             ORDER BY id ASC"
        }
        (true, false) => {
            "SELECT id, course_code, course_name, branch, regulation, semester, exam, subject_id
             FROM iqps
             WHERE is_deleted = false
             ORDER BY id ASC"
        }
        (false, true) => {
            "SELECT id, course_code, course_name, branch, regulation, semester, exam, subject_id
             FROM iqps
             WHERE is_deleted = false AND subject_id IS NULL AND UPPER(regulation) = UPPER($1)
             ORDER BY id ASC"
        }
        (false, false) => {
            "SELECT id, course_code, course_name, branch, regulation, semester, exam, subject_id
             FROM iqps
             WHERE is_deleted = false AND subject_id IS NULL
             ORDER BY id ASC"
        }
    };

    let rows = if let Some(reg) = regulation_filter {
        sqlx::query(query_sql).bind(reg).fetch_all(&mut *tx).await?
    } else {
        sqlx::query(query_sql).fetch_all(&mut *tx).await?
    };

    let total_scanned = rows.len();
    let mut results = Vec::new();
    let mut linked_count = 0;
    let mut already_linked_count = 0;
    let mut skipped_count = 0;
    let mut ambiguous_count = 0;
    let mut conflicting_count = 0;

    for row in rows {
        let paper_id: i32 = row.get("id");
        let course_code: String = row.get("course_code");
        let course_name: String = row.get("course_name");
        let branch: String = row.get("branch");
        let regulation: String = row.get("regulation");
        let semester: String = row.get("semester");
        let existing_sub_id: Option<i32> = row.get("subject_id");

        // Preserve already-linked papers
        if let Some(sub_id) = existing_sub_id {
            already_linked_count += 1;
            results.push(BackfillPaperResult::AlreadyLinked {
                paper_id,
                course_code,
                regulation,
                subject_id: sub_id,
            });
            continue;
        }

        let trimmed_code = course_code.trim();
        let trimmed_reg = regulation.trim();

        if trimmed_code.is_empty() {
            skipped_count += 1;
            results.push(BackfillPaperResult::Skipped {
                paper_id,
                course_code,
                regulation,
                reason: "Missing course code".into(),
            });
            continue;
        }

        // If regulation is empty or UNCLASSIFIED, check for candidates
        if trimmed_reg.is_empty() || trimmed_reg.eq_ignore_ascii_case("UNCLASSIFIED") {
            let candidates = sqlx::query(
                "SELECT s.id, s.regulation FROM subjects s WHERE UPPER(s.course_code) = UPPER($1)"
            )
            .bind(trimmed_code)
            .fetch_all(&mut *tx)
            .await?;

            if candidates.len() > 1 {
                ambiguous_count += 1;
                let cand_regs: Vec<String> = candidates.iter().map(|c| c.get("regulation")).collect();
                let cand_ids: Vec<i32> = candidates.iter().map(|c| c.get("id")).collect();
                results.push(BackfillPaperResult::Ambiguous {
                    paper_id,
                    course_code,
                    regulation,
                    reason: format!(
                        "Multiple candidate subjects exist across regulations ({})",
                        cand_regs.join(", ")
                    ),
                    candidate_subject_ids: cand_ids,
                });
            } else if candidates.len() == 1 {
                ambiguous_count += 1;
                let cand_id: i32 = candidates[0].get("id");
                let cand_reg: String = candidates[0].get("regulation");
                results.push(BackfillPaperResult::Ambiguous {
                    paper_id,
                    course_code,
                    regulation,
                    reason: format!(
                        "Paper regulation is unclassified; candidate subject exists under regulation '{}' but requires manual confirmation",
                        cand_reg
                    ),
                    candidate_subject_ids: vec![cand_id],
                });
            } else {
                skipped_count += 1;
                results.push(BackfillPaperResult::Skipped {
                    paper_id,
                    course_code,
                    regulation,
                    reason: "Unclassified paper with no catalogue match".into(),
                });
            }
            continue;
        }

        // Query catalogue subject
        let cat_rows = sqlx::query(
            "SELECT s.id, s.course_code, s.course_name, s.regulation, s.semester, s.is_open_elective, s.is_institution_wide,
                    COALESCE(string_agg(sb.branch, ','), '') as branches
             FROM subjects s
             LEFT JOIN subject_branches sb ON s.id = sb.subject_id
             WHERE UPPER(s.course_code) = UPPER($1) AND UPPER(s.regulation) = UPPER($2)
             GROUP BY s.id, s.course_code, s.course_name, s.regulation, s.semester, s.is_open_elective, s.is_institution_wide"
        )
        .bind(trimmed_code)
        .bind(trimmed_reg)
        .fetch_all(&mut *tx)
        .await?;

        if cat_rows.len() > 1 {
            ambiguous_count += 1;
            let cand_ids: Vec<i32> = cat_rows.iter().map(|c| c.get("id")).collect();
            let reason = format!(
                "Multiple catalogue subjects found matching code '{}' and regulation '{}'",
                trimmed_code, trimmed_reg
            );
            results.push(BackfillPaperResult::Ambiguous {
                paper_id,
                course_code,
                regulation,
                reason,
                candidate_subject_ids: cand_ids,
            });
        } else if let Some(r) = cat_rows.first() {
            let cat_id: i32 = r.get("id");
            let cat_c_code: String = r.get("course_code");
            let cat_c_name: String = r.get("course_name");
            let cat_reg: String = r.get("regulation");
            let cat_sem: String = r.get("semester");
            let is_open_elective: bool = r.get("is_open_elective");
            let is_institution_wide: bool = r.get("is_institution_wide");
            let branches_str: String = r.get("branches");
            let branches = qp::parse_branches(&branches_str);

            let cat_subject = SubjectWithBranches {
                id: cat_id,
                course_code: cat_c_code,
                course_name: cat_c_name,
                regulation: cat_reg,
                semester: cat_sem,
                is_open_elective,
                is_institution_wide,
                branches,
            };

            // Validate catalogue consistency
            match qp::validate_catalogue_subject(&cat_subject, &semester, &branch) {
                Ok(()) => {
                    if !dry_run {
                        sqlx::query("UPDATE iqps SET subject_id = $1 WHERE id = $2")
                            .bind(cat_id)
                            .bind(paper_id)
                            .execute(&mut *tx)
                            .await?;
                    }
                    linked_count += 1;
                    results.push(BackfillPaperResult::Linked {
                        paper_id,
                        course_code,
                        regulation,
                        semester,
                        branch,
                        subject_id: cat_id,
                    });
                }
                Err(CatalogueValidationError::ContradictorySemester { expected, submitted, .. }) => {
                    conflicting_count += 1;
                    results.push(BackfillPaperResult::Conflicting {
                        paper_id,
                        course_code,
                        regulation,
                        reason: format!(
                            "Contradictory semester: paper specifies '{}' but catalogue defines '{}'",
                            submitted, expected
                        ),
                    });
                }
                Err(CatalogueValidationError::IneligibleBranch { branch: bad_b, eligible_branches, .. }) => {
                    conflicting_count += 1;
                    results.push(BackfillPaperResult::Conflicting {
                        paper_id,
                        course_code,
                        regulation,
                        reason: format!(
                            "Ineligible branch: paper branch '{}' is not eligible for subject (eligible: {})",
                            bad_b, eligible_branches.join(", ")
                        ),
                    });
                }
                Err(CatalogueValidationError::IncompleteBranchMapping { .. }) => {
                    conflicting_count += 1;
                    results.push(BackfillPaperResult::Conflicting {
                        paper_id,
                        course_code,
                        regulation,
                        reason: "Catalogue subject has incomplete branch mapping and is not marked institution-wide".into(),
                    });
                }
            }
        } else {
            skipped_count += 1;
            results.push(BackfillPaperResult::Skipped {
                paper_id,
                course_code,
                regulation,
                reason: format!("Subject not found in catalogue (name in paper was '{}')", course_name),
            });
        }
    }

    if dry_run {
        tx.rollback().await?;
        Ok(BackfillReport {
            total_scanned,
            linked_count,
            already_linked_count,
            skipped_count,
            ambiguous_count,
            conflicting_count,
            results,
            is_dry_run: true,
            committed: false,
        })
    } else {
        tx.commit().await?;
        Ok(BackfillReport {
            total_scanned,
            linked_count,
            already_linked_count,
            skipped_count,
            ambiguous_count,
            conflicting_count,
            results,
            is_dry_run: false,
            committed: true,
        })
    }
}
