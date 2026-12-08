use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("Reqwest error: {0}")]
    Reqwest(#[from] reqwest::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("API error {status}: {message}")]
    Api {
        status: reqwest::StatusCode,
        message: String,
    },
    #[error("Authentication required: missing or invalid API key")]
    Unauthorized,
    #[error("Device not found: {0}")]
    DeviceNotFound(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SigningKeyResponse {
    pub tenant_id: String,
    pub key_id: String,
    pub public_key_b64: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub id: String,
    pub tenant_id: String,
    pub device_id: String,
    pub board: String,
    pub chip_uid_hash: String,
    pub label: Option<String>,
    pub site: String,
    pub seat_active: bool,
    pub applied_revn: i64,
    pub last_seen_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListDevicesResponse {
    pub devices: Vec<DeviceRecord>,
    pub active_count: i64,
    pub seat_limit: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterDeviceRequest {
    pub device_id: String,
    pub board: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip_uid_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip_uid_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileRequest {
    pub source: String,
    pub name: String,
    #[serde(default = "default_instances")]
    pub instances: usize,
    #[serde(default = "default_log_macro")]
    pub log_macro: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

fn default_instances() -> usize {
    1
}

fn default_log_macro() -> String {
    "defmt".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileResponse {
    #[serde(default)]
    pub smct: String,
    #[serde(default)]
    pub svg: String,
    #[serde(default)]
    pub states: Vec<String>,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default)]
    pub guards: Vec<String>,
    #[serde(default)]
    pub slots: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smcb_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartSpec {
    pub name: String,
    pub smc_source: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaPackRequest {
    pub device_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_size: Option<u32>,
    pub charts: Vec<ChartSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaPackResponse {
    pub device_id: String,
    pub topic_prefix: String,
    pub rev: String,
    pub revn: u64,
    pub key_id: String,
    pub public_key_b64: String,
    pub manifest: serde_json::Value,
    pub package_b64: String,
    pub chunks_b64: Vec<String>,
}

#[derive(Clone)]
pub struct FlsClient {
    pub server_url: String,
    pub api_key: Option<String>,
    client: reqwest::Client,
}

impl FlsClient {
    pub fn new(server_url: impl Into<String>, api_key: Option<String>) -> Self {
        Self {
            server_url: server_url.into().trim_end_matches('/').to_string(),
            api_key,
            client: reqwest::Client::new(),
        }
    }

    fn request_builder(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let url = format!("{}{path}", self.server_url);
        let mut builder = self.client.request(method, url);
        if let Some(key) = &self.api_key {
            builder = builder.header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"));
        }
        builder
    }

    async fn handle_response<T: for<'de> Deserialize<'de>>(
        &self,
        res: reqwest::Response,
    ) -> Result<T, ClientError> {
        let status = res.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ClientError::Unauthorized);
        }
        if !status.is_success() {
            let message = res.text().await.unwrap_or_default();
            return Err(ClientError::Api { status, message });
        }
        let data = res.json::<T>().await?;
        Ok(data)
    }

    pub async fn get_signing_key(&self) -> Result<SigningKeyResponse, ClientError> {
        let res = self
            .request_builder(reqwest::Method::GET, "/api/v1/keys/signing")
            .send()
            .await?;
        self.handle_response(res).await
    }

    pub async fn list_devices(
        &self,
        include_inactive: bool,
    ) -> Result<ListDevicesResponse, ClientError> {
        let path = if include_inactive {
            "/api/v1/devices?include_inactive=true"
        } else {
            "/api/v1/devices"
        };
        let res = self
            .request_builder(reqwest::Method::GET, path)
            .send()
            .await?;
        self.handle_response(res).await
    }

    pub async fn register_device(
        &self,
        req: &RegisterDeviceRequest,
    ) -> Result<DeviceRecord, ClientError> {
        let res = self
            .request_builder(reqwest::Method::POST, "/api/v1/devices")
            .json(req)
            .send()
            .await?;
        self.handle_response(res).await
    }

    pub async fn remove_device(&self, id_or_device_id: &str) -> Result<(), ClientError> {
        let trimmed = id_or_device_id.trim();
        // If it's a UUID, pass directly to DELETE /api/v1/devices/{uuid}
        // Otherwise, resolve via GET /api/v1/devices?include_inactive=true to find the device UUID
        let device_uuid = if uuid_looks_like(trimmed) {
            trimmed.to_string()
        } else {
            let list = self.list_devices(true).await?;
            let found = list
                .devices
                .into_iter()
                .find(|d| d.device_id.eq_ignore_ascii_case(trimmed))
                .ok_or_else(|| ClientError::DeviceNotFound(trimmed.to_string()))?;
            found.id
        };

        let path = format!("/api/v1/devices/{device_uuid}");
        let res = self
            .request_builder(reqwest::Method::DELETE, &path)
            .send()
            .await?;

        let status = res.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ClientError::Unauthorized);
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::DeviceNotFound(trimmed.to_string()));
        }
        if !status.is_success() {
            let message = res.text().await.unwrap_or_default();
            return Err(ClientError::Api { status, message });
        }
        Ok(())
    }

    pub async fn compile(&self, req: &CompileRequest) -> Result<CompileResponse, ClientError> {
        let res = self
            .request_builder(reqwest::Method::POST, "/api/v1/compile")
            .json(req)
            .send()
            .await?;
        self.handle_response(res).await
    }

    pub async fn ota_pack(&self, req: &OtaPackRequest) -> Result<OtaPackResponse, ClientError> {
        let res = self
            .request_builder(reqwest::Method::POST, "/api/v1/ota/pack")
            .json(req)
            .send()
            .await?;
        self.handle_response(res).await
    }
}

fn uuid_looks_like(s: &str) -> bool {
    s.len() == 36
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && s.chars().filter(|&c| c == '-').count() == 4
}
