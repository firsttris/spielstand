use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use spielstand_protocol::{ErrorBody, ErrorCode};

#[derive(Debug)]
pub enum AppError {
    NotFound,
    /// The body is over the route's limit.
    TooLarge,
    Unauthorized,
    BadRequest(String),
    Conflict(String),
    TooManyAttempts,
    /// A refusal the web UI has its own words for.
    Refused(ErrorBody),
    Internal(anyhow::Error),
}

pub type ApiResult<T> = Result<T, AppError>;

impl AppError {
    pub fn refused(code: ErrorCode, error: impl Into<String>) -> Self {
        Self::Refused(ErrorBody {
            error: error.into(),
            code,
            detail: None,
        })
    }

    /// As [`AppError::refused`], naming what it is about.
    pub fn refused_for(code: ErrorCode, error: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Refused(ErrorBody {
            error: error.into(),
            code,
            detail: Some(detail.into()),
        })
    }

    pub fn device_offline() -> Self {
        Self::refused(ErrorCode::DeviceOffline, "Das Gerät ist nicht verbunden")
    }

    fn body(self) -> ErrorBody {
        let (code, error) = match self {
            Self::Refused(body) => return body,
            Self::NotFound => (ErrorCode::NotFound, "not found".to_string()),
            Self::TooLarge => (ErrorCode::TooLarge, "the request is too large".to_string()),
            Self::Unauthorized => (ErrorCode::Unauthorized, "unauthorized".to_string()),
            Self::BadRequest(m) => (ErrorCode::BadRequest, m),
            Self::Conflict(m) => (ErrorCode::Conflict, m),
            Self::TooManyAttempts => (
                ErrorCode::TooManyAttempts,
                "too many failed attempts; wait a minute".to_string(),
            ),
            Self::Internal(e) => {
                tracing::error!("{e:#}");
                (ErrorCode::Internal, "internal error".to_string())
            }
        };
        ErrorBody {
            error,
            code,
            detail: None,
        }
    }
}

fn status(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::NotFound | ErrorCode::VersionNeverKnown => StatusCode::NOT_FOUND,
        ErrorCode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorCode::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        ErrorCode::Conflict
        | ErrorCode::AlreadySetUp
        | ErrorCode::StateChanged
        | ErrorCode::DeviceOffline
        | ErrorCode::DeviceNameTaken
        | ErrorCode::DevicePlaying
        | ErrorCode::CoversOff
        | ErrorCode::CoverKeyMissing
        | ErrorCode::CoverKeyFromEnvironment => StatusCode::CONFLICT,
        // A service the server asked on the person's behalf failed.
        ErrorCode::CoverKeyRefused | ErrorCode::CoverSourceUnreachable | ErrorCode::NotifyFailed => {
            StatusCode::BAD_GATEWAY
        }
        _ => StatusCode::BAD_REQUEST,
    }
}

impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(e: E) -> Self {
        Self::Internal(e.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let body = self.body();
        (status(body.code), Json(body)).into_response()
    }
}
