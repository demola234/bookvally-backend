use async_trait::async_trait;

#[async_trait]
pub trait StorageService: Send + Sync {
    async fn upload(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<String, StorageError>;
    async fn presign_upload(
        &self,
        key: &str,
        content_type: &str,
        ttl_secs: u32,
    ) -> Result<PresignedUpload, StorageError>;
    /// A presigned PUT that only accepts exactly `content_length` bytes.
    async fn presign_upload_sized(
        &self,
        key: &str,
        content_type: &str,
        content_length: i64,
        ttl_secs: u32,
    ) -> Result<PresignedUpload, StorageError>;
    /// Size of the object at `key`, or `None` if there isn't one.
    async fn object_size(&self, key: &str) -> Result<Option<i64>, StorageError>;
    async fn download(&self, key: &str) -> Result<Vec<u8>, StorageError>;
    /// A time-limited GET URL for a private object.
    async fn presign_download(&self, key: &str, ttl_secs: u32) -> Result<String, StorageError>;
    async fn delete(&self, key: &str) -> Result<(), StorageError>;
    /// The public URL an object at `key` is served from.
    fn public_url(&self, key: &str) -> String;
}

#[derive(Debug, Clone)]
pub struct PresignedUpload {
    pub upload_url: String,
    pub cdn_url: String,
}

#[derive(Debug, Clone)]
pub enum StorageError {
    UploadError(String),
    PresignUploadError(String),
    DeleteError(String),
    NotFound(String),
    InternalError(String),
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UploadError(s) => write!(f, "upload error: {s}"),
            Self::PresignUploadError(s) => write!(f, "presign error: {s}"),
            Self::DeleteError(s) => write!(f, "delete error: {s}"),
            Self::NotFound(s) => write!(f, "not found: {s}"),
            Self::InternalError(s) => write!(f, "internal error: {s}"),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<anyhow::Error> for StorageError {
    fn from(err: anyhow::Error) -> Self {
        Self::InternalError(err.to_string())
    }
}

impl From<std::io::Error> for StorageError {
    fn from(err: std::io::Error) -> Self {
        Self::InternalError(err.to_string())
    }
}

impl From<aws_sdk_s3::Error> for StorageError {
    fn from(err: aws_sdk_s3::Error) -> Self {
        Self::InternalError(err.to_string())
    }
}
