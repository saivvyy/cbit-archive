//! Utils for parsing question paper details for CBIT

use color_eyre::eyre::eyre;
use duplicate::duplicate_item;
use serde::Deserialize;
use serde::Serialize;

use crate::env::EnvVars;

/// Classification of a semester as Odd or Even at CBIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SemesterClassification {
    Odd,
    Even,
}

/// Represents a semester (1–8) for CBIT.
///
/// Semesters 1, 3, 5, 7 are naturally Odd.
/// Semesters 2, 4, 6, 8 are naturally Even.
///
/// The odd/even classification is derived and not modeled as a separate semester number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Semester {
    Sem1,
    Sem2,
    Sem3,
    Sem4,
    Sem5,
    Sem6,
    Sem7,
    Sem8,
    Unknown,
}

impl Semester {
    /// Returns the integer semester number (1..=8) if known.
    pub fn number(&self) -> Option<u8> {
        match self {
            Semester::Sem1 => Some(1),
            Semester::Sem2 => Some(2),
            Semester::Sem3 => Some(3),
            Semester::Sem4 => Some(4),
            Semester::Sem5 => Some(5),
            Semester::Sem6 => Some(6),
            Semester::Sem7 => Some(7),
            Semester::Sem8 => Some(8),
            Semester::Unknown => None,
        }
    }

    /// Derives the natural classification (Odd or Even) from the semester number.
    pub fn classification(&self) -> Option<SemesterClassification> {
        match self.number() {
            Some(n) if n % 2 == 1 => Some(SemesterClassification::Odd),
            Some(n) if n % 2 == 0 => Some(SemesterClassification::Even),
            _ => None,
        }
    }

    /// Returns a slice of odd semesters (1, 3, 5, 7).
    pub fn odd_semesters() -> &'static [Semester] {
        &[Semester::Sem1, Semester::Sem3, Semester::Sem5, Semester::Sem7]
    }

    /// Returns a slice of even semesters (2, 4, 6, 8).
    pub fn even_semesters() -> &'static [Semester] {
        &[Semester::Sem2, Semester::Sem4, Semester::Sem6, Semester::Sem8]
    }
}

impl TryFrom<&str> for Semester {
    type Error = color_eyre::eyre::Error;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let trimmed = value.trim().to_lowercase();
        let s = trimmed.as_str();

        // Direct number or "semX"
        if s == "1" || s == "sem1" || s == "sem-1" || s == "i" || s == "autumn" {
            Ok(Semester::Sem1)
        } else if s == "2" || s == "sem2" || s == "sem-2" || s == "ii" || s == "spring" {
            Ok(Semester::Sem2)
        } else if s == "3" || s == "sem3" || s == "sem-3" || s == "iii" {
            Ok(Semester::Sem3)
        } else if s == "4" || s == "sem4" || s == "sem-4" || s == "iv" {
            Ok(Semester::Sem4)
        } else if s == "5" || s == "sem5" || s == "sem-5" || s == "v" {
            Ok(Semester::Sem5)
        } else if s == "6" || s == "sem6" || s == "sem-6" || s == "vi" {
            Ok(Semester::Sem6)
        } else if s == "7" || s == "sem7" || s == "sem-7" || s == "vii" {
            Ok(Semester::Sem7)
        } else if s == "8" || s == "sem8" || s == "sem-8" || s == "viii" {
            Ok(Semester::Sem8)
        } else if s.is_empty() || s == "unknown" {
            Ok(Semester::Unknown)
        } else {
            Err(eyre!("Error parsing semester: Invalid value '{}'. Expected 1-8.", value))
        }
    }
}

impl From<&Semester> for String {
    fn from(value: &Semester) -> Self {
        match value {
            Semester::Sem1 => "1".into(),
            Semester::Sem2 => "2".into(),
            Semester::Sem3 => "3".into(),
            Semester::Sem4 => "4".into(),
            Semester::Sem5 => "5".into(),
            Semester::Sem6 => "6".into(),
            Semester::Sem7 => "7".into(),
            Semester::Sem8 => "8".into(),
            Semester::Unknown => "".into(),
        }
    }
}

