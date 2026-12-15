use clap::{Args, Parser, Subcommand};
use flowctl::client::FlsClient;
use flowctl::config::resolve_credentials;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "flowctl", author, version, about = "FlowSorcery Platform Command-Line Interface", long_about = None)]
struct Cli {
    #[arg(
        long,
        global = true,
        help = "Server API URL (overrides FLS_SERVER_URL)"
    )]
    server: Option<String>,

    #[arg(long, global = true, help = "API Key (overrides FLS_API_KEY)")]
    key: Option<String>,

    #[arg(long, global = true, help = "Path to credentials file")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "Authentication commands")]
    Auth(AuthArgs),

    #[command(about = "Compile state machine (.smc) via hosted compiler")]
    Compile(CompileCommandArgs),

    #[command(about = "Manage fleet devices and tenant signing keys")]
    Device(DeviceCommandArgs),

    #[command(about = "Package and deploy signed OTA updates to devices or MQTT broker")]
    Deploy(DeployCommandArgs),
}

#[derive(Args)]
struct AuthArgs {
    #[command(subcommand)]
    command: AuthSubcommand,
}

#[derive(Subcommand)]
enum AuthSubcommand {
    #[command(about = "Log in with an API key")]
    Login {
        #[arg(
            long,
            help = "Server API URL",
            default_value = "https://flowsorcery.com"
        )]
        server: String,

        #[arg(long, help = "API Key")]
        key: String,
    },
    #[command(about = "Check authentication status")]
    Status,
}

#[derive(Args)]
struct CompileCommandArgs {
    #[arg(help = "Path to .smc file")]
    file: PathBuf,

    #[arg(long, help = "Board slug (e.g. pico2w, esp32s3, nucleo_u545)")]
    board: Option<String>,

    #[arg(long, help = "State machine name (default: file stem)")]
    name: Option<String>,

    #[arg(short = 'o', long, help = "Write compiled output (.smct or .smcb) to path")]
    out: Option<PathBuf>,

    #[arg(long, help = "Write SVG diagram to path")]
    svg: Option<PathBuf>,

    #[arg(long, help = "Output raw JSON")]
    json: bool,

    #[arg(
        long,
        value_enum,
        default_value_t = flowctl::commands::compile::CompileFormat::Smct,
        help = "Output format (smct or smcb)"
    )]
    format: flowctl::commands::compile::CompileFormat,

    #[arg(
        long,
        value_name = "DIR",
        conflicts_with = "new_project",
        help = "Wire compiled HSM into an existing fls-starter project"
    )]
    project: Option<PathBuf>,

    #[arg(
        long,
        value_name = "DIR",
        conflicts_with = "project",
        help = "Clone a fresh fls-starter into DIR and wire the compiled HSM in"
    )]
    new_project: Option<PathBuf>,

    #[arg(
        long,
        value_name = "URL|PATH",
        requires = "new_project",
        help = "Git URL or local path used by --new-project (overrides FLS_STARTER_REPO)"
    )]
    starter_repo: Option<String>,
}

#[derive(Args)]
struct DeviceCommandArgs {
    #[command(subcommand)]
    command: DeviceSubcommand,
}

#[derive(Subcommand)]
enum DeviceSubcommand {
    #[command(about = "Show tenant Ed25519 signing public key")]
    Pubkey,

    #[command(about = "Register a silicon UID device")]
    Register {
        #[arg(long, help = "Unique device ID slug")]
        id: String,

        #[arg(
            long,
            help = "Board slug (e.g. pico2w, esp32s3, nucleo_u545)",
            default_value = "pico2w"
        )]
        board: String,

        #[arg(long, help = "Silicon Chip UID in hex")]
        uid: String,

        #[arg(long, help = "Optional human-readable label")]
        label: Option<String>,

        #[arg(long, help = "Optional site tag", default_value = "default")]
        site: Option<String>,
    },

    #[command(about = "List registered devices")]
    List {
        #[arg(long, help = "Include deactivated devices")]
        all: bool,
    },

    #[command(about = "Soft-deactivate / remove a device")]
    Remove {
        #[arg(help = "Device ID or UUID")]
        id: String,
    },
}

#[derive(Args)]
struct DeployCommandArgs {
    #[arg(long, help = "Target device ID")]
    device: String,

