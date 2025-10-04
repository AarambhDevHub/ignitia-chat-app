use crate::db::User;
use crate::error::{AppError, AppResult};
use crate::types::{Claims, SearchUserResponse};
use ignitia::{Extension, Query, Response, State};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;

pub async fn search_users_handler(
    State(pool): State<PgPool>,
    Query(params): Query<HashMap<String, String>>,
    Extension(claims): Extension<Arc<Claims>>,
) -> AppResult<Response> {
    let search_query = params.get("q").map(|s| s.as_str()).unwrap_or("");

    // If no query or empty, return all users except current user
    let users = if search_query.is_empty() {
        sqlx::query_as::<_, User>(
            "SELECT * FROM users
             WHERE id != $1
             ORDER BY username
             LIMIT 50",
        )
        .bind(uuid::Uuid::parse_str(&claims.sub).unwrap())
        .fetch_all(&pool)
        .await?
    } else {
        if search_query.len() < 2 {
            return Err(AppError::Validation(
                "Search query must be at least 2 characters".to_string(),
            ));
        }

        sqlx::query_as::<_, User>(
            "SELECT * FROM users
             WHERE (username ILIKE $1 OR full_name ILIKE $1)
             AND id != $2
             ORDER BY username
             LIMIT 20",
        )
        .bind(format!("%{}%", search_query))
        .bind(uuid::Uuid::parse_str(&claims.sub).unwrap())
        .fetch_all(&pool)
        .await?
    };

    let results: Vec<SearchUserResponse> = users
        .into_iter()
        .map(|u| SearchUserResponse {
            id: u.id,
            username: u.username,
            full_name: u.full_name,
        })
        .collect();

    Ok(Response::json(results))
}

pub async fn get_profile_handler(
    Extension(claims): Extension<Arc<Claims>>,
    State(pool): State<PgPool>,
) -> AppResult<Response> {
    let user_id = uuid::Uuid::parse_str(&claims.sub)
        .map_err(|_| AppError::Internal("Invalid user ID".to_string()))?;

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&pool)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".to_string()))?;

    Ok(Response::json(crate::db::UserProfile::from(user)))
}
