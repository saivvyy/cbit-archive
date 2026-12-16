//! Database stuff. See submodules also.

use color_eyre::eyre::eyre;
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgPoolOptions, prelude::FromRow};
use std::time::Duration;

use crate::{
    env::EnvVars,
    pathutils::{PaperCategory, Paths},
    qp::{self, AdminDashboardQP, Exam, LibraryQP, Semester},
    routing::{EditReq, FileDetails},
};

mod models;
pub mod migrations;
pub mod queries;

/// The database
pub struct Database {
    connection: PgPool,
}

#[derive(FromRow)]
/// Needed this to use the `query_as()` function of sqlx. There is probably a better way to do this but this is my first time, sorry.
struct Breh {
    id: i32,
}

impl Database {
    /// Creates a new database connection given the environment variables.
    pub async fn new(env_vars: &EnvVars) -> Result<Self, sqlx::Error> {
        let masked = crate::env::mask_database_url(&env_vars.database_url);
        tracing::info!("Connecting to PostgreSQL database at {}", masked);

        let conn_pool = PgPoolOptions::new()
            .max_connections(env_vars.db_max_connections)
            .min_connections(env_vars.db_min_connections)
            .acquire_timeout(Duration::from_secs(env_vars.db_acquire_timeout_secs))
            .idle_timeout(Some(Duration::from_secs(env_vars.db_idle_timeout_secs)))
            .max_lifetime(Some(Duration::from_secs(env_vars.db_max_lifetime_secs)))
            .connect(&env_vars.database_url)
            .await
            .map_err(|err| {
                tracing::error!("Failed to connect to database at {}: {}", masked, err);
                err
            })?;

        // Run versioned, tracked sequential migrations
        migrations::run_migrations(&conn_pool).await?;

        Ok(Self {
            connection: conn_pool,
        })
    }

    /// Creates a database handle wrapping an existing PgPool without running migrations.
    pub fn from_pool(pool: PgPool) -> Self {
        Self {
            connection: pool,
        }
    }

    /// Creates a database connection from a connection string and runs versioned migrations.
    pub async fn from_url(database_url: &str) -> Result<Self, sqlx::Error> {
        let masked = crate::env::mask_database_url(database_url);
        tracing::info!("Connecting to PostgreSQL database at {}", masked);

        let conn_pool = PgPoolOptions::new()
            .max_connections(5)
            .min_connections(1)
            .acquire_timeout(Duration::from_secs(15))
            .idle_timeout(Some(Duration::from_secs(300)))
            .max_lifetime(Some(Duration::from_secs(1800)))
            .connect(database_url)
            .await
            .map_err(|err| {
                tracing::error!("Failed to connect to database at {}: {}", masked, err);
                err
            })?;

        // Run versioned, tracked sequential migrations
        migrations::run_migrations(&conn_pool).await?;

        Ok(Self {
            connection: conn_pool,
        })
    }

    /// Returns a reference to the underlying connection pool.
    pub fn pool(&self) -> &PgPool {
        &self.connection
    }

    /// Fetches the list of all unapproved papers
    pub async fn get_unapproved_papers(&self) -> Result<Vec<qp::AdminDashboardQP>, sqlx::Error> {
        let query_sql = queries::get_all_unapproved_query();
        let papers: Vec<qp::AdminDashboardQP> = sqlx::query_as(&query_sql)
            .fetch_all(&self.connection)
            .await?;

        Ok(papers)
    }

    /// Returns the number of unapproved papers
    pub async fn get_unapproved_papers_count(&self) -> Result<i64, sqlx::Error> {
        let count: (i64,) = sqlx::query_as(queries::GET_UNAPPROVED_COUNT)
            .fetch_one(&self.connection)
            .await?;

        Ok(count.0)
    }

    /// Searches for papers matching query string and CBIT domain filters (regulation, branch, semester, exam, academic year)
    /// using fully parameterized SQL queries.
    pub async fn search_papers(
        &self,
        query: &str,
        params: &queries::SearchQueryParams,
    ) -> Result<Vec<qp::BaseQP>, sqlx::Error> {
        let (query_sql, binds) = queries::build_parameterized_search_query(params);
        let mut db_query = sqlx::query_as::<sqlx::Postgres, qp::BaseQP>(&query_sql).bind(query);

        for val in binds {
            match val {
                queries::SearchBindValue::String(s) => {
                    db_query = db_query.bind(s);
                }
                queries::SearchBindValue::Int(i) => {
                    db_query = db_query.bind(i);
                }
            }
        }

        let papers: Vec<qp::BaseQP> = db_query.fetch_all(&self.connection).await?;

        Ok(papers)
    }