/// Represents the exam type of the paper at CBIT.
///
/// Supported primary categories:
/// - Mid Semester 1 (Mid 1 / CIE 1)
/// - Mid Semester 2 (Mid 2 / CIE 2)
/// - Semester End Examination (SEE)
/// - Supplementary Examination
///
/// Extensible via the `Other(String)` variant so new CBIT-specific exam
/// categories can be added without database redesign.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Exam {
    /// Mid Semester 1 Examination (CIE 1), parsed from `mid1`, `midsem1`, `cie1`
    Mid1,
    /// Mid Semester 2 Examination (CIE 2), parsed from `mid2`, `midsem2`, `cie2`
    Mid2,
    /// Semester End Examination (SEE), parsed from `see`, `endsem`, `main`, `regular`, `backlog`
    SEE,
    /// Supplementary Examination, parsed from `supplementary`, `supply`, `supple`
    Supplementary,
    /// Extensible custom or future examination category
    Other(String),
    /// Unknown exam type
    Unknown,
}

/// Deterministically normalizes an exam heading or string into canonical exam category
/// (`"mid1"`, `"mid2"`, `"see"`, or `"supplementary"`).
///
/// Prioritizes explicit `Supplementary`/`Supply` over generic `Backlog`, and maps CBIT's
/// common `"Main / Backlog"`, `"Regular / Backlog"`, and `"Backlog Examination"` headings to `"see"`.
pub fn normalize_exam_category(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }

    let normalized: String = lower
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let collapsed = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    let tokens: Vec<&str> = collapsed.split_whitespace().collect();
    let has_token = |t: &str| tokens.contains(&t);

    // 1. Mid 2 / Class Test 2 (check before Mid 1 to avoid Roman numeral I/II prefix overlap)
    if has_token("mid2")
        || has_token("midsem2")
        || has_token("cie2")
        || has_token("iimid")
        || has_token("ct2")
        || collapsed.contains("mid 2")
        || collapsed.contains("mid sem 2")
        || collapsed.contains("mid semester 2")
        || collapsed.contains("cie 2")
        || collapsed.contains("ii mid")
        || collapsed.contains("class test 2")
        || collapsed.contains("class test ii")
        || collapsed.contains("ct 2")
        || collapsed.contains("ct ii")
    {
        return Some("mid2");
    }

    // 2. Mid 1 / Class Test 1
    if has_token("mid1")
        || has_token("midsem1")
        || has_token("cie1")
        || has_token("imid")
        || has_token("ct1")
        || collapsed.contains("mid 1")
        || collapsed.contains("mid sem 1")
        || collapsed.contains("mid semester 1")
        || collapsed.contains("cie 1")
        || collapsed.contains("i mid")
        || collapsed.contains("class test 1")
        || collapsed.contains("class test i")
        || collapsed.contains("ct 1")
        || collapsed.contains("ct i")
    {
        return Some("mid1");
    }

    // 3. Explicit Supplementary / Supply takes precedence over generic Backlog
    if has_token("supplementary") || has_token("supply") || has_token("supple") {
        return Some("supplementary");
    }

    // 4. Semester End Examination (including Main / Backlog, Regular / Backlog, and Backlog Examination)
    if has_token("see")
        || has_token("endsem")
        || has_token("semesterend")
        || has_token("main")
        || has_token("regular")
        || has_token("backlog")
        || collapsed.contains("semester end")
        || collapsed.contains("end sem")
        || collapsed.contains("end examination")
    {
        return Some("see");
    }

    None
}

impl TryFrom<&str> for Exam {
    type Error = color_eyre::eyre::Error;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let trimmed = value.trim().to_lowercase();
        let s = trimmed.as_str();

