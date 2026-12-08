use crate::client::{ClientError, FlsClient, RegisterDeviceRequest};

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("Client error: {0}")]
    Client(#[from] ClientError),
}

pub async fn run_device_pubkey(client: &FlsClient) -> Result<(), DeviceError> {
    let key = client.get_signing_key().await?;
    println!("Tenant ID:       {}", key.tenant_id);
    println!("Key ID:          {}", key.key_id);
    println!("Public Key (b64): {}", key.public_key_b64);
    println!("Created At:      {}", key.created_at);
    Ok(())
}

pub struct RegisterArgs<'a> {
    pub device_id: &'a str,
    pub board: &'a str,
    pub chip_uid_hex: &'a str,
    pub label: Option<&'a str>,
    pub site: Option<&'a str>,
}

pub async fn run_device_register(
    client: &FlsClient,
    args: RegisterArgs<'_>,
) -> Result<(), DeviceError> {
    let req = RegisterDeviceRequest {
        device_id: args.device_id.to_string(),
        board: args.board.to_string(),
        chip_uid_hex: Some(args.chip_uid_hex.to_string()),
        chip_uid_hash: None,
        label: args.label.map(str::to_string),
        site: args.site.map(str::to_string),
    };

    let dev = client.register_device(&req).await?;
    println!("Registered device '{}' (ID: {})", dev.device_id, dev.id);
    println!("  Board:         {}", dev.board);
    println!("  Site:          {}", dev.site);
    println!("  Chip UID Hash: {}", dev.chip_uid_hash);
    println!("  Seat Active:   {}", dev.seat_active);
    println!("  Applied Rev:   {}", dev.applied_revn);
    if let Some(lbl) = dev.label {
        println!("  Label:         {lbl}");
    }
    Ok(())
}

pub async fn run_device_list(client: &FlsClient, all: bool) -> Result<(), DeviceError> {
    let resp = client.list_devices(all).await?;
    println!(
        "Active Devices: {} / {} seats used",
        resp.active_count, resp.seat_limit
    );

    if resp.devices.is_empty() {
        println!("No devices registered.");
        return Ok(());
    }

    println!(
        "\n{:<20} {:<12} {:<10} {:<8} {:<6} {:<16}",
        "DEVICE ID", "BOARD", "SITE", "ACTIVE", "REVN", "LABEL"
    );
    println!("{}", "-".repeat(76));

    for d in resp.devices {
        println!(
            "{:<20} {:<12} {:<10} {:<8} {:<6} {:<16}",
            d.device_id,
            d.board,
            d.site,
            if d.seat_active { "yes" } else { "no" },
            d.applied_revn,
            d.label.as_deref().unwrap_or("-")
        );
    }

    Ok(())
}

pub async fn run_device_remove(
    client: &FlsClient,
    id_or_device_id: &str,
) -> Result<(), DeviceError> {
    client.remove_device(id_or_device_id).await?;
    println!("Successfully deactivated/removed device '{id_or_device_id}'.");
    Ok(())
}