    pub async fn get_paper_by_id(&self, id: i32) -> Result<qp::AdminDashboardQP, sqlx::Error> {
        let query_sql = queries::get_get_paper_by_id_query();
        let query = sqlx::query_as(&query_sql).bind(id);

        let paper: qp::AdminDashboardQP = query.fetch_one(&self.connection).await?;

        Ok(paper)
    }

    /// Edit's a paper's details.
    ///
    /// - Sets the `approved_by` field to the username if approved.
    /// - Sets the `filelink` to:
    ///     - For library papers, remains unchanged
    ///     - For uploaded papers, approved papers are moved to the approved directory and renamed `id_coursecode_coursename_regulation_year_semester_exam.pdf` and unapproved papers are moved to the unapproved directory and named `id.pdf`
    /// - Deletes `replace` papers from the database.
    ///
    /// Returns the database transaction, the old filelink and the new paper details ([`crate::qp::AdminDashboardQP`])
    pub async fn edit_paper(
        &self,
        edit_req: EditReq,
        username: &str,
        env_vars: &EnvVars,
    ) -> Result<(Transaction<'_, Postgres>, String, AdminDashboardQP), color_eyre::eyre::Error>
    {
        let EditReq {
            id,
            course_code,
            course_name,
            branch,
            regulation,
            year,
            academic_year,
            semester,
            exam,
            approve_status,
            note,
            session,
            exam_set,
            variant,
            replace,
        } = edit_req;

        let current_details = self.get_paper_by_id(id).await?;

        // Construct the final values to be inserted into the db
        let course_code = course_code.unwrap_or(current_details.qp.course_code);
        let course_name = course_name.unwrap_or(current_details.qp.course_name);
        let branch = qp::normalize_branches(&branch.unwrap_or(current_details.qp.branch));
        let regulation = {
            let reg = regulation.unwrap_or(current_details.qp.regulation);
            if !reg.is_empty() {
                if !qp::is_valid_regulation(&reg) {
                    return Err(eyre!("Invalid regulation: {}", reg));
                }
                qp::canonicalize_regulation(&reg)
            } else {
                reg
            }
        };
        let year = year.unwrap_or(current_details.qp.year);
        let academic_year = academic_year.unwrap_or(current_details.qp.academic_year);
        let session = session.unwrap_or(current_details.qp.session);
        let exam_set = exam_set.unwrap_or(current_details.qp.exam_set);
        let variant = variant.unwrap_or(current_details.qp.variant);
        let semester: String = String::from(
            &semester
                .map(|sem| Semester::try_from(sem.as_str()))
                .transpose()?
                .unwrap_or(current_details.qp.semester),
        );
        let exam: String = String::from(
            &exam
                .map(|exam| Exam::try_from(exam.as_str()))
                .transpose()?
                .unwrap_or(current_details.qp.exam),
        );
        let approve_status = approve_status.unwrap_or(current_details.approve_status);
        let note = note.unwrap_or(current_details.qp.note);

        // Subject catalogue resolution and validation for edit
        let subject_id = if let Ok(Some(cat_subject)) = self.get_subject_by_code_and_regulation(&course_code, &regulation).await {
            qp::validate_catalogue_subject(&cat_subject, &semester, &branch)
                .map_err(|err| eyre!("{}", err))?;
            Some(cat_subject.id)
        } else {
            None
        };

        // Set the new filelink
        let old_filelink = current_details.qp.filelink;

        let new_filelink = if current_details.qp.from_library
            || crate::storage::is_supabase_object_key(&old_filelink)
        {
            old_filelink.clone()
        } else if approve_status {
            env_vars.paths.get_slug(
                &format!(
                    "{}.pdf",
                    Paths::sanitize_path(&format!(
                        "{}_{}_{}_{}_{}_{}_{}",
                        id, course_code, course_name, regulation, year, semester, exam
                    ))
                ),
                PaperCategory::Approved,
            )
        } else {
            env_vars
                .paths
                .get_slug(&format!("{}.pdf", id), PaperCategory::Unapproved)
        };

        let mut tx = self.connection.begin().await?;

        let query_sql = queries::get_edit_paper_query(approve_status);
        let query = sqlx::query_as(&query_sql)
            .bind(id)
            .bind(&course_code)
            .bind(&course_name)
            .bind(&branch)
            .bind(&regulation)
            .bind(year)
            .bind(&academic_year)
            .bind(&semester)
            .bind(&exam)
            .bind(&note)
            .bind(approve_status)
            .bind(&new_filelink)
            .bind(&session)
            .bind(&exam_set)
            .bind(&variant)
            .bind(subject_id);

        let query = if approve_status {
            query.bind(username)
        } else {
            query
        };

        let new_qp: AdminDashboardQP = query.fetch_one(&mut *tx).await?;

        // Delete the replaced papers
        for replace_id in replace {
            let rows_affected = sqlx::query(queries::SOFT_DELETE_ANY_BY_ID)
                .bind(replace_id)
                .execute(&mut *tx)
                .await?
                .rows_affected();

            if rows_affected > 1 {
                tx.rollback().await?;
                return Err(eyre!(
                    "Error: {} (> 1) papers were deleted. Rolling back.",
                    rows_affected
                ));
            }
        }

        Ok((tx, old_filelink, new_qp))
    }

    /// Sets `is_deleted = true` and `approve_status = false` inside a transaction that the caller
    /// commits after external storage cleanup succeeds, or rolls back on failure.
    pub async fn soft_delete_tx(
        &self,
        id: i32,
    ) -> Result<Option<Transaction<'_, Postgres>>, color_eyre::eyre::Error> {
        let mut tx = self.connection.begin().await?;

        let rows_affected = sqlx::query(queries::SOFT_DELETE_ANY_BY_ID)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();

        if rows_affected > 1 {
            tx.rollback().await?;
            return Err(eyre!(
                "Error: {} (> 1) papers were soft deleted. Rolling back.",
                rows_affected
            ));
        }
        if rows_affected == 0 {
            tx.rollback().await?;
            return Ok(None);
        }

        Ok(Some(tx))
    }

