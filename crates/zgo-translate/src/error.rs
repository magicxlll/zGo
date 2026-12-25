//! Typed error surface for `zgo-translate`.

use thiserror::Error;

/// Errors produced during configuration loading, preprocessing, request construction, transport,
/// or response parsing.
#[derive(Debug, Error)]
pub enum TranslateError {
    #[error("Văn bản trống hoặc chỉ chứa dấu câu.")]
    EmptyInput,

    #[error("Không có máy chủ dịch nào được bật.")]
    NoEnabledProvider,

    #[error("Thiếu khóa API cho máy chủ dịch '{0}'.")]
    MissingApiKey(&'static str),

    #[error("Địa chỉ máy chủ dịch không an toàn hoặc không hợp lệ: {0}")]
    InvalidUrl(String),

    #[error("Cấu hình dịch không hợp lệ: {0}")]
    InvalidConfig(String),

    #[error("Lỗi kết nối mạng: {0}")]
    Transport(String),

    #[error("Máy chủ dịch '{provider}' trả về mã HTTP {status}: {body_preview}")]
    HttpStatus {
        provider: &'static str,
        status: u16,
        body_preview: String,
    },

    #[error("Phản hồi không hợp lệ từ '{provider}': {detail}")]
    InvalidResponse {
        provider: &'static str,
        detail: String,
    },

    #[error("Tất cả máy chủ dịch đều thất bại: {0}")]
    AllProvidersFailed(String),

    #[error("Lỗi đọc/ghi tệp cấu hình dịch: {0}")]
    Io(#[from] std::io::Error),

    #[error("Lỗi phân tích JSON cấu hình dịch: {0}")]
    Json(#[from] serde_json::Error),
}
