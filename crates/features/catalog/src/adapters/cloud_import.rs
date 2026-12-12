//! Downloads a user's book from a cloud share link.
//!
//! The URL is client-supplied, so to prevent SSRF every request and redirect
//! hop must be https, on the default port, without credentials, to a known
//! cloud-storage domain. Downloads are size- and time-limited.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{redirect, Url};
use storage::StorageService;
use uuid::Uuid;

use crate::adapters::consts::{GOOGLE_DRIVE_DOWNLOAD_URL, USER_AGENT};

/// Largest book file we will download.
pub const MAX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(120);

/// Hosts we download from, matched exactly.
const ALLOWED_HOSTS: &[&str] = &[
    // Google Drive
    "drive.google.com",
    "docs.google.com",
    "drive.usercontent.google.com",
    // Dropbox
    "dropbox.com",
    "www.dropbox.com",
    "dl.dropbox.com",
    // OneDrive
    "1drv.ms",
    "onedrive.live.com",
    "api.onedrive.com",
    // iCloud
    "www.icloud.com",
];

/// The providers' file CDNs (download links redirect there). Matched on a
/// label boundary, so `evilgoogleusercontent.com` doesn't pass.
const ALLOWED_HOST_SUFFIXES: &[&str] = &[
    ".googleusercontent.com",
    ".dropboxusercontent.com",
    ".1drv.com",
    ".sharepoint.com",
    ".icloud-content.com",
];

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// The request itself is unacceptable (bad URL, disallowed host, too big).
    #[error("{0}")]
    Rejected(String),
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

pub struct CloudImporter {
    pub storage: Arc<dyn StorageService>,
    pub http: reqwest::Client,
}

pub struct ImportedFile {
    pub storage_key: String,
    pub cdn_url: String,
    pub size_bytes: i64,
}

impl CloudImporter {
    pub fn new(storage: Arc<dyn StorageService>) -> Self {
        let policy = redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if check_url(attempt.url()).is_err() {
                attempt.error("redirect to a disallowed host")
            } else {
                attempt.follow()
            }
        });

        Self {
            storage,
            http: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .redirect(policy)
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(TOTAL_TIMEOUT)
                .build()
                .expect("failed to build http client"),
        }
    }

    pub async fn import(
        &self,
        source_url: &str,
        user_id: Uuid,
        file_name: &str,
    ) -> Result<ImportedFile, ImportError> {
        let url = Url::parse(source_url)
            .map_err(|_| ImportError::Rejected("sourceUrl is not a valid URL".into()))?;
        check_url(&url)?;
        let url = normalize_url(url);

        let mut resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| {
                if e.is_redirect() {
                    ImportError::Rejected(
                        "the link redirected somewhere we can't download from".into(),
                    )
                } else {
                    ImportError::Failed(e.into())
                }
            })?
            .error_for_status()
            .map_err(|e| {
                ImportError::Rejected(format!(
                    "cloud provider returned {}",
                    e.status().map_or(0, |s| s.as_u16())
                ))
            })?;

        if resp
            .content_length()
            .is_some_and(|n| n > MAX_DOWNLOAD_BYTES as u64)
        {
            return Err(too_large());
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();

        // Content-Length can be absent or wrong; enforce the cap while streaming.
        let mut bytes = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| ImportError::Failed(e.into()))?
        {
            if bytes.len() + chunk.len() > MAX_DOWNLOAD_BYTES {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        let size_bytes = bytes.len() as i64;

        let ext = file_extension(&content_type, file_name);
        let key = format!(
            "books/{user_id}/{}/{}.{ext}",
            Uuid::new_v4(),
            safe_file_stem(file_name)
        );

        let cdn_url = self
            .storage
            .upload(&key, bytes, &content_type)
            .await
            .map_err(|e| anyhow::anyhow!("storage upload failed: {e}"))?;

        Ok(ImportedFile {
            storage_key: key,
            cdn_url,
            size_bytes,
        })
    }
}

fn too_large() -> ImportError {
    ImportError::Rejected(format!(
        "file is larger than the {} MB limit",
        MAX_DOWNLOAD_BYTES / (1024 * 1024)
    ))
}

/// Validates a source link without fetching it.
pub fn validate_source_url(source_url: &str) -> Result<(), ImportError> {
    let url = Url::parse(source_url)
        .map_err(|_| ImportError::Rejected("sourceUrl is not a valid URL".into()))?;
    check_url(&url)
}

/// Rejects anything that isn't an https link to a known cloud-storage host.
fn check_url(url: &Url) -> Result<(), ImportError> {
    let reject = |why: &str| Err(ImportError::Rejected(why.to_string()));

    if url.scheme() != "https" {
        return reject("only https links are supported");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return reject("links with credentials are not supported");
    }
    if url.port().is_some() {
        return reject("links with a custom port are not supported");
    }
    // `domain()` is None for IP literals, so those are rejected here too.
    let Some(host) = url.domain() else {
        return reject("link must point to Google Drive, Dropbox, OneDrive or iCloud");
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let allowed = ALLOWED_HOSTS.contains(&host.as_str())
        || ALLOWED_HOST_SUFFIXES.iter().any(|s| host.ends_with(s));
    if !allowed {
        return reject("link must point to Google Drive, Dropbox, OneDrive or iCloud");
    }
    Ok(())
}

/// Turns share-page links into direct-download links on an allowed host.
fn normalize_url(mut url: Url) -> Url {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();

    if host == "drive.google.com" {
        if let Some(id) = extract_drive_id(&url) {
            if let Ok(direct) = Url::parse(&format!("{GOOGLE_DRIVE_DOWNLOAD_URL}{id}")) {
                return direct;
            }
        }
    }

    if host.ends_with("dropbox.com") {
        // ?dl=0 serves an HTML preview page; ?dl=1 serves the file.
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(k, _)| k != "dl")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(pairs)
            .append_pair("dl", "1");
    }

    url
}