    /// Sets the `is_deleted` field to true and `approve_status` to false. Only deletes uploaded papers.
    ///
    /// Returns a boolean that represents whether a db entry was affected or not. If more than one entry was affected, an error will be thrown and the transaction will be rolled back.
    pub async fn soft_delete(&self, id: i32) -> Result<bool, color_eyre::eyre::Error> {
        if let Some(tx) = self.soft_delete_tx(id).await? {
            tx.commit().await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Gets all soft-deleted papers from the database
    pub async fn get_soft_deleted_papers(&self) -> Result<Vec<AdminDashboardQP>, sqlx::Error> {
        let query_sql = queries::get_get_soft_deleted_papers_query();
        let papers: Vec<AdminDashboardQP> = sqlx::query_as(&query_sql)
            .fetch_all(&self.connection)
            .await?;

        Ok(papers)
    }

    /// Permanently deletes a paper from the database
    pub async fn hard_delete(
        &self,
        id: i32,
    ) -> Result<Transaction<'_, Postgres>, color_eyre::eyre::Error> {
        let mut tx = self.connection.begin().await?;
        let rows_affected = sqlx::query(queries::HARD_DELETE_BY_ID)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if rows_affected > 1 {
            tx.rollback().await?;
            return Err(eyre!(
                "Error: {} (> 1) papers were deleted. Rolling back.",
                rows_affected
            ));
        } else if rows_affected < 1 {
            tx.rollback().await?;
            return Err(eyre!("Error: No papers were deleted."));
        }
        Ok(tx)
    }

    /// Returns all papers that match one or more of the specified properties exactly.
    /// In CBIT, matching is regulation- and branch-aware to prevent conflating syllabi across regulations or departments.
    pub async fn get_similar_papers(
        &self,
        course_code: &str,
        regulation: Option<&String>,
        branch: Option<&String>,
        year: Option<i32>,
        semester: Option<&String>,
        exam: Option<&String>,
    ) -> Result<Vec<AdminDashboardQP>, sqlx::Error> {
        let query_sql = queries::get_similar_papers_query(
            regulation.is_some(),
            branch.is_some(),
            year.is_some(),
            semester.is_some(),
            exam.is_some(),
        );
        let mut query = sqlx::query_as(&query_sql).bind(course_code);

        if let Some(r) = regulation {
            query = query.bind(r);
        }
        if let Some(b) = branch {
            query = query.bind(b);
        }
        if let Some(y) = year {
            query = query.bind(y);
        }
        if let Some(s) = semester {
            query = query.bind(s);
        }
        if let Some(e) = exam {
            query = query.bind(e);
        }

        let papers: Vec<qp::AdminDashboardQP> = query.fetch_all(&self.connection).await?;

        Ok(papers)
    }

    /// Looks up a question paper by its exact SHA-256 file hash.
    pub async fn get_paper_by_hash(
        &self,
        hash: &str,
    ) -> Result<Option<AdminDashboardQP>, sqlx::Error> {
        if hash.is_empty() {
            return Ok(None);
        }
        let query_sql = queries::get_paper_by_hash_query();
        sqlx::query_as(&query_sql)
            .bind(hash)
            .fetch_optional(&self.connection)
            .await
    }

    /// Inserts a new uploaded question paper into the database. Uses a placeholder for the filelink which should be replaced once the id is known using the [crate::db::Database::update_filelink] function.
    ///
    /// Returns a tuple with the transaction and the id of the inserted paper.
    pub async fn insert_new_uploaded_qp<'c>(
        &self,
        file_details: FileDetails,
    ) -> Result<(Transaction<'c, Postgres>, i32), color_eyre::eyre::Error> {
        let mut tx = self.connection.begin().await?;

        let FileDetails {
            course_code,
            course_name,
            branch,
            regulation,
            year,
            academic_year,
            exam,
            semester,
            note,
            file_hash,
            session,
            exam_set,
            variant,
            subject_id,
            ..
        } = file_details;

        let normalized_branch = qp::normalize_branches(&branch);

        let query = sqlx::query_as(queries::INSERT_NEW_QP)
            .bind(course_code)
            .bind(course_name)
            .bind(normalized_branch)
            .bind(regulation)
            .bind(year)
            .bind(academic_year)
            .bind(exam)
            .bind(semester)
            .bind(note)
            .bind("placeholder_filelink")
            .bind(false)
            .bind(file_hash)
            .bind(session)
            .bind(exam_set)
            .bind(variant)
            .bind(subject_id);

        let Breh { id } = query.fetch_one(&mut *tx).await?;

        Ok((tx, id))
    }

