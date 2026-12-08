use crate::client::{ClientError, FlsClient};
use crate::config::{default_config_path, load_credentials, save_credentials, Credentials};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("Config error: {0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("Client error: {0}")]
    Client(#[from] ClientError),
    #[error("API key is required")]
    MissingApiKey,
}

pub async fn run_auth_login(
    server_url: &str,
    api_key: &str,
    config_file: Option<&Path>,
) -> Result<(), AuthError> {
    let server_url = server_url.trim().trim_end_matches('/').to_string();
    let api_key = api_key.trim().to_string();

    if api_key.is_empty() {
        return Err(AuthError::MissingApiKey);
    }

    let creds = Credentials {
        server_url: server_url.clone(),
        api_key: api_key.clone(),
    };

    let target_path = if let Some(p) = config_file {
        p.to_path_buf()
    } else {
        default_config_path()?
    };

    // Verify key against server
    let client = FlsClient::new(&server_url, Some(api_key));
    match client.list_devices(false).await {
        Ok(_) => {
            println!("Successfully verified credentials against {}", server_url);
        }
        Err(ClientError::Unauthorized) => {
            eprintln!("Warning: Server returned 401 Unauthorized for this key.");
        }
        Err(e) => {
            eprintln!("Warning: Could not connect to {server_url}: {e}");
        }
    }

    save_credentials(&target_path, &creds)?;
    println!("Credentials saved to {}", target_path.display());
    Ok(())
}

pub async fn run_auth_status(
    client: &FlsClient,
    config_file: Option<&Path>,
) -> Result<(), AuthError> {
    let target_path = if let Some(p) = config_file {
        Some(p.to_path_buf())
    } else {
        default_config_path().ok()
    };

    println!("Server URL: {}", client.server_url);

    if let Some(key) = &client.api_key {
        let masked = mask_key(key);
        println!("API Key:    {masked}");
    } else {
        println!("API Key:    (none)");
    }

    if let Some(p) = target_path {
        if p.exists() {
            println!("Config:     {}", p.display());
            if let Ok(Some(creds)) = load_credentials(&p) {
                println!("Stored URL: {}", creds.server_url);
            }
        } else {
            println!("Config:     {} (not created yet)", p.display());
        }
    }

    // Check connectivity
    if client.api_key.is_some() {
        match client.list_devices(false).await {
            Ok(resp) => {
                println!(
                    "Connection: OK (Active seats: {} / {})",
                    resp.active_count, resp.seat_limit
                );
            }
            Err(ClientError::Unauthorized) => {
                println!("Connection: Failed (401 Unauthorized)");
            }
            Err(e) => {
                println!("Connection: Error ({e})");
            }
        }
    } else {
        println!("Connection: Not authenticated (run 'flowctl auth login')");
    }

    Ok(())
}

fn mask_key(key: &str) -> String {
    let len = key.len();
    if len <= 8 {
        return "*".repeat(len);
    }
    format!("{}...{}", &key[..4], &key[len - 4..])
}
