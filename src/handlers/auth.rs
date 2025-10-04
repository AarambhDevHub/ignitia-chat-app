use crate::config::Config;
use crate::db::User;
use crate::error::{AppError, AppResult};
use crate::types::{AuthResponse, LoginRequest, RegisterRequest, UserInfo};
use crate::utils::{create_jwt, hash_password, verify_password};
use ignitia::{Json, Response, State};
use sqlx::PgPool;
use std::sync::Arc;

pub async fn register_handler(
    State(pool): State<PgPool>,
    State(config): State<Arc<Config>>,
    Json(req): Json<RegisterRequest>,
) -> AppResult<Response> {
    // Validate input
    if req.username.is_empty() || req.password.is_empty() || req.email.is_empty() {
        return Err(AppError::Validation("All fields are required".to_string()));
    }

    if req.password.len() < 6 {
        return Err(AppError::Validation("Password must be at least 6 characters".to_string()));
    }

    // Check if user already exists
    let existing_user = sqlx::query_as::<_, User>(
        "SELECT * FROM users WHERE username = $1 OR email = $2"
    )
    .bind(&req.username)
    .bind(&req.email)
    .fetch_optional(&pool)
    .await?;

    if existing_user.is_some() {
        return Err(AppError::BadRequest("Username or email already exists".to_string()));
    }

    // Hash password
    let password_hash = hash_password(&req.password)?;

    // Insert user
    let user = sqlx::query_as::<_, User>(
        "INSERT INTO users (username, email, password_hash, full_name)
         VALUES ($1, $2, $3, $4)
         RETURNING *"
    )
    .bind(&req.username)
    .bind(&req.email)
    .bind(&password_hash)
    .bind(&req.full_name)
    .fetch_one(&pool)
    .await?;

    // Generate JWT
    let token = create_jwt(user.id, &user.username, &config.jwt_secret, config.jwt_expiration_hours)?;

    let response = AuthResponse {
        token,
        user: UserInfo {
            id: user.id,
            username: user.username,
            email: user.email,
            full_name: user.full_name,
        },
    };

    Ok(Response::json(response))
}

pub async fn login_handler(
    State(pool): State<PgPool>,
    State(config): State<Arc<Config>>,
    Json(req): Json<LoginRequest>,
) -> AppResult<Response> {
    // Find user
    let user = sqlx::query_as::<_, User>(
        "SELECT * FROM users WHERE username = $1"
    )
    .bind(&req.username)
    .fetch_optional(&pool)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid username or password".to_string()))?;

    // Verify password
    if !verify_password(&req.password, &user.password_hash)? {
        return Err(AppError::Unauthorized("Invalid username or password".to_string()));
    }

    // Generate JWT
    let token = create_jwt(user.id, &user.username, &config.jwt_secret, config.jwt_expiration_hours)?;

    let response = AuthResponse {
        token,
        user: UserInfo {
            id: user.id,
            username: user.username,
            email: user.email,
            full_name: user.full_name,
        },
    };

    Ok(Response::json(response))
}