    /// Inserts a new library question paper into the database. Uses a placeholder for the filelink which should be replaced once the id is known using the [crate::db::Database::update_filelink] function.
    ///
    /// Returns a tuple with the transaction and the id of the inserted paper.
    pub async fn insert_new_library_qp<'c>(
        &self,
        paper: &LibraryQP,
    ) -> Result<(Transaction<'c, Postgres>, i32), color_eyre::eyre::Error> {
        let mut tx = self.connection.begin().await?;

        let LibraryQP {
            course_code,
            course_name,
            branch,
            regulation,
            year,
            academic_year,
            exam,
            semester,
            approve_status,
            file_hash,
            session,
            exam_set,
            variant,
            subject_id,
            ..
        } = paper;

        let normalized_branch = qp::normalize_branches(branch);

        let query = sqlx::query_as(queries::INSERT_NEW_LIBRARY_QP)
            .bind(course_code)
            .bind(course_name)
            .bind(normalized_branch)
            .bind(regulation)
            .bind(year)
            .bind(academic_year)
            .bind(exam)
            .bind(semester)
            .bind("")
            .bind("placeholder_filelink")
            .bind(approve_status)
            .bind(file_hash)
            .bind(session)
            .bind(exam_set)
            .bind(variant)
            .bind(subject_id);

        let Breh { id } = query.fetch_one(&mut *tx).await?;

        Ok((tx, id))
    }

    /// Returns the number of database rows referencing a given `filelink`.
    pub async fn count_papers_by_filelink(&self, filelink: &str) -> Result<i64, sqlx::Error> {
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM iqps WHERE filelink = $1")
            .bind(filelink)
            .fetch_one(&self.connection)
            .await?;
        Ok(count.0)
    }

    /// Returns the number of non-deleted (`is_deleted = false`) database rows referencing `filelink`,
    /// excluding `exclude_id`. Used during Admin queue deletion to preserve shared objects.
    pub async fn count_active_papers_by_filelink_excluding_id(
        &self,
        filelink: &str,
        exclude_id: i32,
    ) -> Result<i64, sqlx::Error> {
        let count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM iqps WHERE filelink = $1 AND is_deleted = false AND id != $2",
        )
        .bind(filelink)
        .bind(exclude_id)
        .fetch_one(&self.connection)
        .await?;
        Ok(count.0)
    }

    /// Returns the number of database rows (active or trashed) referencing `filelink`, excluding `exclude_id`.
    /// Used during hard deletion to preserve shared objects.
    pub async fn count_papers_by_filelink_excluding_id(
        &self,
        filelink: &str,
        exclude_id: i32,
    ) -> Result<i64, sqlx::Error> {
        let count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM iqps WHERE filelink = $1 AND id != $2")
                .bind(filelink)
                .bind(exclude_id)
                .fetch_one(&self.connection)
                .await?;
        Ok(count.0)
    }

    /// Returns all distinct non-empty `filelink` values for active (`is_deleted = false`) papers.
    pub async fn get_active_filelinks(&self) -> Result<Vec<String>, sqlx::Error> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT filelink FROM iqps WHERE is_deleted = false AND filelink != ''",
        )
        .fetch_all(&self.connection)
        .await?;
        Ok(rows.into_iter().map(|r| r.0).collect())
    }

    /// Updates filelink for an uploaded question paper uploaded using the [crate::db::Database::insert_new_uploaded_qp] or [crate::db::Database::insert_new_library_qp] function. Takes the same transaction that the previous function used.
    pub async fn update_filelink(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: i32,
        file_link: &str,
    ) -> Result<(), color_eyre::eyre::Error> {
        let query = sqlx::query(queries::UPDATE_FILELINK)
            .bind(id)
            .bind(file_link);

        query.execute(&mut **tx).await?;

        Ok(())
    }
    
    /// Get total number of approved papers
    pub async fn get_approved_count(&self) -> Result<i64, color_eyre::eyre::Error> {
        let query = sqlx::query(queries::GET_APPROVED_COUNT);
        let count = query.fetch_one(&self.connection).await?;
        Ok(count.get(0))
    }

    /// Get total number of courses
    pub async fn get_total_courses_count(&self) -> Result<i64, color_eyre::eyre::Error> {
        let query = sqlx::query(queries::GET_TOTAL_COURSES_COUNT);
        let count = query.fetch_one(&self.connection).await?;
        Ok(count.get(0))
    }

    /// Looks up a verified subject from the CBIT catalogue by course code and regulation.
    pub async fn get_subject_by_code_and_regulation(
        &self,
        course_code: &str,
        regulation: &str,
    ) -> Result<Option<qp::SubjectWithBranches>, sqlx::Error> {
        let row = sqlx::query(queries::GET_SUBJECT_BY_CODE_AND_REG)
            .bind(course_code.trim())
            .bind(regulation.trim())
            .fetch_optional(&self.connection)
            .await?;

        if let Some(r) = row {
            let id: i32 = r.get("id");
            let c_code: String = r.get("course_code");
            let c_name: String = r.get("course_name");
            let reg: String = r.get("regulation");
            let sem: String = r.get("semester");
            let is_open_elective: bool = r.get("is_open_elective");
            let is_institution_wide: bool = r.get("is_institution_wide");
            let branches_str: String = r.get("branches");
            let branches = qp::parse_branches(&branches_str);

            Ok(Some(qp::SubjectWithBranches {
                id,
                course_code: c_code,
                course_name: c_name,
                regulation: reg,
                semester: sem,
                is_open_elective,
                is_institution_wide,
                branches,
            }))
        } else {
            Ok(None)
        }
    }

    /// Returns all distinct regulations present on active approved question papers in the database.
    pub async fn get_distinct_regulations(&self) -> Result<Vec<String>, sqlx::Error> {
        let rows = sqlx::query("SELECT DISTINCT TRIM(regulation) AS regulation FROM iqps WHERE is_deleted = false AND approve_status = true AND TRIM(regulation) != '' AND regulation IS NOT NULL ORDER BY regulation ASC")
            .fetch_all(&self.connection)
            .await?;
        Ok(rows.iter().map(|r| r.get::<String, _>("regulation")).collect())
    }
}