    #[arg(
        long = "chart",
        required = true,
        help = "Chart spec: name=path.smc (1..=8 charts)"
    )]
    charts: Vec<String>,

    #[arg(long, help = "Target board slug")]
    board: Option<String>,

    #[arg(long, help = "Chunk size in bytes (default 1024, range 256..=16384)")]
    chunk_size: Option<u32>,

    #[arg(long, help = "MQTT Broker URL (e.g. mqtt://localhost:1883)")]
    broker: Option<String>,

    #[arg(long, help = "Export update files to directory")]
    out: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    let resolved = resolve_credentials(
        cli.server.as_deref(),
        cli.key.as_deref(),
        cli.config.as_deref(),
    )?;

    let client = FlsClient::new(&resolved.server_url, resolved.api_key.clone());

    match cli.command {
        Commands::Auth(auth_args) => match auth_args.command {
            AuthSubcommand::Login { server, key } => {
                flowctl::commands::auth::run_auth_login(&server, &key, cli.config.as_deref())
                    .await?;
            }
            AuthSubcommand::Status => {
                flowctl::commands::auth::run_auth_status(&client, cli.config.as_deref()).await?;
            }
        },

        Commands::Compile(args) => {
            let project_target = if let Some(dir) = args.project {
                Some(flowctl::commands::project::ProjectTarget::Existing(dir))
            } else {
                args.new_project.map(|dir| {
                    let repo = args
                        .starter_repo
                        .or_else(|| std::env::var("FLS_STARTER_REPO").ok().filter(|s| !s.is_empty()))
                        .unwrap_or_else(|| {
                            flowctl::commands::project::DEFAULT_STARTER_REPO.to_string()
                        });
                    flowctl::commands::project::ProjectTarget::New { dir, repo }
                })
            };
            let compile_args = flowctl::commands::compile::CompileArgs {
                file: &args.file,
                name: args.name.as_deref(),
                board: args.board.as_deref(),
                out: args.out.as_deref(),
                svg: args.svg.as_deref(),
                json: args.json,
                format: args.format,
                project: project_target.as_ref(),
            };
            flowctl::commands::compile::run_compile(&client, compile_args).await?;
        }

        Commands::Device(dev_args) => match dev_args.command {
            DeviceSubcommand::Pubkey => {
                flowctl::commands::device::run_device_pubkey(&client).await?;
            }
            DeviceSubcommand::Register {
                id,
                board,
                uid,
                label,
                site,
            } => {
                let reg_args = flowctl::commands::device::RegisterArgs {
                    device_id: &id,
                    board: &board,
                    chip_uid_hex: &uid,
                    label: label.as_deref(),
                    site: site.as_deref(),
                };
                flowctl::commands::device::run_device_register(&client, reg_args).await?;
            }
            DeviceSubcommand::List { all } => {
                flowctl::commands::device::run_device_list(&client, all).await?;
            }
            DeviceSubcommand::Remove { id } => {
                flowctl::commands::device::run_device_remove(&client, &id).await?;
            }
        },

        Commands::Deploy(args) => {
            let deploy_args = flowctl::commands::deploy::DeployArgs {
                device_id: &args.device,
                charts: &args.charts,
                board: args.board.as_deref(),
                chunk_size: args.chunk_size,
                broker: args.broker.as_deref(),
                out: args.out.as_deref(),
            };
            flowctl::commands::deploy::run_deploy(&client, deploy_args).await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowctl::commands::compile::CompileFormat;

    #[test]
    fn cli_parses_compile_format_smcb_and_short_out() {
        let cli = Cli::try_parse_from([
            "flowctl",
            "compile",
            "blink.smc",
            "--format",
            "smcb",
            "-o",
            "out/blink.smcb",
        ])
        .expect("parse compile --format smcb -o");
        match cli.command {
            Commands::Compile(args) => {
                assert_eq!(args.format, CompileFormat::Smcb);
                assert_eq!(args.out, Some(PathBuf::from("out/blink.smcb")));
            }
            _ => panic!("expected Compile command"),
        }

        let default_cli =
            Cli::try_parse_from(["flowctl", "compile", "blink.smc"]).expect("default compile");
        match default_cli.command {
            Commands::Compile(args) => {
                assert_eq!(args.format, CompileFormat::Smct);
            }
            _ => panic!("expected Compile command"),
        }
    }

    #[test]
    fn cli_parses_compile_project_and_new_project_flags() {
        let existing = Cli::try_parse_from(["flowctl", "compile", "alerter.smc", "--project", "./my-app"])
            .expect("parse --project");
        match existing.command {
            Commands::Compile(args) => {
                assert_eq!(args.project, Some(PathBuf::from("./my-app")));
                assert_eq!(args.new_project, None);
            }
            _ => panic!("expected Compile command"),
        }

        let fresh = Cli::try_parse_from([
            "flowctl",
            "compile",
            "alerter.smc",
            "--new-project",
            "./fresh",
            "--starter-repo",
            "/tmp/starter",
        ])
        .expect("parse --new-project --starter-repo");
        match fresh.command {
            Commands::Compile(args) => {
                assert_eq!(args.project, None);
                assert_eq!(args.new_project, Some(PathBuf::from("./fresh")));
                assert_eq!(args.starter_repo.as_deref(), Some("/tmp/starter"));
            }
            _ => panic!("expected Compile command"),
        }

        assert!(
            Cli::try_parse_from([
                "flowctl",
                "compile",
                "alerter.smc",
                "--project",
                "./a",
                "--new-project",
                "./b",
            ])
            .is_err(),
            "--project and --new-project must conflict"
        );

        assert!(
            Cli::try_parse_from([
                "flowctl",
                "compile",
                "alerter.smc",
                "--starter-repo",
                "/tmp/starter",
            ])
            .is_err(),
            "--starter-repo must require --new-project"
        );
    }
}
