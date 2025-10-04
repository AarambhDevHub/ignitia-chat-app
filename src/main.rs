mod config;
mod db;
mod error;
mod handlers;
mod middleware;
mod types;
mod utils;

use crate::config::Config;
use crate::db::{create_pool, run_migrations};
use crate::handlers::*;
use crate::middleware::JwtAuthMiddleware;
use dashmap::DashMap;
use ignitia::{Router, Server};
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use types::WebSocketMessage;
use uuid::Uuid;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize tracing
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Load configuration
    let config = Arc::new(Config::from_env()?);
    tracing::info!("Configuration loaded successfully");

    // Create database pool
    let pool = create_pool(&config).await?;
    tracing::info!("Database pool created");

    // Run migrations
    run_migrations(&pool).await?;
    tracing::info!("Database migrations completed");

    // Create chat clients storage
    let clients: Arc<DashMap<Uuid, broadcast::Sender<WebSocketMessage>>> = Arc::new(DashMap::new());

    // Create JWT middleware
    let jwt_middleware = JwtAuthMiddleware::new(Arc::clone(&config));

    // Protected API routes (with JWT middleware)
    let protected_routes = Router::new()
        .get("/api/users/search", search_users_handler)
        .middleware(jwt_middleware.clone())
        .get("/api/users/profile", get_profile_handler)
        .middleware(jwt_middleware.clone())
        .post("/api/messages/send", send_message_handler)
        .middleware(jwt_middleware.clone())
        .get("/api/messages/{user_id}", get_messages_handler)
        .middleware(jwt_middleware.clone());

    // WebSocket route (with JWT middleware)
    let websocket_route = Router::new()
        .websocket("/ws/chat", websocket_handler)
        .middleware(jwt_middleware.clone());

    // Build router with proper route ordering
    let router = Router::new()
        .get("/", serve_index_handler)
        // Public auth routes (no middleware)
        .post("/api/auth/register", register_handler)
        .post("/api/auth/login", login_handler)
        // Static files (wildcard route - must be last)
        .get("/{*file}", serve_static_handler)
        .nest("/", protected_routes)
        .nest("/", websocket_route)
        // Add shared state
        .state(pool)
        .state(Arc::clone(&config))
        .state(clients);

    // Start server
    let addr = format!("{}:{}", config.server_host, config.server_port).parse()?;
    tracing::info!("Starting server on {}", addr);

    Server::new(router, addr).ignitia().await?;

    Ok(())
}