        if s == "mid1"
            || s == "midsem1"
            || s == "mid-1"
            || s == "cie1"
            || s == "cie-1"
            || s == "i-mid"
            || s == "imid"
            || s == "ct1"
            || s == "ct-1"
            || s == "ct_1"
            || s == "ct 1"
            || s == "ct-i"
            || s == "ct i"
            || s == "class_test_1"
            || s == "class_test_i"
            || s == "class-test-1"
            || s == "class-test-i"
            || s == "class test 1"
            || s == "class test-i"
            || s == "class test i"
        {
            Ok(Exam::Mid1)
        } else if s == "mid2"
            || s == "midsem2"
            || s == "mid-2"
            || s == "cie2"
            || s == "cie-2"
            || s == "ii-mid"
            || s == "iimid"
            || s == "ct2"
            || s == "ct-2"
            || s == "ct_2"
            || s == "ct 2"
            || s == "ct-ii"
            || s == "ct ii"
            || s == "class_test_2"
            || s == "class_test_ii"
            || s == "class-test-2"
            || s == "class-test-ii"
            || s == "class test 2"
            || s == "class test-ii"
            || s == "class test ii"
        {
            Ok(Exam::Mid2)
        } else if s == "see"
            || s == "endsem"
            || s == "main"
            || s == "regular"
            || s == "backlog"
            || s == "semester-end"
            || s == "semester_end"
            || s == "semesterend"
        {
            Ok(Exam::SEE)
        } else if s == "supplementary" || s == "supply" || s == "supple" {
            Ok(Exam::Supplementary)
        } else if s == "midsem"
            || s == "cie"
            || s == "ct"
            || s == "class_test"
            || s == "class-test"
            || s == "class test"
        {
            // Ambiguous mid-semester / class test: Cannot assume Mid 1 or Mid 2
            Err(eyre!(
                "Ambiguous examination category '{}'. Please specify 'mid1' or 'mid2'.",
                value
            ))
        } else if s.is_empty() || s == "unknown" {
            Ok(Exam::Unknown)
        } else {
            // Validate legitimate extensible exam category slug: alphanumeric, underscores, hyphens (2-32 chars)
            let slug = s.replace(' ', "_");
            if slug.len() >= 2 && slug.len() <= 32 && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                Ok(Exam::Other(slug))
            } else {
                Err(eyre!("Invalid examination type '{}'. Expected mid1, mid2, see, supplementary, or a valid slug (2-32 alphanumeric characters).", value))
            }
        }
    }
}

/// Validates whether a regulation string is a valid non-empty identifier.
///
/// Question paper regulations are open and not restricted to a closed whitelist.
/// Any valid identifier (e.g. R22, R22A, R20, R18, R25, etc.) is accepted and preserved.
pub fn is_valid_regulation(regulation: &str) -> bool {
    let r = regulation.trim();
    if r.len() < 2 || r.len() > 32 {
        return false;
    }
    if r.eq_ignore_ascii_case("R") {
        return false;
    }
    r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c.is_ascii_whitespace())
}

/// Canonicalizes a regulation identifier or alias against the configured regulation registry.
pub fn canonicalize_regulation(regulation: &str) -> String {
    crate::registry::canonicalize_regulation(regulation)
}

/// Canonicalizes a branch identifier or alias against the configured branch registry.
pub fn canonicalize_branch(branch: &str) -> String {
    crate::registry::canonicalize_branch(branch)
}

/// Validates whether an academic year string follows the canonical YYYY-YYYY format (e.g. 2023-2024).
pub fn is_valid_academic_year(ay: &str) -> bool {
    let parts: Vec<&str> = ay.trim().split('-').collect();
    if parts.len() != 2 {
        return false;
    }
    if let (Ok(start), Ok(end)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) {
        start >= 1970 && end == start + 1
    } else {
        false
    }
}

impl From<&Exam> for String {
    fn from(value: &Exam) -> Self {
        match value {
            Exam::Mid1 => "mid1".into(),
            Exam::Mid2 => "mid2".into(),
            Exam::SEE => "see".into(),
            Exam::Supplementary => "supplementary".into(),
            Exam::Other(custom) => custom.clone(),
            Exam::Unknown => "".into(),
        }
    }
}

