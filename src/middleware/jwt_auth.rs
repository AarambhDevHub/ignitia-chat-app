use crate::config::Config;
use crate::error::AppError;
use crate::utils::verify_jwt;
use ignitia::middleware::{Middleware, Next};
use ignitia::{IntoResponse, Request, Response};
use std::sync::Arc;

#[derive(Clone)]
pub struct JwtAuthMiddleware {
    config: Arc<Config>,
}

impl JwtAuthMiddleware {
    pub fn new(config: Arc<Config>) -> Self {
        Self { config }
    }
}

#[async_trait::async_trait]
impl Middleware for JwtAuthMiddleware {
    async fn handle(&self, mut req: Request, next: Next) -> Response {
        // Extract token from Authorization header
        let token = match req.header("authorization") {
            Some(auth_header) => {
                if auth_header.starts_with("Bearer ") {
                    &auth_header[7..]
                } else {
                    return AppError::Unauthorized(
                        "Invalid authorization header format".to_string(),
                    )
                    .into_response();
                }
            }
            None => {
                return AppError::Unauthorized("Missing authorization header".to_string())
                    .into_response();
            }
        };

        // Verify token
        let claims = match verify_jwt(token, &self.config.jwt_secret) {
            Ok(claims) => claims,
            Err(e) => {
                return AppError::Unauthorized(format!("Invalid token: {}", e)).into_response();
            }
        };

        // Add claims to request extensions
        req.insert_extension(Arc::new(claims));

        // Continue to next middleware/handler
        next.run(req).await
    }
}
