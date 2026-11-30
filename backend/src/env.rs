//! ### Environment Variables
//!
//!  Each field in the struct `EnvVars` corresponds to an environment variable. The environment variable name will be in all capitals.

use std::path::PathBuf;

use hmac::{digest::InvalidLength, Hmac, Mac};
use sha2::Sha256;

use crate::pathutils::Paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    Development,
    Staging,
    Production,
}

impl std::fmt::Display for AppEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppEnv::Development => write!(f, "development"),
            AppEnv::Staging => write!(f, "staging"),
            AppEnv::Production => write!(f, "production"),
        }
    }
}

/// Helper to sanitize and mask sensitive database credentials (passwords) for safe logging and error reporting.
pub fn mask_database_url(raw_url: &str) -> String {
    if let Ok(mut parsed) = url::Url::parse(raw_url) {
        if parsed.password().is_some() {
            let _ = parsed.set_password(Some("*****"));
        }
        parsed.to_string()
    } else {
        "postgres://[redacted]".to_string()
    }
}

pub struct EnvVars {
    // Environment
    /// Application environment (development, staging, production)
    pub app_env: AppEnv,

    // Database
    /// Full PostgreSQL connection string (e.g. postgres://user:password@host:5432/database?sslmode=require)
    pub database_url: String,
    /// Database name
    pub db_name: String,
    /// Database hostname
    pub db_host: String,
    /// Database port
    pub db_port: String,
    /// Database username
    pub db_user: String,
    /// Database password
    pub db_password: String,
    /// Max connections in connection pool
    pub db_max_connections: u32,
    /// Min connections in connection pool
    pub db_min_connections: u32,
    /// Connection acquire timeout in seconds
    pub db_acquire_timeout_secs: u64,
    /// Idle connection timeout in seconds
    pub db_idle_timeout_secs: u64,
    /// Max connection lifetime in seconds
    pub db_max_lifetime_secs: u64,

    // Auth
    /// GitHub app client id (public token)
    pub gh_client_id: String,
    /// GitHub app client secret
    pub gh_client_secret: String,
    /// JWT encryption secret (make it a long, randomized string)
    jwt_secret: String,
    /// Github organization name
    pub gh_org_name: String,
    /// Github organization team slug (this team has access to admin dashboard)
    pub gh_org_team_slug: String,
    /// The usernames of the admins (additional to org team members, comma separated)
    pub gh_admin_usernames: String,
    /// URL of Slack webhook for sending notifications
    pub slack_webhook_url: String,

    // Other configs
    /// Maximum number of papers that can be uploaded at a time
    pub max_upload_limit: usize,
    /// Location where logs are stored
    pub log_location: PathBuf,

    // Paths
    /// The URL of the static files server (odin's vault)
    static_files_url: String,
    /// The path where static files are served from
    static_file_storage_location: PathBuf,
    /// The path where uploaded papers are stored temporarily, relative to the `static_file_storage_location`
    uploaded_qps_path: PathBuf,
    /// The path where library papers (scrapped) are stored, relative to the `static_file_storage_location`
    library_qps_path: PathBuf,

    // Server
    /// The port the server listens on
    pub server_port: i32,

    // CORS
    /// List of origins allowed (as a list of values separated by commas `origin1, origin2`)
    pub cors_allowed_origins: String,

    // Vision OCR configuration
    /// Configuration for multi-provider vision AI metadata extraction
    pub vision: crate::vision::VisionSystemConfig,

    /// All paths must be handled using this
    pub paths: Paths,
}