#[duplicate_item(
    Serializable;
    [ Exam ];
    [ Semester ];
)]
impl Serialize for Serializable {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(String::from(self).as_str())
    }
}

impl<'de> Deserialize<'de> for Semester {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Semester::try_from(s.as_str()).map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for Exam {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Exam::try_from(s.as_str()).map_err(serde::de::Error::custom)
    }
}

pub trait WithUrl: Sized {
    /// Returns the question paper with the full static files URL in the `filelink` field instead of just the slug.
    fn with_url(self, env_vars: &EnvVars) -> Result<Self, color_eyre::eyre::Error>;
}

/// Splits a branch string on the given delimiter characters ONLY at parenthesis depth 0,
/// so parenthesized specializations like `CSE (IoT, CSBCT)` remain intact as a single token.
pub fn split_branch_tokens<'a>(branches_str: &'a str, delims: &[char]) -> Vec<&'a str> {
    let mut tokens = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;

    for (idx, ch) in branches_str.char_indices() {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && delims.contains(&ch) => {
                let slice = branches_str[start..idx].trim();
                if !slice.is_empty() {
                    tokens.push(slice);
                }
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }

    let tail = branches_str[start..].trim();
    if !tail.is_empty() {
        tokens.push(tail);
    }
    tokens
}

/// Splits a single comma/slash segment on `&` and case-insensitive `and` at parenthesis depth 0,
/// while recombining known compound department names such as `AI & DS`, `AI AND DS`,
/// `AI & ML`, and `Artificial Intelligence & Data Science`.
fn split_conjunction_preserving_compounds(segment: &str) -> Vec<String> {
    let mut raw_parts: Vec<String> = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    let bytes = segment.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let ch = segment[i..].chars().next().unwrap();
        match ch {
            '(' => {
                depth = depth.saturating_add(1);
                i += ch.len_utf8();
            }
            ')' => {
                depth = depth.saturating_sub(1);
                i += ch.len_utf8();
            }
            '&' if depth == 0 => {
                let slice = segment[start..i].trim();
                if !slice.is_empty() {
                    raw_parts.push(slice.to_string());
                }
                i += 1;
                start = i;
            }
            _ if depth == 0 && (ch == 'a' || ch == 'A') => {
                // Match whole-word "and" surrounded by whitespace
                let prev_ws = i > 0 && bytes[i - 1].is_ascii_whitespace();
                if prev_ws && i + 4 <= bytes.len() {
                    let word = &segment[i..i + 3];
                    let next_ws = bytes[i + 3].is_ascii_whitespace();
                    if word.eq_ignore_ascii_case("and") && next_ws {
                        let slice = segment[start..i].trim();
                        if !slice.is_empty() {
                            raw_parts.push(slice.to_string());
                        }
                        i += 3;
                        start = i;
                        continue;
                    }
                }
                i += ch.len_utf8();
            }
            _ => {
                i += ch.len_utf8();
            }
        }
    }

    let tail = segment[start..].trim();
    if !tail.is_empty() {
        raw_parts.push(tail.to_string());
    }

    let mut merged: Vec<String> = Vec::with_capacity(raw_parts.len());
    let mut idx = 0;
    while idx < raw_parts.len() {
        if idx + 1 < raw_parts.len() {
            let left = raw_parts[idx].trim().to_ascii_uppercase();
            let right = raw_parts[idx + 1].trim().to_ascii_uppercase();
            let combined = match (left.as_str(), right.as_str()) {
                ("AI", "DS") => Some("AI&DS"),
                ("AI", "ML") => Some("AI&ML"),
                ("ARTIFICIAL INTELLIGENCE", "DATA SCIENCE") => {
                    Some("ARTIFICIAL INTELLIGENCE & DATA SCIENCE")
                }
                ("ARTIFICIAL INTELLIGENCE", "MACHINE LEARNING") => {
                    Some("CSE (AI & ML)")
                }
                ("ELECTRICAL", "ELECTRONICS ENGINEERING") => {
                    Some("ELECTRICAL & ELECTRONICS ENGINEERING")
                }
                ("COMPUTER SCIENCE", "ENGINEERING") => {
                    Some("COMPUTER SCIENCE & ENGINEERING")
                }
                _ => None,
            };
            if let Some(compound) = combined {
                merged.push(compound.to_string());
                idx += 2;
                continue;
            }
        }
        merged.push(raw_parts[idx].clone());
        idx += 1;
    }
    merged
}

