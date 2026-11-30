//! CLI tool for importing official CBIT curriculum catalogues into PostgreSQL.

use clap::Parser;
use color_eyre::eyre::Result;
use iqps_backend::{catalogue, db};
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "import-catalogue",
    about = "Imports official CBIT curriculum catalogue data (CSV or JSON) into PostgreSQL.",
    version,
    author
)]
struct Args {
    /// Path to the curriculum catalogue file (.csv or .json)
    #[arg(short, long)]
    file: PathBuf,

    /// PostgreSQL connection URL (defaults to DATABASE_URL or DB_* environment variables)
    #[arg(long, env = "DATABASE_URL")]
    database_url: Option<String>,

    /// Perform validation and conflict detection without writing changes to the database
    #[arg(long, default_value_t = false)]
    dry_run: bool,

    /// Allow updating existing catalogue entries (synchronizes metadata and branch mappings)
    #[arg(long, default_value_t = false)]
    update: bool,

    /// Optional path to custom programmes JSON configuration
    #[arg(long)]
    programmes_file: Option<PathBuf>,

    /// Optional path to custom regulations JSON configuration
    #[arg(long)]
    regulations_file: Option<PathBuf>,

    /// Skip interactive confirmation prompt
    #[arg(short = 'y', long, default_value_t = false)]
    yes: bool,
}

fn resolve_database_url(cli_url: Option<String>) -> String {
    if let Some(url) = cli_url {
        if !url.trim().is_empty() {
            return url;
        }
    }
    if let Ok(url) = std::env::var("DATABASE_URL") {
        if !url.trim().is_empty() {
            return url;
        }
    }
    let host = std::env::var("DB_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("DB_PORT").unwrap_or_else(|_| "5432".into());
    let user = std::env::var("DB_USER").unwrap_or_else(|_| "postgres".into());
    let pass = std::env::var("DB_PASSWORD").unwrap_or_default();
    let name = std::env::var("DB_NAME").unwrap_or_else(|_| "postgres".into());

    if pass.is_empty() {
        format!("postgres://{}@{}:{}/{}", user, host, port, name)
    } else {
        format!("postgres://{}:{}@{}:{}/{}", user, pass, host, port, name)
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    if dotenvy::dotenv().is_ok() {
        println!("Loaded an existing .env file.");
    }

    let args = Args::parse();

    if let Some(ref p_path) = args.programmes_file {
        println!("Loading custom programmes configuration from: {}", p_path.display());
        let reg = catalogue::BranchRegistry::from_file(p_path)?;
        iqps_backend::registry::set_branch_registry(reg);
    }
    if let Some(ref r_path) = args.regulations_file {
        println!("Loading custom regulations configuration from: {}", r_path.display());
        let reg = catalogue::RegulationRegistry::from_file(r_path)?;
        iqps_backend::registry::set_regulation_registry(reg);
    }

    if !args.file.exists() {
        eprintln!("Error: file '{}' not found.", args.file.display());
        std::process::exit(1);
    }

    println!("============================================================");
    println!("CBIT Curriculum Catalogue Ingestion Pipeline");
    println!("============================================================");
    println!("Source file: {}", args.file.display());
    println!("Mode: {}", if args.dry_run { "DRY RUN (Simulate only, no DB writes)" } else { "LIVE INGESTION" });
    println!("Update existing: {}", if args.update { "YES (--update enabled)" } else { "NO (Skip existing)" });
    println!("------------------------------------------------------------");

    // 1. Parse File
    print!("Parsing catalogue file... ");
    io::stdout().flush().unwrap();
    let raw_records = match catalogue::parse_catalogue_file(&args.file) {
        Ok(r) => {
            println!("OK ({} raw records found)", r.len());
            r
        }
        Err(e) => {
            println!("FAILED");
            eprintln!("\nParse Error: {}", e);
            std::process::exit(1);
        }
    };

    if raw_records.is_empty() {
        eprintln!("Error: Catalogue file contains zero subject records.");
        std::process::exit(1);
    }

    // 2. Validate Records
    print!("Validating records against CBIT domain rules... ");
    io::stdout().flush().unwrap();
    let (valid_records, validation_errors) = catalogue::validate_catalogue_batch(&raw_records);

    if !validation_errors.is_empty() {
        println!("FAILED ({} errors detected)", validation_errors.len());
        println!("\nRow-by-Row Validation Errors:");
        for (row_num, err) in &validation_errors {
            eprintln!("  [Row {:3}] {}", row_num, err);
        }
        eprintln!("\nIngestion aborted. Fix the above validation errors in the source file before importing.");
        std::process::exit(1);
    }

    println!("OK (All {} records valid)", valid_records.len());

    // 3. Confirmation prompt if not dry-run
    if !args.dry_run && !args.yes {
        print!("\nReady to ingest {} subjects into the database. Continue? [y/N]: ", valid_records.len());
        io::stdout().flush().unwrap();
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        match input.trim().to_lowercase().as_str() {
            "y" | "yes" => {}
            _ => {
                println!("Ingestion cancelled by user.");
                return Ok(());
            }
        }
    }

    // 4. Connect to database and ensure migrations
    let db_url = resolve_database_url(args.database_url);
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await?;

    db::migrations::run_migrations(&pool).await?;

    // 5. Execute import
    let report = catalogue::import_catalogue_records(
        &pool,
        &valid_records,
        args.dry_run,
        args.update,
    )
    .await?;

    // 6. Display Summary Report
    println!("\n============================================================");
    println!("Catalogue Ingestion Summary Report");
    println!("============================================================");
    println!("Total input records:     {}", report.total_input_records);
    println!("Valid records:           {}", report.valid_records_count);
    println!("New subjects inserted:   {}", report.inserted_subjects.len());
    println!("Subjects updated:        {}", report.updated_subjects.len());
    println!("Existing skipped:        {}", report.skipped_existing.len());
    println!("Status:                  {}", if report.committed { "COMMITTED TO DATABASE" } else { "TRANSACTION ROLLED BACK (DRY RUN)" });
    println!("============================================================");

    if !report.inserted_subjects.is_empty() {
        println!("\nNewly Inserted Subjects:");
        for s in &report.inserted_subjects {
            println!("  [+] {}", s);
        }
    }

    if !report.updated_subjects.is_empty() {
        println!("\nUpdated Subjects:");
        for s in &report.updated_subjects {
            println!("  [~] {}", s);
        }
    }

    if !report.skipped_existing.is_empty() {
        println!("\nSkipped Existing Subjects (No changes made):");
        for s in &report.skipped_existing {
            println!("  [!] {}", s);
        }
    }

    Ok(())
}
