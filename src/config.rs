use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("No config directory found")]
    NoConfigDir,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub server_url: String,
    pub api_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedConfig {
    pub server_url: String,
    pub api_key: Option<String>,
}

pub fn default_config_path() -> Result<PathBuf, ConfigError> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed).join("fls/credentials.json"));
        }
    }
    if let Some(config_dir) = dirs::config_dir() {
        return Ok(config_dir.join("fls/credentials.json"));
    }
    Err(ConfigError::NoConfigDir)
}

pub fn save_credentials(path: &Path, creds: &Credentials) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }

    let json_bytes = serde_json::to_vec_pretty(creds)?;

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(&json_bytes)?;
        file.flush()?;
        // Ensure explicit permissions even if file already existed
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }

    #[cfg(not(unix))]
    {
        fs::write(path, &json_bytes)?;
    }

    Ok(())
}

pub fn load_credentials(path: &Path) -> Result<Option<Credentials>, ConfigError> {
    if !path.exists() {
        return Ok(None);
    }
    let data = fs::read_to_string(path)?;
    let creds: Credentials = serde_json::from_str(&data)?;
    Ok(Some(creds))
}

pub fn resolve_credentials(
    cli_server: Option<&str>,
    cli_key: Option<&str>,
    config_path: Option<&Path>,
) -> Result<ResolvedConfig, ConfigError> {
    let creds_from_file = if let Some(p) = config_path {
        load_credentials(p)?
    } else if let Ok(p) = default_config_path() {
        load_credentials(&p).unwrap_or(None)
    } else {
        None
    };

    let server_url = cli_server
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("FLS_SERVER_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| creds_from_file.as_ref().map(|c| c.server_url.clone()))
        .unwrap_or_else(|| "https://flowsorcery.com".to_string());

    let api_key = cli_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("FLS_API_KEY")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| creds_from_file.as_ref().map(|c| c.api_key.clone()));

    Ok(ResolvedConfig {
        server_url,
        api_key,
    })
}