/// Parses a comma/slash/conjunction-separated list of branches into a deduplicated vector of
/// canonical uppercase branch codes, preserving compound names like `AI&DS` and `CSE (IoT, CSBCT)`.
pub fn parse_branches(branches_str: &str) -> Vec<String> {
    let mut trimmed = branches_str.trim();
    if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.len() >= 2 {
        // Strip outer wrapping parentheses only if they enclose the entire string
        let mut depth: usize = 0;
        let mut wraps_all = true;
        for (idx, ch) in trimmed.char_indices() {
            match ch {
                '(' => depth = depth.saturating_add(1),
                ')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && idx < trimmed.len() - 1 {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all {
            trimmed = trimmed[1..trimmed.len() - 1].trim();
        }
    }

    let mut branches = Vec::new();
    for seg in split_branch_tokens(trimmed, &[',', '/']) {
        for tok in split_conjunction_preserving_compounds(seg) {
            let canonical = crate::registry::canonicalize_branch(&tok);
            if !canonical.is_empty() && !branches.contains(&canonical) {
                branches.push(canonical);
            }
        }
    }
    branches
}

/// Normalizes a branch string into a canonical, deduplicated comma-separated list (e.g. "CSE, IT, ECE").
pub fn normalize_branches(branches_str: &str) -> String {
    parse_branches(branches_str).join(", ")
}

/// Checks whether a target branch is eligible given a paper's branch string.
/// Supports single branches ("CSE"), multi-branch lists ("CSE, IT, ECE"), or open/unrestricted ("").
pub fn is_branch_eligible(paper_branches: &str, target_branch: &str) -> bool {
    let target = target_branch.trim();
    if target.is_empty() || target.eq_ignore_ascii_case("ALL") {
        return true;
    }
    let paper_b = parse_branches(paper_branches);
    if paper_b.is_empty() {
        // Empty branch means common to all or unassigned
        return true;
    }
    let target_b = parse_branches(target);
    target_b.iter().any(|t| paper_b.contains(t))
}

/// Representation of a verified course from the CBIT Subject Catalogue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubjectWithBranches {
    pub id: i32,
    pub course_code: String,
    pub course_name: String,
    pub regulation: String,
    pub semester: String,
    pub is_open_elective: bool,
    pub is_institution_wide: bool,
    pub branches: Vec<String>,
}

/// Errors occurring during subject catalogue validation.
#[derive(Debug, PartialEq, Eq)]
pub enum CatalogueValidationError {
    ContradictorySemester {
        submitted: String,
        expected: String,
        course_code: String,
        regulation: String,
    },
    IncompleteBranchMapping {
        course_code: String,
        regulation: String,
    },
    IneligibleBranch {
        branch: String,
        course_code: String,
        regulation: String,
        eligible_branches: Vec<String>,
    },
}

impl std::fmt::Display for CatalogueValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CatalogueValidationError::ContradictorySemester {
                submitted,
                expected,
                course_code,
                regulation,
            } => write!(
                f,
                "Submitted semester '{}' contradicts subject catalogue definition for {} under {} (expected semester '{}').",
                submitted, course_code, regulation, expected
            ),
            CatalogueValidationError::IncompleteBranchMapping {
                course_code,
                regulation,
            } => write!(
                f,
                "Subject {} under {} has incomplete branch mapping in the catalogue and is not marked institution-wide.",
                course_code, regulation
            ),
            CatalogueValidationError::IneligibleBranch {
                branch,
                course_code,
                regulation,
                eligible_branches,
            } => write!(
                f,
                "Branch '{}' is not eligible for subject {} under {} (eligible branches: {}).",
                branch, course_code, regulation, eligible_branches.join(", ")
            ),
        }
    }
}

