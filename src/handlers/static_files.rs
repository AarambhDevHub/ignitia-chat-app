use crate::error::{AppError, AppResult};
use ignitia::{Path, Response};
use std::collections::HashMap;
use std::fs;

// Serve index.html for root path
pub async fn serve_index_handler() -> AppResult<Response> {
    serve_file("index.html").await
}

// Serve static files
pub async fn serve_static_handler(
    Path(params): Path<HashMap<String, String>>,
) -> AppResult<Response> {
    let filepath = params
        .get("file")
        .ok_or_else(|| AppError::NotFound("File not found".to_string()))?;

    // Security: prevent directory traversal
    if filepath.contains("..") {
        return Err(AppError::BadRequest("Invalid file path".to_string()));
    }

    serve_file(filepath).await
}

// Helper function to serve a file
async fn serve_file(filepath: &str) -> AppResult<Response> {
    let full_path = format!("static/{}", filepath);

    let content = fs::read_to_string(&full_path)
        .map_err(|_| AppError::NotFound(format!("File not found: {}", filepath)))?;

    let content_type = mime_guess::from_path(&full_path)
        .first_or_octet_stream()
        .to_string();

    Ok(Response::html(content)
        .with_status(ignitia::StatusCode::OK)
        .with_header("Content-Type", &content_type))
}
