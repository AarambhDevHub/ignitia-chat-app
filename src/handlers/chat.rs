use crate::config::Config;
use crate::db::{Message as DbMessage, User};
use crate::error::{AppError, AppResult};
use crate::types::{ChatMessage, Claims, SendMessageRequest, WebSocketMessage};
use crate::utils::verify_jwt;
use dashmap::DashMap;
use ignitia::{Extension, Json, Message, Path, Query, Response, State, WebSocketConnection};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

pub type ChatClients = Arc<DashMap<Uuid, broadcast::Sender<WebSocketMessage>>>;

// Send message via HTTP POST
pub async fn send_message_handler(
    State(pool): State<PgPool>,
    State(clients): State<ChatClients>,
    Extension(claims): Extension<Arc<Claims>>,
    Json(req): Json<SendMessageRequest>,
) -> AppResult<Response> {
    let sender_id = Uuid::parse_str(&claims.sub)
        .map_err(|_| AppError::Internal("Invalid user ID".to_string()))?;

    if req.content.trim().is_empty() {
        return Err(AppError::Validation(
            "Message content cannot be empty".to_string(),
        ));
    }

    if sender_id == req.receiver_id {
        return Err(AppError::BadRequest(
            "Cannot send message to yourself".to_string(),
        ));
    }

    // Verify receiver exists
    sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
        .bind(req.receiver_id)
        .fetch_optional(&pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Receiver not found".to_string()))?;

    // Insert message into database
    let message = sqlx::query_as::<_, DbMessage>(
        "INSERT INTO messages (sender_id, receiver_id, content)
         VALUES ($1, $2, $3)
         RETURNING *",
    )
    .bind(sender_id)
    .bind(req.receiver_id)
    .bind(&req.content)
    .fetch_one(&pool)
    .await?;

    // Send to WebSocket if receiver is online
    if let Some(sender) = clients.get(&req.receiver_id) {
        let ws_msg = WebSocketMessage::Message(ChatMessage {
            from_user_id: sender_id,
            from_username: claims.username.clone(),
            to_user_id: req.receiver_id,
            content: req.content.clone(),
            timestamp: message.created_at,
        });
        let _ = sender.send(ws_msg);
    }

    Ok(Response::json(message))
}

// Get message history between two users from database
pub async fn get_messages_handler(
    State(pool): State<PgPool>,
    Path(params): Path<HashMap<String, String>>,
    Extension(claims): Extension<Arc<Claims>>,
) -> AppResult<Response> {
    let user_id = Uuid::parse_str(&claims.sub)
        .map_err(|_| AppError::Internal("Invalid user ID".to_string()))?;

    let other_user_id = params
        .get("user_id")
        .ok_or_else(|| AppError::BadRequest("Missing user_id parameter".to_string()))?;

    let other_user_id = Uuid::parse_str(other_user_id)
        .map_err(|_| AppError::BadRequest("Invalid user_id".to_string()))?;

    // Fetch conversation messages from database
    let messages = sqlx::query_as::<_, DbMessage>(
        "SELECT * FROM messages
         WHERE (sender_id = $1 AND receiver_id = $2)
            OR (sender_id = $2 AND receiver_id = $1)
         ORDER BY created_at DESC
         LIMIT 100",
    )
    .bind(user_id)
    .bind(other_user_id)
    .fetch_all(&pool)
    .await?;

    // Mark messages as read in database
    sqlx::query(
        "UPDATE messages SET is_read = true
         WHERE receiver_id = $1 AND sender_id = $2 AND is_read = false",
    )
    .bind(user_id)
    .bind(other_user_id)
    .execute(&pool)
    .await?;

    Ok(Response::json(messages))
}

// WebSocket handler WITHOUT middleware - authenticate manually
pub async fn websocket_handler(
    State(clients): State<ChatClients>,
    State(pool): State<PgPool>,
    State(config): State<Arc<Config>>,
    Query(params): Query<HashMap<String, String>>,
    ws: WebSocketConnection,
) -> Response {
    // Extract and verify token from query parameter
    let token = match params.get("token") {
        Some(t) => t,
        None => {
            return Response::text("Missing authentication token")
                .with_status(ignitia::StatusCode::UNAUTHORIZED);
        }
    };

    // Verify JWT token
    let claims = match verify_jwt(token, &config.jwt_secret) {
        Ok(c) => c,
        Err(_) => {
            return Response::text("Invalid authentication token")
                .with_status(ignitia::StatusCode::UNAUTHORIZED);
        }
    };

    let user_id = match Uuid::parse_str(&claims.sub) {
        Ok(id) => id,
        Err(_) => {
            return Response::text("Invalid user ID").with_status(ignitia::StatusCode::BAD_REQUEST);
        }
    };

    // Create broadcast channel for this user
    let (tx, _rx) = broadcast::channel::<WebSocketMessage>(100);
    clients.insert(user_id, tx.clone());

    tracing::info!(
        "User {} ({}) connected to WebSocket",
        claims.username,
        user_id
    );

    // Send online notification
    let online_msg = WebSocketMessage::Online {
        user_id,
        username: claims.username.clone(),
    };
    let _ = tx.send(online_msg);

    // Subscribe to receive broadcast messages for this user
    let mut broadcast_rx = tx.subscribe();

    // Clone WebSocket for the sending task
    let ws_sender = ws.clone();

    // Spawn task to send broadcast messages to this WebSocket client
    let send_handle = tokio::spawn(async move {
        while let Ok(msg) = broadcast_rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_sender.send_text(json).await.is_err() {
                    break;
                }
            }
        }
    });

    // Main loop - receive messages from client
    while let Some(msg) = ws.recv().await {
        match msg {
            Message::Text(text) => {
                tracing::debug!("Received from {}: {}", claims.username, text);

                // Parse incoming WebSocket message
                if let Ok(ws_msg) = serde_json::from_str::<WebSocketMessage>(&text) {
                    match ws_msg {
                        WebSocketMessage::Message(chat_msg) => {
                            // Validate receiver exists in database
                            let receiver_exists = sqlx::query_scalar::<_, bool>(
                                "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)",
                            )
                            .bind(chat_msg.to_user_id)
                            .fetch_one(&pool)
                            .await
                            .unwrap_or(false);

                            if !receiver_exists {
                                tracing::warn!(
                                    "Message to non-existent user: {}",
                                    chat_msg.to_user_id
                                );
                                continue;
                            }

                            // Store message in database
                            let result = sqlx::query_as::<_, DbMessage>(
                                "INSERT INTO messages (sender_id, receiver_id, content)
                                 VALUES ($1, $2, $3)
                                 RETURNING *",
                            )
                            .bind(user_id)
                            .bind(chat_msg.to_user_id)
                            .bind(&chat_msg.content)
                            .fetch_one(&pool)
                            .await;

                            match result {
                                Ok(message) => {
                                    tracing::info!(
                                        "Message stored: {} -> {} (ID: {})",
                                        claims.username,
                                        chat_msg.to_user_id,
                                        message.id
                                    );

                                    // Forward to receiver if online
                                    if let Some(receiver_tx) = clients.get(&chat_msg.to_user_id) {
                                        let forward_msg = WebSocketMessage::Message(ChatMessage {
                                            from_user_id: user_id,
                                            from_username: claims.username.clone(),
                                            to_user_id: chat_msg.to_user_id,
                                            content: chat_msg.content,
                                            timestamp: message.created_at,
                                        });

                                        if receiver_tx.send(forward_msg).is_ok() {
                                            tracing::debug!("Message forwarded to online user");
                                        }
                                    } else {
                                        tracing::debug!(
                                            "Receiver is offline, message saved to database"
                                        );
                                    }
                                }
                                Err(e) => {
                                    tracing::error!("Failed to store message in database: {}", e);
                                }
                            }
                        }
                        WebSocketMessage::Typing {
                            user_id: _typing_user_id,
                            username,
                        } => {
                            tracing::debug!("{} is typing", username);
                        }
                        _ => {}
                    }
                }
            }
            Message::Close(_) => {
                tracing::info!("WebSocket close frame received from {}", claims.username);
                break;
            }
            Message::Ping(data) => {
                let _ = ws.pong(data).await;
            }
            Message::Pong(_) => {}
            Message::Binary(_) => {
                tracing::debug!("Received binary message from {}", claims.username);
            }
        }
    }

    // Cleanup on disconnect
    send_handle.abort();
    clients.remove(&user_id);
    tracing::info!(
        "User {} ({}) disconnected from WebSocket",
        claims.username,
        user_id
    );

    // Send offline notification
    let offline_msg = WebSocketMessage::Offline { user_id };
    let _ = tx.send(offline_msg);

    Response::ok()
}