impl std::error::Error for CatalogueValidationError {}

/// Validates submitted paper metadata against a verified subject from the CBIT Subject Catalogue.
///
/// Rules:
/// - Semester consistency: if catalogue defines a semester, submitted semester must match.
/// - Institution-wide subjects (`is_institution_wide = true`): explicitly eligible across all branches.
/// - Open electives (`is_open_elective = true`): describes academic classification; eligibility must be
///   explicitly represented. If available to all branches, `is_institution_wide` must be true.
///   If restricted, eligibility is strictly enforced against `branches`.
/// - Department-specific subjects: must have non-empty `branches` in catalogue; submitted branches must all be in `branches`.
/// - Incomplete catalogue data: subject not marked institution-wide with no mapped branches rejects uploads until catalogue is fixed.
pub fn validate_catalogue_subject(
    cat_subject: &SubjectWithBranches,
    submitted_semester: &str,
    submitted_branch: &str,
) -> Result<(), CatalogueValidationError> {
    // 1. Validate semester consistency
    if !cat_subject.semester.is_empty() && !submitted_semester.is_empty() {
        if let (Ok(sub_sem), Ok(cat_sem)) = (
            Semester::try_from(submitted_semester),
            Semester::try_from(cat_subject.semester.as_str()),
        ) {
            if sub_sem != cat_sem {
                return Err(CatalogueValidationError::ContradictorySemester {
                    submitted: submitted_semester.to_string(),
                    expected: cat_subject.semester.clone(),
                    course_code: cat_subject.course_code.clone(),
                    regulation: cat_subject.regulation.clone(),
                });
            }
        }
    }

    // 2. Validate branch eligibility
    // - Institution-wide subjects are explicitly eligible across all branches.
    // - Open electives and department subjects not marked institution-wide must have explicit branches.
    // - Eligibility is never inferred from is_open_elective alone.
    if cat_subject.is_institution_wide {
        // Explicitly universal course: eligible for any branch
        Ok(())
    } else if cat_subject.branches.is_empty() {
        // Incomplete catalogue data: not marked institution-wide and has no mapped branches
        Err(CatalogueValidationError::IncompleteBranchMapping {
            course_code: cat_subject.course_code.clone(),
            regulation: cat_subject.regulation.clone(),
        })
    } else {
        // Restricted to explicitly eligible branches (for department-specific subjects or restricted open electives)
        let submitted = parse_branches(submitted_branch);
        for b in &submitted {
            if !cat_subject.branches.contains(b) {
                return Err(CatalogueValidationError::IneligibleBranch {
                    branch: b.clone(),
                    course_code: cat_subject.course_code.clone(),
                    regulation: cat_subject.regulation.clone(),
                    eligible_branches: cat_subject.branches.clone(),
                });
            }
        }
        Ok(())
    }
}

/// Classification of paper similarity and duplicate status for CBIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DuplicateClassification {
    /// Identical SHA-256 file hash with matching academic metadata
    ConfirmedFileDuplicate,
    /// Matching academic metadata (course, reg, sem, exam, year), but different file hash
    PossibleAcademicDuplicate,
    /// Different known session, set, or variant (e.g. Set A vs Set B, FN vs AN)
    DistinctVariant,
    /// Identical SHA-256 file hash, but conflicting academic metadata
    MetadataConflict,
    /// No collision / unique paper
    None,
}

