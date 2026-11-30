//! CLI tool for safely backfilling legacy question papers with verified catalogue `subject_id`s.

use clap::Parser;
use color_eyre::eyre::Result;
use iqps_backend::{catalogue, db};
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "backfill-subjects",
    about = "Backfills legacy question papers with verified catalogue subject_id references.",
    version,
    author
)]
struct Args {
    /// PostgreSQL connection URL (defaults to DATABASE_URL or DB_* environment variables)
    #[arg(long, env = "DATABASE_URL")]
    database_url: Option<String>,

    /// Perform matching and validation without applying database updates
    #[arg(long, default_value_t = false)]
    dry_run: bool,

    /// Filter to only backfill question papers for a specific regulation (e.g. R22, R20, R18)
    #[arg(short, long)]
    regulation: Option<String>,

    /// Scan all non-deleted papers, preserving already-linked records
    #[arg(long, default_value_t = false)]
    include_all: bool,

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

    println!("============================================================");
    println!("CBIT Question Paper Subject Linkage Backfill");
    println!("============================================================");
    println!("Mode: {}", if args.dry_run { "DRY RUN (Simulate only, no DB writes)" } else { "LIVE BACKFILL" });
    println!("Scope: {}", if args.include_all { "ALL PAPERS (Preserving existing links)" } else { "UNLINKED PAPERS ONLY" });
    if let Some(ref reg) = args.regulation {
        println!("Regulation filter: {}", reg);
    } else {
        println!("Regulation filter: ALL REGULATIONS");
    }
    println!("------------------------------------------------------------");

    let db_url = resolve_database_url(args.database_url);
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await?;

    db::migrations::run_migrations(&pool).await?;

    if !args.dry_run && !args.yes {
        print!("Ready to execute subject backfill. Continue? [y/N]: ");
        io::stdout().flush().unwrap();
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        match input.trim().to_lowercase().as_str() {
            "y" | "yes" => {}
            _ => {
                println!("Backfill cancelled by user.");
                return Ok(());
            }
        }
    }

    let report = catalogue::backfill_legacy_papers(
        &pool,
        args.regulation.as_deref(),
        args.dry_run,
        args.include_all,
    )
    .await?;

    println!("\n============================================================");
    println!("Subject Backfill Summary Report");
    println!("============================================================");
    println!("Total papers scanned:          {}", report.total_scanned);
    println!("Successfully linked papers:    {}", report.linked_count);
    println!("Already linked (preserved):    {}", report.already_linked_count);
    println!("Skipped papers (uncatalogued): {}", report.skipped_count);
    println!("Ambiguous papers (unresolved): {}", report.ambiguous_count);
    println!("Conflicting papers (mismatch): {}", report.conflicting_count);
    println!("Status:                        {}", if report.committed { "COMMITTED TO DATABASE" } else { "TRANSACTION ROLLED BACK (DRY RUN)" });
    println!("============================================================");

    for res in &report.results {
        match res {
            catalogue::BackfillPaperResult::Linked { paper_id, course_code, regulation, semester, branch, subject_id } => {
                println!("  [+] Paper #{:4}: {} ({}) Sem {} Branch '{}' -> Linked to Subject #{}", paper_id, course_code, regulation, semester, branch, subject_id);
            }
            catalogue::BackfillPaperResult::AlreadyLinked { paper_id, course_code, regulation, subject_id } => {
                println!("  [=] Paper #{:4}: {} ({}) -> Already linked to Subject #{} (preserved)", paper_id, course_code, regulation, subject_id);
            }
            catalogue::BackfillPaperResult::Ambiguous { paper_id, course_code, regulation, reason, candidate_subject_ids } => {
                println!("  [?] Paper #{:4}: {} ({}) -> AMBIGUOUS: {} (candidates: {:?})", paper_id, course_code, regulation, reason, candidate_subject_ids);
            }
            catalogue::BackfillPaperResult::Conflicting { paper_id, course_code, regulation, reason } => {
                println!("  [!] Paper #{:4}: {} ({}) -> CONFLICT: {}", paper_id, course_code, regulation, reason);
            }
            catalogue::BackfillPaperResult::Skipped { paper_id, course_code, regulation, reason } => {
                println!("  [-] Paper #{:4}: {} ({}) -> SKIPPED: {}", paper_id, course_code, regulation, reason);
            }
        }
    }

    Ok(())
}
