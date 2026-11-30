//! Versioned, tracked database migrations for CBIT IQPS.

use sqlx::{PgPool, Row};
use tracing::{error, info};

/// A single versioned database migration.
pub struct Migration {
    pub version: i32,
    pub name: &'static str,
    pub sql: &'static str,
}

/// The sequential list of migrations for the CBIT IQPS database.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "001_cbit_base_schema_and_columns",
        sql: "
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
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS branch TEXT NOT NULL DEFAULT '';
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS regulation TEXT NOT NULL DEFAULT '';
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS academic_year TEXT NOT NULL DEFAULT '';
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS fts_course_details tsvector GENERATED ALWAYS AS (to_tsvector('english', course_code || ' ' || course_name || ' ' || regulation || ' ' || branch)) stored;
            CREATE INDEX IF NOT EXISTS idx_iqps_regulation ON iqps (regulation);
            CREATE INDEX IF NOT EXISTS idx_iqps_branch ON iqps (branch);
            CREATE INDEX IF NOT EXISTS idx_iqps_semester ON iqps (semester);
            CREATE INDEX IF NOT EXISTS idx_iqps_exam ON iqps (exam);
            CREATE EXTENSION IF NOT EXISTS pg_trgm;
            CREATE INDEX IF NOT EXISTS idx_course_name_trgm ON iqps USING gin (course_name gin_trgm_ops);
            CREATE INDEX IF NOT EXISTS iqps_fts ON iqps USING gin (fts_course_details);
        ",
    },
    Migration {
        version: 2,
        name: "002_cbit_academic_identity_indexes",
        sql: "
            CREATE INDEX IF NOT EXISTS idx_iqps_academic_identity ON iqps (course_code, regulation, branch, semester, exam, year);
        ",
    },
    Migration {
        version: 3,
        name: "003_cbit_file_hash_variants_and_subjects_catalogue",
        sql: "
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS file_hash TEXT NOT NULL DEFAULT '';
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS session TEXT NOT NULL DEFAULT '';
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS exam_set TEXT NOT NULL DEFAULT '';
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS variant TEXT NOT NULL DEFAULT '';
            CREATE INDEX IF NOT EXISTS idx_iqps_file_hash ON iqps (file_hash) WHERE file_hash != '';
            CREATE INDEX IF NOT EXISTS idx_iqps_variants ON iqps (session, exam_set, variant);
            CREATE TABLE IF NOT EXISTS subjects (
                id integer primary key GENERATED ALWAYS AS identity,
                course_code TEXT NOT NULL,
                course_name TEXT NOT NULL,
                regulation TEXT NOT NULL,
                semester VARCHAR NOT NULL DEFAULT '',
                is_open_elective BOOLEAN DEFAULT FALSE,
                created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
                UNIQUE (course_code, regulation)
            );
            CREATE TABLE IF NOT EXISTS subject_branches (
                subject_id INTEGER NOT NULL REFERENCES subjects(id) ON DELETE CASCADE,
                branch TEXT NOT NULL,
                PRIMARY KEY (subject_id, branch)
            );
            CREATE INDEX IF NOT EXISTS idx_subject_branches_branch ON subject_branches (branch);
        ",
    },
    Migration {
        version: 4,
        name: "004_cbit_subject_id_foreign_key",
        sql: "
            ALTER TABLE iqps ADD COLUMN IF NOT EXISTS subject_id INTEGER REFERENCES subjects(id) ON DELETE SET NULL;
            CREATE INDEX IF NOT EXISTS idx_iqps_subject_id ON iqps (subject_id);
        ",
    },
    Migration {
        version: 5,
        name: "005_cbit_subjects_institution_wide",
        sql: "
            ALTER TABLE subjects ADD COLUMN IF NOT EXISTS is_institution_wide BOOLEAN NOT NULL DEFAULT FALSE;
        ",
    },
];

/// Table creation SQL for tracking applied migrations.
pub const CREATE_MIGRATIONS_TABLE: &str = "
    CREATE TABLE IF NOT EXISTS _schema_migrations (
        version INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        applied_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP NOT NULL
    );
";

/// Runs all pending sequential migrations against the PostgreSQL connection pool.
///
/// Ensures migrations are:
/// - Version-tracked in `_schema_migrations`
/// - Sequential and idempotent
/// - Safe to re-run on existing databases
/// - Executed within atomic transactions
pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::Error> {
    // 1. Ensure the migrations tracking table exists
    sqlx::query(CREATE_MIGRATIONS_TABLE).execute(pool).await?;

    // 2. Fetch already applied versions
    let applied_rows = sqlx::query("SELECT version FROM _schema_migrations")
        .fetch_all(pool)
        .await?;
    let applied_versions: std::collections::HashSet<i32> = applied_rows
        .into_iter()
        .map(|row| row.get::<i32, _>("version"))
        .collect();

    // 3. Apply any pending migrations in sequential order
    for migration in MIGRATIONS {
        if !applied_versions.contains(&migration.version) {
            info!(
                "Applying database migration {}: {}",
                migration.version, migration.name
            );

            let mut tx = pool.begin().await?;

            for stmt in migration.sql.split(';') {
                let trimmed = stmt.trim();
                if !trimmed.is_empty() {
                    if let Err(e) = sqlx::query(trimmed).execute(&mut *tx).await {
                        error!(
                            "Failed executing migration {}: {} - Error: {} on statement: {}",
                            migration.version, migration.name, e, trimmed
                        );
                        let _ = tx.rollback().await;
                        return Err(e);
                    }
                }
            }

            sqlx::query("INSERT INTO _schema_migrations (version, name) VALUES ($1, $2)")
                .bind(migration.version)
                .bind(migration.name)
                .execute(&mut *tx)
                .await?;

            tx.commit().await?;

            info!(
                "Successfully applied migration {}: {}",
                migration.version, migration.name
            );
        }
    }

    Ok(())
}