impl DuplicateClassification {
    /// Classifies the duplicate relationship between an incoming/compared paper and an existing record.
    ///
    /// `hash_trusted`: Must be `true` ONLY if the incoming hash was computed server-side from uploaded bytes
    /// or retrieved from the database by a verified paper ID. Client-supplied hashes without server verification
    /// must pass `hash_trusted = false` to prevent forged hash collisions.
    pub fn classify(
        incoming_hash: &str,
        hash_trusted: bool,
        incoming_code: &str,
        incoming_reg: &str,
        incoming_year: i32,
        incoming_sem: &str,
        incoming_exam: &str,
        incoming_session: &str,
        incoming_set: &str,
        incoming_variant: &str,
        existing: &BaseQP,
    ) -> Self {
        let has_hash = hash_trusted && !incoming_hash.is_empty() && !existing.file_hash.is_empty();
        let hash_match = has_hash && incoming_hash.eq_ignore_ascii_case(&existing.file_hash);

        let code_match = incoming_code.trim().eq_ignore_ascii_case(existing.course_code.trim());
        let reg_match = incoming_reg.trim().eq_ignore_ascii_case(existing.regulation.trim());
        let year_match = incoming_year == existing.year;
        let sem_match = incoming_sem.trim().eq_ignore_ascii_case(&String::from(&existing.semester));
        let exam_match = incoming_exam.trim().eq_ignore_ascii_case(&String::from(&existing.exam));

        let academic_metadata_matches = code_match && reg_match && year_match && sem_match && exam_match;

        let has_variant_distinction = {
            let session_diff = !incoming_session.is_empty()
                && !existing.session.is_empty()
                && !incoming_session.trim().eq_ignore_ascii_case(existing.session.trim());
            let set_diff = !incoming_set.is_empty()
                && !existing.exam_set.is_empty()
                && !incoming_set.trim().eq_ignore_ascii_case(existing.exam_set.trim());
            let variant_diff = !incoming_variant.is_empty()
                && !existing.variant.is_empty()
                && !incoming_variant.trim().eq_ignore_ascii_case(existing.variant.trim());
            session_diff || set_diff || variant_diff
        };

        if hash_match {
            if academic_metadata_matches && !has_variant_distinction {
                DuplicateClassification::ConfirmedFileDuplicate
            } else {
                DuplicateClassification::MetadataConflict
            }
        } else if academic_metadata_matches {
            if has_variant_distinction {
                DuplicateClassification::DistinctVariant
            } else {
                DuplicateClassification::PossibleAcademicDuplicate
            }
        } else {
            DuplicateClassification::None
        }
    }
}

#[derive(Deserialize, Clone)]
/// The details for a question paper in the library archive
pub struct LibraryQP {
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
    pub approve_status: bool,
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

#[derive(Serialize, Deserialize, Clone, sqlx::FromRow)]
/// The fields of a question paper sent from the search endpoint
pub struct BaseQP {
    pub id: i32,
    pub filelink: String,
    pub from_library: bool,
    pub course_code: String,
    pub course_name: String,
    pub branch: String,
    pub regulation: String,
    pub year: i32,
    pub academic_year: String,
    pub semester: Semester,
    pub exam: Exam,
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
    #[serde(default, skip_deserializing)]
    #[sqlx(default)]
    pub duplicate_classification: Option<DuplicateClassification>,
}

impl BaseQP {
    /// Returns true if this paper has no assigned regulation (e.g. legacy record or unclassified upload)
    pub fn is_unclassified(&self) -> bool {
        self.regulation.trim().is_empty()
    }
}

#[derive(Serialize, Deserialize, Clone, sqlx::FromRow)]
/// The fields of a question paper sent from the admin dashboard endpoints
pub struct AdminDashboardQP {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub qp: BaseQP,
    pub upload_timestamp: chrono::NaiveDateTime,
    pub approve_status: bool,
}

impl WithUrl for BaseQP {
    fn with_url(self, env_vars: &EnvVars) -> Result<Self, color_eyre::eyre::Error> {
        Ok(Self {
            filelink: env_vars.paths.get_url_from_slug(&self.filelink)?,
            ..self
        })
    }
}

impl WithUrl for AdminDashboardQP {
    fn with_url(self, env_vars: &EnvVars) -> Result<Self, color_eyre::eyre::Error> {
        Ok(Self {
            qp: self.qp.with_url(env_vars)?,
            ..self
        })
    }
}
