//! Router, [`handlers`], [`middleware`], state, and response utils.

use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, Json, State},
    http::StatusCode,
    response::IntoResponse,
};
use http::{HeaderValue, Method};
use serde::Serialize;
use tower_http::{
    cors::{Any, CorsLayer},
    trace::{self, TraceLayer},
};

use crate::{
    db::{self, Database},
    env::EnvVars,
};

mod handlers;
mod middleware;

pub use handlers::{EditReq, FileDetails, VisionExtractData, sort_regulations};

/// Returns the Axum router for IQPS with default vision configuration from environment
pub fn get_router(env_vars: EnvVars, db: Database) -> axum::Router {
    let vision_config = crate::vision::VisionSystemConfig::from_env();
    let vision_manager = Arc::new(crate::vision::VisionProviderManager::from_config(vision_config));
    get_router_with_vision(env_vars, db, vision_manager)
}

/// Returns the Axum router for IQPS with custom or pre-configured vision provider manager
pub fn get_router_with_vision(
    env_vars: EnvVars,
    db: Database,
    vision_manager: Arc<crate::vision::VisionProviderManager>,
) -> axum::Router {
    let storage = crate::storage::SupabaseStorageConfig::from_env()
        .map(|cfg| Arc::new(crate::storage::SupabaseStorageClient::new(cfg)));
    get_router_with_storage(env_vars, db, vision_manager, storage)
}

/// Returns the Axum router for IQPS with explicit vision manager and optional Supabase Storage client
pub fn get_router_with_storage(
    env_vars: EnvVars,
    db: Database,
    vision_manager: Arc<crate::vision::VisionProviderManager>,
    storage: Option<Arc<crate::storage::SupabaseStorageClient>>,
) -> axum::Router {
    let cors_layer = if env_vars.cors_allowed_origins.trim() == "*" {
        CorsLayer::new()
            .allow_headers(Any)
            .allow_methods(vec![Method::GET, Method::POST, Method::OPTIONS])
            .allow_origin(Any)
    } else {
        let cors_origins = env_vars
            .cors_allowed_origins
            .split(',')
            .map(|origin| {
                origin
                    .trim()
                    .parse::<HeaderValue>()
                    .expect("CORS Allowed Origins Invalid")
            })
            .collect::<Vec<HeaderValue>>();

        CorsLayer::new()
            .allow_headers(Any)
            .allow_methods(vec![Method::GET, Method::POST, Method::OPTIONS])
            .allow_origin(cors_origins)
    };

    let static_files_path = env_vars.paths.static_files_path.clone();
    let iqps_path = static_files_path.join("iqps");
    if let Some(ref st) = storage {
        tracing::info!(bucket = %st.bucket(), "Supabase Storage integration active for private PDF persistence");
    } else {
        tracing::info!("Supabase Storage credentials not configured; using local filesystem fallback");
    }

    let state = Arc::new(RouterState {
        db,
        env_vars,
        vision_manager,
        storage,
    });

    axum::Router::new()
        .route("/unapproved", axum::routing::get(handlers::get_unapproved))
        .route("/trash", axum::routing::get(handlers::get_trash))
        .route("/details", axum::routing::get(handlers::get_paper_details))
        .route("/profile", axum::routing::get(handlers::profile))
        .route("/edit", axum::routing::post(handlers::edit))
        .route("/delete", axum::routing::post(handlers::delete))
        .route("/harddelete", axum::routing::post(handlers::hard_delete))
        .route(
            "/storage/orphans",
            axum::routing::get(handlers::get_storage_orphans),
        )
        .route(
            "/storage/orphans/cleanup",
            axum::routing::post(handlers::cleanup_storage_orphans),
        )
        .route("/similar", axum::routing::get(handlers::similar))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::verify_jwt_middleware,
        ))
        .route(
            "/files/papers/{id}/{object_file}",
            axum::routing::get(handlers::serve_supabase_pdf),
        )
        .nest_service(
            "/files",
            tower_http::services::ServeDir::new(&static_files_path),
        )
        .nest_service(
            "/iqps",
            tower_http::services::ServeDir::new(&iqps_path),
        )
        .route("/oauth", axum::routing::post(handlers::oauth))
        .route("/healthcheck", axum::routing::get(handlers::healthcheck))
        .route("/search", axum::routing::get(handlers::search))
        .route("/stats", axum::routing::get(handlers::get_stats))
        .route("/regulations", axum::routing::get(handlers::get_regulations))
        .layer(DefaultBodyLimit::max(2 << 20)) // Default limit of 2 MiB
        .route("/vision/extract", axum::routing::post(handlers::vision_extract))
        .layer(DefaultBodyLimit::max(10 << 20)) // 10 MiB limit for vision extraction
        .route("/upload", axum::routing::post(handlers::upload))
        .layer(DefaultBodyLimit::max(50 << 20)) // 50 MiB limit for upload endpoint
        .with_state(state)
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(trace::DefaultMakeSpan::new().level(tracing::Level::INFO))
                .on_response(trace::DefaultOnResponse::new().level(tracing::Level::INFO)),
        )
        .layer(cors_layer)
}

/// The state of the axum router, containing the environment variables, database connection, vision provider manager, and optional Supabase Storage client.
pub struct RouterState {
    pub db: db::Database,
    pub env_vars: EnvVars,
    pub vision_manager: Arc<crate::vision::VisionProviderManager>,
    pub storage: Option<Arc<crate::storage::SupabaseStorageClient>>,
}
pub(super) type HandlerState = State<Arc<RouterState>>;

/// Standard backend response format (serialized as JSON)
#[derive(serde::Serialize)]
pub struct BackendResponse<T: Serialize> {
    /// Whether the operation succeeded or failed
    pub status: &'static str,
    /// A message describing the state of the operation (success/failure message)
    pub message: String,
    /// Any optional data sent (only sent if the operation was a success)
    pub data: Option<T>,
}

impl<T: serde::Serialize> BackendResponse<T> {
    /// Creates a new success backend response with the given message and data
    pub fn ok(message: String, data: T) -> (StatusCode, Self) {
        (
            StatusCode::OK,
            Self {
                status: "success",
                message,
                data: Some(data),
            },
        )
    }

    /// Creates a new error backend response with the given message, data, and an HTTP status code
    pub fn error(message: String, status_code: StatusCode) -> (StatusCode, Self) {
        (
            status_code,
            Self {
                status: "error",
                message,
                data: None,
            },
        )
    }

    /// Creates a custom backend response with a custom status tag, message, data, and HTTP status code
    pub fn custom(
        status: &'static str,
        message: String,
        data: Option<T>,
        status_code: StatusCode,
    ) -> (StatusCode, Self) {
        (
            status_code,
            Self {
                status,
                message,
                data,
            },
        )
    }
}

impl<T: Serialize> IntoResponse for BackendResponse<T> {
    fn into_response(self) -> axum::response::Response {
        Json(self).into_response()
    }
}

/// A struct representing the error returned by a handler. This is automatically serialized into JSON and sent as an internal server error (500) backend response. The `?` operator can be used anywhere inside a handler to do so.
pub(super) struct AppError(color_eyre::eyre::Error);
impl IntoResponse for AppError {
    fn into_response(self) -> axum::response::Response {
        tracing::error!("An error occured: {}", self.0);

        BackendResponse::<()>::error(
            "An internal server error occured. Please try again later.".into(),
            StatusCode::INTERNAL_SERVER_ERROR,
        )
        .into_response()
    }
}

impl<E> From<E> for AppError
where
    E: Into<color_eyre::eyre::Error>,
{
    fn from(err: E) -> Self {
        Self(err.into())
    }
}
