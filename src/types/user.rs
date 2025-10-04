use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub struct SearchUserResponse {
    pub id: Uuid,
    pub username: String,
    pub full_name: Option<String>,
}