impl EnvVars {
    /// Parses the environment variables into the struct
    pub fn parse() -> Result<Self, Box<dyn std::error::Error>> {
        let app_env_str = std::env::var("APP_ENV")
            .or_else(|_| std::env::var("ENVIRONMENT"))
            .unwrap_or_else(|_| "development".to_string())
            .trim()
            .to_lowercase();

        let app_env = match app_env_str.as_str() {
            "production" | "prod" => AppEnv::Production,
            "staging" | "stage" => AppEnv::Staging,
            _ => AppEnv::Development,
        };

        let raw_database_url = std::env::var("DATABASE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let (database_url, db_name, db_host, db_port, db_user, db_password) =
            if let Some(url) = raw_database_url {
                let parsed = url::Url::parse(&url);
                let (user, pass, host, port, name) = if let Ok(ref p) = parsed {
                    (
                        p.username().to_string(),
                        p.password().unwrap_or_default().to_string(),
                        p.host_str().unwrap_or("127.0.0.1").to_string(),
                        p.port().map(|v| v.to_string()).unwrap_or_else(|| "5432".to_string()),
                        p.path().trim_start_matches('/').to_string(),
                    )
                } else {
                    (
                        std::env::var("DB_USER").unwrap_or_default(),
                        std::env::var("DB_PASSWORD").unwrap_or_default(),
                        std::env::var("DB_HOST").unwrap_or_default(),
                        std::env::var("DB_PORT").unwrap_or_default(),
                        std::env::var("DB_NAME").unwrap_or_default(),
                    )
                };
                (url, name, host, port, user, pass)
            } else {
                if app_env == AppEnv::Production || app_env == AppEnv::Staging {
                    return Err(format!(
                        "DATABASE_URL must be explicitly configured in {} environment. Local database fallback is prohibited in non-development environments.",
                        app_env
                    ).into());
                }

                let db_name = std::env::var("DB_NAME").map_err(|_| {
                    "Missing database configuration: Please set DATABASE_URL (e.g. postgres://user:password@host:5432/database) or discrete parameters DB_NAME, DB_HOST, DB_PORT, DB_USER, DB_PASSWORD."
                })?;
                let db_host = std::env::var("DB_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
                let db_port = std::env::var("DB_PORT").unwrap_or_else(|_| "5432".to_string());
                let db_user = std::env::var("DB_USER").unwrap_or_else(|_| "postgres".to_string());
                let db_password = std::env::var("DB_PASSWORD").unwrap_or_default();

                let url = if db_password.is_empty() {
                    format!("postgres://{}@{}:{}/{}", db_user, db_host, db_port, db_name)
                } else {
                    format!("postgres://{}:{}@{}:{}/{}", db_user, db_password, db_host, db_port, db_name)
                };

                (url, db_name, db_host, db_port, db_user, db_password)
            };

        let db_max_connections: u32 = std::env::var("DB_MAX_CONNECTIONS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5);
        let db_min_connections: u32 = std::env::var("DB_MIN_CONNECTIONS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let db_acquire_timeout_secs: u64 = std::env::var("DB_ACQUIRE_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(15);
        let db_idle_timeout_secs: u64 = std::env::var("DB_IDLE_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300);
        let db_max_lifetime_secs: u64 = std::env::var("DB_MAX_LIFETIME_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1800);

        let gh_client_id = std::env::var("GH_CLIENT_ID")?;
        let jwt_secret = std::env::var("JWT_SECRET")?;
        let gh_client_secret = std::env::var("GH_CLIENT_SECRET")?;
        let gh_org_name = std::env::var("GH_ORG_NAME").unwrap_or_default();
        let gh_org_team_slug = std::env::var("GH_ORG_TEAM_SLUG").unwrap_or_default();
        let gh_admin_usernames = std::env::var("GH_ADMIN_USERNAMES").unwrap_or_default();
        let slack_webhook_url = std::env::var("SLACK_WEBHOOK_URL").unwrap_or_default();
        let max_upload_limit: usize = std::env::var("MAX_UPLOAD_LIMIT")
            .map(|s| s.parse())
            .unwrap_or(Ok(10))?;
        let log_location = std::env::var("LOG_LOCATION")
            .unwrap_or("./log/application.log".to_string())
            .into();
        let static_files_url =
            std::env::var("STATIC_FILES_URL").unwrap_or("https://static.metakgp.org".to_string());
        let static_file_storage_location = std::env::var("STATIC_FILE_STORAGE_LOCATION")
            .unwrap_or("/srv/static".to_string())
            .into();
        let uploaded_qps_path = std::env::var("UPLOADED_QPS_PATH")
            .unwrap_or("/iqps/uploaded".to_string())
            .into();
        let library_qps_path = std::env::var("LIBRARY_QPS_PATH")
            .unwrap_or("/peqp/qp".to_string())
            .into();
        let server_port: i32 = std::env::var("SERVER_PORT")
            .map(|s| s.parse())
            .unwrap_or(Ok(8080))?;
        let cors_allowed_origins = std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or("https://qp.metakgp.org,http://localhost:5173,http://127.0.0.1:5173".to_string());

        Ok(Self {
            app_env,
            database_url,
            db_name,
            db_host,
            db_port,
            db_user,
            db_password,
            db_max_connections,
            db_min_connections,
            db_acquire_timeout_secs,
            db_idle_timeout_secs,
            db_max_lifetime_secs,
            gh_client_id,
            jwt_secret,
            gh_client_secret,
            gh_org_name,
            gh_org_team_slug,
            gh_admin_usernames,
            slack_webhook_url,
            max_upload_limit,
            log_location,
            static_files_url,
            static_file_storage_location,
            uploaded_qps_path,
            library_qps_path,
            server_port,
            cors_allowed_origins,
            vision: crate::vision::VisionSystemConfig::from_env(),
            paths: Paths::default(),
        })
    }

    /// Processes the environment variables after reading.
    pub fn process(mut self) -> Result<Self, Box<dyn std::error::Error>> {
        self.paths = Paths::new(
            &self.static_files_url,
            &self.static_file_storage_location,
            &self.uploaded_qps_path,
            &self.library_qps_path,
        )?;
        self.log_location = std::path::absolute(self.log_location)?;

        Ok(self)
    }

    /// Returns the JWT signing key
    pub fn get_jwt_key(&self) -> Result<Hmac<Sha256>, InvalidLength> {
        Hmac::new_from_slice(self.jwt_secret.as_bytes())
    }

    /// Constructs test environment variables pointing to a given database port and temporary storage directory
    pub fn for_test(db_port: &str, storage_dir: &std::path::Path) -> Result<Self, Box<dyn std::error::Error>> {
        let uploaded_qps_path = PathBuf::from("uploaded");
        let library_qps_path = PathBuf::from("library");

        std::fs::create_dir_all(storage_dir.join(&uploaded_qps_path))?;
        std::fs::create_dir_all(storage_dir.join(&library_qps_path))?;
        std::fs::create_dir_all(storage_dir.join("logs"))?;

        let paths = Paths::new(
            "http://127.0.0.1:8080/static",
            storage_dir,
            &uploaded_qps_path,
            &library_qps_path,
        )?;

        let database_url = format!("postgres://postgres@127.0.0.1:{}/postgres", db_port);

        Ok(Self {
            app_env: AppEnv::Development,
            database_url,
            db_name: "postgres".to_string(),
            db_host: "127.0.0.1".to_string(),
            db_port: db_port.to_string(),
            db_user: "postgres".to_string(),
            db_password: "".to_string(),
            db_max_connections: 5,
            db_min_connections: 1,
            db_acquire_timeout_secs: 5,
            db_idle_timeout_secs: 300,
            db_max_lifetime_secs: 1800,
            gh_client_id: "test".to_string(),
            gh_client_secret: "test".to_string(),
            jwt_secret: "test_jwt_secret_must_be_at_least_32_bytes_long_12345".to_string(),
            gh_org_name: "test".to_string(),
            gh_org_team_slug: "test".to_string(),
            gh_admin_usernames: "admin".to_string(),
            slack_webhook_url: "https://slack.example.com".to_string(),
            max_upload_limit: 10,
            log_location: storage_dir.join("logs").join("app.log"),
            static_files_url: "http://127.0.0.1:8080/static".to_string(),
            static_file_storage_location: storage_dir.to_path_buf(),
            uploaded_qps_path,
            library_qps_path,
            server_port: 8080,
            cors_allowed_origins: "*".to_string(),
            vision: crate::vision::VisionSystemConfig::default(),
            paths,
        })
    }
}