/// Handles `/file/d/{id}/view` and `/open?id={id}` share links.
fn extract_drive_id(url: &Url) -> Option<String> {
    let mut segments = url.path_segments()?;
    if segments.next() == Some("file") && segments.next() == Some("d") {
        if let Some(id) = segments.next().filter(|s| !s.is_empty()) {
            return Some(id.to_string());
        }
    }
    url.query_pairs()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.into_owned())
}

/// File name as a safe storage-key segment: no path separators, bounded
/// length, extension removed.
fn safe_file_stem(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = base
        .strip_suffix(".epub")
        .or_else(|| base.strip_suffix(".pdf"))
        .unwrap_or(base);
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    let cleaned = cleaned.trim_matches(|c| c == '_' || c == ' ');
    if cleaned.is_empty() {
        "book".into()
    } else {
        cleaned.to_string()
    }
}

fn file_extension<'a>(content_type: &'a str, file_name: &'a str) -> &'a str {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".epub") {
        return "epub";
    }
    if lower.ends_with(".pdf") {
        return "pdf";
    }
    match content_type {
        ct if ct.contains("epub") => "epub",
        ct if ct.contains("pdf") => "pdf",
        _ => "bin",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(u: &str) -> bool {
        check_url(&Url::parse(u).unwrap()).is_ok()
    }

    #[test]
    fn accepts_cloud_share_links() {
        assert!(allowed(
            "https://drive.google.com/file/d/abc123/view?usp=sharing"
        ));
        assert!(allowed("https://www.dropbox.com/s/xyz/book.epub?dl=0"));
        assert!(allowed(
            "https://doc-0s-4c-docs.googleusercontent.com/docs/abc"
        ));
        assert!(allowed(
            "https://uc1234.dl.dropboxusercontent.com/cd/0/get/abc"
        ));
        assert!(allowed("https://1drv.ms/b/s!abc"));
        assert!(allowed(
            "https://contoso-my.sharepoint.com/personal/x/doc.pdf"
        ));
    }

    #[test]
    fn rejects_internal_and_metadata_targets() {
        assert!(!allowed("http://169.254.169.254/latest/meta-data/"));
        assert!(!allowed("https://169.254.169.254/latest/meta-data/"));
        assert!(!allowed("https://127.0.0.1/admin"));
        assert!(!allowed("https://[::1]/"));
        assert!(!allowed("https://localhost/"));
        assert!(!allowed("https://postgres/"));
        assert!(!allowed(
            "https://metadata.google.internal/computeMetadata/v1/"
        ));
    }

    #[test]
    fn rejects_lookalike_hosts_and_tricks() {
        assert!(!allowed("https://evilgoogleusercontent.com/x"));
        assert!(!allowed("https://drive.google.com.evil.com/x"));
        assert!(!allowed("https://drive.google.com@169.254.169.254/x"));
        assert!(!allowed("https://user:pw@drive.google.com/x"));
        assert!(!allowed("https://drive.google.com:8443/x"));
        assert!(!allowed("http://drive.google.com/file/d/abc/view"));
        assert!(!allowed("file:///etc/passwd"));
        assert!(!allowed("ftp://dropbox.com/x"));
    }

    #[test]
    fn drive_share_link_becomes_direct_download() {
        let u = normalize_url(
            Url::parse("https://drive.google.com/file/d/abc123/view?usp=sharing").unwrap(),
        );
        assert_eq!(
            u.as_str(),
            "https://drive.google.com/uc?export=download&id=abc123"
        );
        let u = normalize_url(Url::parse("https://drive.google.com/open?id=xyz789").unwrap());
        assert_eq!(
            u.as_str(),
            "https://drive.google.com/uc?export=download&id=xyz789"
        );
    }

    #[test]
    fn dropbox_link_forces_download() {
        let u = normalize_url(
            Url::parse("https://www.dropbox.com/s/xyz/book.epub?dl=0&rlkey=k").unwrap(),
        );
        assert_eq!(
            u.as_str(),
            "https://www.dropbox.com/s/xyz/book.epub?rlkey=k&dl=1"
        );
    }

    #[test]
    fn file_name_cannot_escape_storage_prefix() {
        assert_eq!(safe_file_stem("../../other-user/secret.epub"), "secret");
        assert_eq!(safe_file_stem("..\\..\\x.pdf"), "x");
        assert_eq!(safe_file_stem("My Book (2024).epub"), "My Book _2024");
        assert_eq!(safe_file_stem(".."), "book");
        assert_eq!(safe_file_stem(""), "book");
    }
}
