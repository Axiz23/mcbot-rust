use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

/// An error whose message is safe to show to the user.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn new(status: u16, msg: &str) -> Self {
        ApiError(StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST), msg.to_string())
    }
}
/// 400 with a message for the user.
pub fn user(msg: &str) -> ApiError {
    ApiError::new(400, msg)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

/// Anything unexpected is logged and reported as a generic failure.
impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        crate::error!("Request failed: {e}");
        ApiError::new(500, "Something went wrong")
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
