use std::{env, fmt::Display, sync::Arc};

use anyhow::{bail, Context, Result};
use s3::{creds::Credentials, Bucket, Region};

/// A provider-agnostic client for interacting with an S3-compatible bucket.
///
/// Works with AWS S3, Cloudflare R2, MinIO, Backblaze B2, Wasabi, and other
/// services implementing the S3 API.
#[derive(Debug, Clone)]
pub struct Client {
    bucket_name: Arc<str>,
    region: Arc<str>,
    endpoint: Option<Arc<str>>,
    public_url: Option<Arc<str>>,
    bucket: Bucket,
}

impl Client {
    /// Creates a client from the environment.
    ///
    /// Required:
    /// - `S3_BUCKET`
    ///
    /// Credentials:
    /// - `S3_ACCESS_KEY_ID` and `S3_SECRET_ACCESS_KEY`
    /// - Falls back to `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY`, then the
    ///   default credentials chain
    ///
    /// Optional:
    /// - `S3_REGION` (defaults to `us-east-1`; use `auto` for Cloudflare R2)
    /// - `S3_ENDPOINT` (required for non-AWS providers)
    /// - `S3_SESSION_TOKEN` (for temporary credentials)
    /// - `S3_PUBLIC_URL` (base URL used for public object links)
    pub fn from_env() -> Result<Self> {
        let bucket_name = required_env("S3_BUCKET")?;

        let endpoint = optional_env("S3_ENDPOINT");
        let public_url = optional_env("S3_PUBLIC_URL");
        let region_name = optional_env("S3_REGION").unwrap_or_else(|| "us-east-1".to_owned());

        let region = match &endpoint {
            Some(endpoint) => Region::Custom {
                region: region_name.clone(),
                endpoint: endpoint.clone(),
            },
            None => match region_name.parse::<Region>() {
                Ok(Region::Custom { .. }) => Region::Custom {
                    endpoint: format!("https://s3.{region_name}.amazonaws.com"),
                    region: region_name.clone(),
                },
                Ok(region) => region,
                Err(_) => bail!("invalid S3_REGION: {region_name}"),
            },
        };

        let mut bucket = Bucket::new(&bucket_name, region, credentials_from_env()?)
            .context("failed to create S3 bucket client")?;

        // Path-style addressing is required by most S3-compatible providers
        // (Cloudflare R2, MinIO, etc.).
        if endpoint.is_some() {
            bucket = bucket.with_path_style();
        }

        Ok(Self {
            bucket_name: bucket_name.into(),
            region: region_name.into(),
            endpoint: endpoint.map(Into::into),
            public_url: public_url.map(Into::into),
            bucket: *bucket,
        })
    }

    pub(crate) async fn upload(&self, key: impl Display, body: impl AsRef<[u8]>) -> Result<()> {
        let key = key.to_string();

        self.bucket
            .put_object_with_content_type(&key, body.as_ref(), content_type(&key))
            .await?;

        Ok(())
    }

    #[allow(dead_code)]
    pub(crate) async fn delete(&self, key: impl Display) -> Result<()> {
        self.bucket.delete_object(key.to_string()).await?;

        Ok(())
    }

    pub(crate) fn object_url(&self, key: impl Display) -> String {
        let key = encode_key(&key.to_string());

        if let Some(public_url) = &self.public_url {
            return format!("{}/{}", public_url.trim_end_matches('/'), key);
        }

        if let Some(endpoint) = &self.endpoint {
            return format!(
                "{}/{}/{}",
                endpoint.trim_end_matches('/'),
                self.bucket_name,
                key
            );
        }

        format!(
            "https://{}.s3.{}.amazonaws.com/{}",
            self.bucket_name, self.region, key
        )
    }
}

fn credentials_from_env() -> Result<Credentials> {
    let access_key = optional_env("S3_ACCESS_KEY_ID").or_else(|| optional_env("AWS_ACCESS_KEY_ID"));
    let secret_key =
        optional_env("S3_SECRET_ACCESS_KEY").or_else(|| optional_env("AWS_SECRET_ACCESS_KEY"));
    let session_token =
        optional_env("S3_SESSION_TOKEN").or_else(|| optional_env("AWS_SESSION_TOKEN"));

    match (access_key, secret_key) {
        (Some(access_key), Some(secret_key)) => Credentials::new(
            Some(&access_key),
            Some(&secret_key),
            None,
            session_token.as_deref(),
            None,
        )
        .context("invalid S3 credentials"),
        (None, None) => Credentials::default()
            .context("S3 credentials not found; set S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY"),
        _ => bail!("S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY must both be set"),
    }
}

fn optional_env(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn required_env(name: &str) -> Result<String> {
    optional_env(name).with_context(|| format!("{name} must be set"))
}

fn encode_key(key: &str) -> String {
    key.split('/')
        .map(|segment| urlencoding::encode(segment).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn content_type(key: &str) -> &'static str {
    match key.rsplit('.').next() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}
