use ignitia::{Response, StatusCode};
use ignitia::response::IntoResponse;
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Authentication failed: {0}")]
    Unauthorized(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Bad request: {0}")]
    BadRequest(String),

    #[error("Internal server error: {0}")]
    Internal(String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Password hashing error")]
    PasswordHash,

    #[error("JWT error: {0}")]
    Jwt(String),
}

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
    message: String,
    status: u16,
    timestamp: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, error_type, message) = match &self {
            AppError::Database(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                format!("Database operation failed: {}", e),
            ),
            AppError::Unauthorized(msg) => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                msg.clone(),
            ),
            AppError::NotFound(msg) => (
                StatusCode::NOT_FOUND,
                "not_found",
                msg.clone(),
            ),
            AppError::BadRequest(msg) => (
                StatusCode::BAD_REQUEST,
                "bad_request",
                msg.clone(),
            ),
            AppError::Internal(msg) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                msg.clone(),
            ),
            AppError::Validation(msg) => (
                StatusCode::BAD_REQUEST,
                "validation_error",
                msg.clone(),
            ),
            AppError::PasswordHash => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "password_hash_error",
                "Failed to hash password".to_string(),
            ),
            AppError::Jwt(msg) => (
                StatusCode::UNAUTHORIZED,
                "jwt_error",
                msg.clone(),
            ),
        };

        let error_response = ErrorResponse {
            error: error_type.to_string(),
            message,
            status: status.as_u16(),
            timestamp: chrono::Utc::now().to_rfc3339(),
        };

        Response::json(error_response).with_status(status)
    }
}

pub type AppResult<T> = Result<T, AppError>;
