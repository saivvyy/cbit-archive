//! SQL queries for the database.
//!
//! Some of these are functions that return a query that is dynamically generated based on requirements.

use crate::qp::Exam;

/// Database initialization query. Not used by the backend directly.
#[allow(dead_code)]
pub const INIT_DB: &str = "
CREATE TABLE IF NOT EXISTS iqps (
	id integer primary key GENERATED ALWAYS AS identity,
	course_code TEXT NOT NULL DEFAULT '',
	course_name TEXT NOT NULL DEFAULT '',
	branch TEXT NOT NULL DEFAULT '',
	regulation TEXT NOT NULL DEFAULT '',
	year INTEGER NOT NULL,
	academic_year TEXT NOT NULL DEFAULT '',
    exam TEXT NOT NULL DEFAULT '',
    semester VARCHAR NOT NULL DEFAULT '',
    note TEXT NOT NULL DEFAULT '',
    filelink TEXT NOT NULL,
    from_library BOOLEAN DEFAULT FALSE,
    upload_timestamp TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    approve_status BOOLEAN DEFAULT FALSE,
    approved_by TEXT DEFAULT '',
    is_deleted BOOLEAN DEFAULT FALSE,
    fts_course_details tsvector GENERATED ALWAYS AS (to_tsvector('english', course_code || ' ' || course_name || ' ' || regulation || ' ' || branch)) stored
);
CREATE INDEX IF NOT EXISTS iqps_fts ON iqps USING gin (fts_course_details);
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE INDEX IF NOT EXISTS idx_course_name_trgm ON iqps USING gin (course_name gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_iqps_regulation ON iqps (regulation);
CREATE INDEX IF NOT EXISTS idx_iqps_branch ON iqps (branch);
CREATE INDEX IF NOT EXISTS idx_iqps_semester ON iqps (semester);";

/// Safe, non-destructive migration script to add CBIT academic domain columns to existing databases
pub const MIGRATE_DB: &str = "
ALTER TABLE iqps ADD COLUMN IF NOT EXISTS branch TEXT NOT NULL DEFAULT '';
ALTER TABLE iqps ADD COLUMN IF NOT EXISTS regulation TEXT NOT NULL DEFAULT '';
ALTER TABLE iqps ADD COLUMN IF NOT EXISTS academic_year TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS idx_iqps_regulation ON iqps (regulation);
CREATE INDEX IF NOT EXISTS idx_iqps_branch ON iqps (branch);
CREATE INDEX IF NOT EXISTS idx_iqps_semester ON iqps (semester);
";

/// Parameters for narrowing question papers in search
#[derive(Debug, Clone, Default)]
pub struct SearchQueryParams {
    pub exam_filter: Vec<Exam>,
    pub branch: Option<String>,
    pub regulation: Option<String>,
    pub semester: Option<String>,
    pub academic_year: Option<String>,
    pub year: Option<i32>,
    pub session: Option<String>,
    pub exam_set: Option<String>,
}

/// Dynamic values bound to parameterized search queries
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchBindValue {
    String(String),
    Int(i32),
}

/// Query to get similar papers. Matches `course_code` ($1) always.
/// Regulation, branch, year, semester, and exam are optionally matched.
///
/// In CBIT, question papers are differentiated along multiple dimensions:
/// two papers are only duplicates if they match on course code, regulation, branch, semester, exam, and year.
///
/// Query parameters:
/// `$1` - `course_code`
/// Additional parameters follow in order if enabled: `regulation`, `branch`, `year`, `semester`, `exam`.
pub fn get_similar_papers_query(
    regulation: bool,
    branch: bool,
    year: bool,
    semester: bool,
    exam: bool,
) -> String {
    let mut param_num = 1;

    format!(
        "SELECT {} from iqps where is_deleted=false and course_code = $1 {} {} {} {} {}",
        ADMIN_DASHBOARD_QP_FIELDS,
        if regulation {
            param_num += 1;
            format!("AND regulation=${}", param_num)
        } else {
            "".to_string()
        },
        if branch {
            param_num += 1;
            format!(
                "AND (branch = '' OR LOWER(branch) = LOWER(${param_num}) OR string_to_array(replace(LOWER(branch), ' ', ''), ',') && string_to_array(replace(LOWER(${param_num}), ' ', ''), ','))"
            )
        } else {
            "".to_string()
        },
        if year {
            param_num += 1;
            format!("AND year=${}", param_num)
        } else {
            "".to_string()
        },
        if semester {
            param_num += 1;
            format!("AND semester=${}", param_num)
        } else {
            "".to_string()
        },
        if exam {
            param_num += 1;
            format!("AND exam=${}", param_num)
        } else {
            "".to_string()
        },
    )
}

/// Soft deletes a paper (sets `approve_status` to false and `is_deleted` to true) of any paper.
pub const SOFT_DELETE_ANY_BY_ID: &str =
    "UPDATE iqps SET approve_status=false, is_deleted = true WHERE id=$1 AND is_deleted = false";

/// Hard deletes a paper (removes it from the database)
pub const HARD_DELETE_BY_ID: &str = "DELETE FROM iqps WHERE id=$1";

/// Gets all soft-deleted papers from the database
pub fn get_get_soft_deleted_papers_query() -> String {
    format!(
        "SELECT {} FROM iqps WHERE is_deleted=true",
        ADMIN_DASHBOARD_QP_FIELDS
    )
}

/// Get a paper with the given id (first parameter `$1`)
pub fn get_get_paper_by_id_query() -> String {
    format!(
        "SELECT {} FROM iqps WHERE id = $1",
        ADMIN_DASHBOARD_QP_FIELDS
    )
}

/// Returns a query that updates a paper's details by id ($1).
/// Parameters:
/// - $1: `id`
/// - $2: `course_code`
/// - $3: `course_name`
/// - $4: `branch`
/// - $5: `regulation`
/// - $6: `year`
/// - $7: `academic_year`
/// - $8: `semester`
/// - $9: `exam`
/// - $10: `note`
/// - $11: `approve_status`
/// - $12: `filelink`
/// - $13: `session`
/// - $14: `exam_set`
/// - $15: `variant`
/// - $16: `approved_by` (optional)
pub fn get_edit_paper_query(approval: bool) -> String {
    format!(
		"UPDATE iqps set course_code=$2, course_name=$3, branch=$4, regulation=$5, year=$6, academic_year=$7, semester=$8, exam=$9, note=$10, approve_status=$11, filelink=$12, session=$13, exam_set=$14, variant=$15, subject_id=$16{} WHERE id=$1 AND is_deleted=false RETURNING {}",
		if approval {", approved_by=$17"} else {""},
        ADMIN_DASHBOARD_QP_FIELDS
	)
}

/// Gets all unapproved papers from the database
pub fn get_all_unapproved_query() -> String {
    format!("SELECT {} FROM iqps WHERE approve_status = false and is_deleted=false ORDER BY upload_timestamp ASC", ADMIN_DASHBOARD_QP_FIELDS)
}

/// Gets the count of unapproved papers in the database
pub const GET_UNAPPROVED_COUNT: &str =
    "SELECT COUNT(*) FROM iqps WHERE approve_status = false AND is_deleted = false";

/// Builds a fully parameterized query and dynamic parameter binds for searching question papers with CBIT domain filters.
///
/// Supports regulation, branch, semester (including odd/even natural classification),
/// academic year, session, exam set, and exam filters.
///
/// Uses numbered parameter placeholders ($1 for search query, $2+ for filters) to eliminate SQL injection
/// and avoid raw string interpolation.
pub fn build_parameterized_search_query(params: &SearchQueryParams) -> (String, Vec<SearchBindValue>) {
    let mut conditions = vec![
        "is_deleted = false".to_string(),
        "approve_status = true".to_string(),
    ];
    let mut binds = Vec::new();
    let mut param_num = 2; // $1 is reserved for search query text

    // Exam filter
    if !params.exam_filter.is_empty() {
        let mut exam_or = Vec::new();
        for exam in &params.exam_filter {
            exam_or.push(format!("exam = ${param_num}"));
            binds.push(SearchBindValue::String(String::from(exam)));
            param_num += 1;
        }
        conditions.push(format!("({} OR exam = '')", exam_or.join(" OR ")));
    }

    // Branch filter - supports canonical codes, aliases, and multi-branch lists ("CSE, CET, AI&ML")
    if let Some(branch) = &params.branch {
        let b = branch.trim();
        if !b.is_empty()
            && !b.eq_ignore_ascii_case("all")
            && !b.eq_ignore_ascii_case("undefined")
            && !b.eq_ignore_ascii_case("null")
        {
            let aliases = crate::registry::get_search_aliases(b);
            let mut placeholders = Vec::new();
            for alias in aliases {
                placeholders.push(format!("${param_num}"));
                binds.push(SearchBindValue::String(alias));
                param_num += 1;
            }
            if !placeholders.is_empty() {
                conditions.push(format!(
                    "regexp_split_to_array(LOWER(branch), '\\s*[,/]\\s*') && ARRAY[{}]::text[]",
                    placeholders.join(", ")
                ));
            }
        }
    }

    // Regulation filter - mandatory first-class dimension
    if let Some(regulation) = &params.regulation {
        let r = regulation.trim();
        if !r.is_empty()
            && !r.eq_ignore_ascii_case("all")
            && !r.eq_ignore_ascii_case("undefined")
            && !r.eq_ignore_ascii_case("null")
        {
            conditions.push(format!("UPPER(regulation) = UPPER(${param_num})"));
            binds.push(SearchBindValue::String(r.to_string()));
            param_num += 1;
        }
    }

    // Semester filter - supports specific semester 1..8, or derived odd/even classification
    if let Some(semester) = &params.semester {
        let s = semester.trim().to_lowercase();
        if s == "odd" {
            conditions.push("semester IN ('1', '3', '5', '7')".to_string());
        } else if s == "even" {
            conditions.push("semester IN ('2', '4', '6', '8')".to_string());
        } else if !s.is_empty() && s != "all" && s != "undefined" && s != "null" {
            conditions.push(format!("semester = ${param_num}"));
            binds.push(SearchBindValue::String(s));
            param_num += 1;
        }
    }

    // Academic Year filter
    if let Some(ay) = &params.academic_year {
        let a = ay.trim();
        if !a.is_empty()
            && !a.eq_ignore_ascii_case("all")
            && !a.eq_ignore_ascii_case("undefined")
            && !a.eq_ignore_ascii_case("null")
        {
            conditions.push(format!("academic_year = ${param_num}"));
            binds.push(SearchBindValue::String(a.to_string()));
            param_num += 1;
        }
    }

    // Exam calendar year filter
    if let Some(year) = params.year {
        conditions.push(format!("year = ${param_num}"));
        binds.push(SearchBindValue::Int(year));
        param_num += 1;
    }

    // Session filter (FN/AN) - optional variant filter
    if let Some(session) = &params.session {
        let s = session.trim();
        if !s.is_empty()
            && !s.eq_ignore_ascii_case("all")
            && !s.eq_ignore_ascii_case("undefined")
            && !s.eq_ignore_ascii_case("null")
        {
            conditions.push(format!("UPPER(session) = UPPER(${param_num})"));
            binds.push(SearchBindValue::String(s.to_string()));
            param_num += 1;
        }
    }

    // Exam set filter (A/B/C/D) - optional variant filter
    if let Some(exam_set) = &params.exam_set {
        let es = exam_set.trim();
        if !es.is_empty()
            && !es.eq_ignore_ascii_case("all")
            && !es.eq_ignore_ascii_case("undefined")
            && !es.eq_ignore_ascii_case("null")
        {
            conditions.push(format!("UPPER(exam_set) = UPPER(${param_num})"));
            binds.push(SearchBindValue::String(es.to_string()));
            let _ = param_num;
        }
    }

    let where_clause = format!("WHERE {}", conditions.join(" AND "));

    let sql = format!("
            WITH filtered AS (
                SELECT * from iqps {where_clause} ORDER BY year DESC
            ),
            fuzzy AS (
                SELECT id,
                similarity(course_code || ' ' || course_name, $1) AS sim_score,
                row_number() OVER (ORDER BY similarity(course_code || ' ' || course_name, $1) DESC) AS rank_ix
                FROM filtered
                WHERE (course_code || ' ' || course_name) %>> $1
                ORDER BY rank_ix
                LIMIT 30
            ),
            full_text AS (
                SELECT id,
                    ts_rank_cd(fts_course_details, websearch_to_tsquery($1)) AS rank_score,
                    row_number() OVER (ORDER BY ts_rank_cd(fts_course_details, websearch_to_tsquery($1)) DESC) AS rank_ix
                FROM filtered
                WHERE fts_course_details @@ websearch_to_tsquery($1)
                ORDER BY rank_ix
                LIMIT 30
            ),
            partial_search AS (
                SELECT id,
                    ts_rank_cd(fts_course_details, {to_tsquery}) AS rank_score,
                    row_number() OVER (ORDER BY ts_rank_cd(fts_course_details, {to_tsquery}) DESC) as rank_ix
                FROM filtered
                WHERE websearch_to_tsquery('simple', $1)::text <> '' AND fts_course_details @@ ({to_tsquery})
                LIMIT 30
            ),
            ranked AS (
                SELECT coalesce(fuzzy.id, full_text.id, partial_search.id) AS id,
                    coalesce(1.0 / (50 + fuzzy.rank_ix), 0.0) * 1 +
                    coalesce(1.0 / (50 + full_text.rank_ix), 0.0) * 1 +
                    coalesce(1.0 / (50 + partial_search.rank_ix), 0.0) * 1 AS score
                FROM fuzzy
                    FULL OUTER JOIN full_text ON fuzzy.id = full_text.id
                    FULL OUTER JOIN partial_search ON coalesce(fuzzy.id, full_text.id) = partial_search.id
            ),
            result AS (
                SELECT {intermediate_fields}
                FROM filtered
                LEFT JOIN ranked ON filtered.id = ranked.id
                WHERE ($1 = '' OR ranked.id IS NOT NULL)
                ORDER BY
                    CASE WHEN $1 = '' THEN 0.0 ELSE coalesce(ranked.score, 0.0) END DESC,
                    filtered.year DESC,
                    filtered.course_code ASC
                LIMIT 50
            ) SELECT {search_qp_fields} FROM result",
            search_qp_fields = SEARCH_QP_FIELDS,
            to_tsquery = "CASE WHEN websearch_to_tsquery('simple', $1)::text = '' THEN ''::tsquery ELSE to_tsquery('simple', websearch_to_tsquery('simple', $1)::text || ':*') END",
            where_clause = where_clause,
            intermediate_fields = ADMIN_DASHBOARD_QP_FIELDS.split(", ").map(|field| format!("filtered.{}", field)).collect::<Vec<String>>().join(", ")
        );

    (sql, binds)
}

/// Returns the query string for searching question papers with CBIT domain filters.
pub fn get_qp_search_query(params: &SearchQueryParams) -> String {
    build_parameterized_search_query(params).0
}

/// List of fields in the [`crate::qp::AdminDashboardQP`] to be used with SELECT clauses
pub const ADMIN_DASHBOARD_QP_FIELDS: &str = "id, filelink, from_library, course_code, course_name, branch, regulation, year, academic_year, semester, exam, note, upload_timestamp, approve_status, file_hash, session, exam_set, variant, subject_id";

/// List of fields in the [`crate::qp::BaseQP`] to be used with SELECT clauses
pub const SEARCH_QP_FIELDS: &str =
    "id, filelink, from_library, course_code, course_name, branch, regulation, year, academic_year, semester, exam, note, file_hash, session, exam_set, variant, subject_id";

/// Query to look up a paper by its SHA-256 file hash ($1)
pub fn get_paper_by_hash_query() -> String {
    format!(
        "SELECT {} FROM iqps WHERE file_hash = $1 AND is_deleted = false LIMIT 1",
        ADMIN_DASHBOARD_QP_FIELDS
    )
}

/// Insert a newly uploaded file in the db (and return the id)
/// Parameters: `course_code`, `course_name`, `branch`, `regulation`, `year`, `academic_year`, `exam`, `semester`, `note`, `filelink`, `from_library`, `file_hash`, `session`, `exam_set`, `variant`, `subject_id`
pub const INSERT_NEW_QP: &str = "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, note, filelink, from_library, file_hash, session, exam_set, variant, subject_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING id";

/// Updates the filelink ($2) of a paper with the given id ($1).
pub const UPDATE_FILELINK: &str = "UPDATE iqps SET filelink=$2 WHERE id=$1";

/// Insert a library paper in the db
/// Parameters: `course_code`, `course_name`, `branch`, `regulation`, `year`, `academic_year`, `exam`, `semester`, `note`, `filelink`, `approve_status`, `file_hash`, `session`, `exam_set`, `variant`, `subject_id`
pub const INSERT_NEW_LIBRARY_QP: &str = "INSERT INTO iqps (course_code, course_name, branch, regulation, year, academic_year, exam, semester, note, filelink, from_library, approve_status, file_hash, session, exam_set, variant, subject_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, true, $11, $12, $13, $14, $15, $16) RETURNING id";

/// Get total number of approved papers
pub const GET_APPROVED_COUNT: &str = "SELECT COUNT(*) FROM iqps WHERE approve_status = true AND is_deleted = false";

/// Get total number of distinct courses with at least one approved, published, non-deleted question paper.
/// In CBIT, courses are identified by (course_code, regulation) to prevent merging syllabi across regulations.
pub const GET_TOTAL_COURSES_COUNT: &str = "SELECT COUNT(DISTINCT (UPPER(TRIM(course_code)), UPPER(TRIM(COALESCE(regulation, ''))))) FROM iqps WHERE approve_status = true AND is_deleted = false AND TRIM(course_code) != '' AND course_code IS NOT NULL";

/// Look up a verified subject from the CBIT catalogue by course_code ($1) and regulation ($2)
pub const GET_SUBJECT_BY_CODE_AND_REG: &str = "
    SELECT s.id, s.course_code, s.course_name, s.regulation, s.semester, s.is_open_elective, s.is_institution_wide,
           COALESCE(string_agg(sb.branch, ','), '') as branches
    FROM subjects s
    LEFT JOIN subject_branches sb ON s.id = sb.subject_id
    WHERE UPPER(s.course_code) = UPPER($1) AND UPPER(s.regulation) = UPPER($2)
    GROUP BY s.id, s.course_code, s.course_name, s.regulation, s.semester, s.is_open_elective, s.is_institution_wide
";
