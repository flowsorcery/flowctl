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

    #[command(about = "Generate, verify, and sync custom PCBs via KiCad 10 and Freerouting")]
    Pcb(PcbCommandArgs),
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

#[derive(Args)]
struct PcbCommandArgs {
    #[arg(
        long,
        global = true,
        value_name = "DIR",
        conflicts_with = "kicad_appimage",
        help = "Path to extracted KiCad 10 directory (overrides FLS_KICAD_DIR / auto-discovery)"
    )]
    kicad_dir: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        value_name = "PATH",
        conflicts_with = "kicad_dir",
        help = "Path to KiCad 10.0.9 AppImage (overrides FLS_KICAD_APPIMAGE / auto-discovery)"
    )]
    kicad_appimage: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help = "Path to freerouting-cli binary (overrides FLS_FREEROUTING_BIN / PATH)"
    )]
    freerouting_bin: Option<PathBuf>,

    #[command(subcommand)]
    command: PcbSubcommand,
}

#[derive(Subcommand)]
enum PcbSubcommand {
    #[command(about = "Check local KiCad 10 runtime (kicad-cli, pcbnew, stock symbols) and Freerouting CLI")]
    Doctor {
        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },

    #[command(about = "Search or look up LCSC / JLCPCB parts")]
    Lcsc {
        #[arg(help = "Search query or LCSC C... ID")]
        query: Option<String>,

        #[arg(
            long = "id",
            value_delimiter = ',',
            value_name = "C_ID",
            help = "Exact LCSC part ID(s) to look up (repeatable or comma-separated)"
        )]
        ids: Vec<String>,

        #[arg(long, help = "Only show JLCPCB Basic Parts ($0 feeder fee)")]
        basic_only: bool,

        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },

    #[command(about = "Generate KiCad 10 schematic, Freerouting-routed PCB, ERC/DRC, Gerber/BOM/PnP, 3D renders, and generated_pins.rs")]
    Generate {
        #[arg(
            long,
            value_name = "FILE",
            conflicts_with = "bundle",
            required_unless_present = "bundle",
            help = "Input .flsboard.json board profile"
        )]
        profile: Option<PathBuf>,

        #[arg(
            long,
            value_name = "FILE",
            conflicts_with = "profile",
            required_unless_present = "profile",
            help = "Input Workbench wiring JSON bundle"
        )]
        bundle: Option<PathBuf>,

        #[arg(
            short = 'o',
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Output directory for generated board artifacts"
        )]
        out: PathBuf,

        #[arg(long, value_name = "PATH", help = "Custom MCU family pack JSON or directory")]
        pack: Option<PathBuf>,

        #[arg(
            long,
            value_name = "DIR",
            help = "Also update boards/src/generated_pins.rs inside this starter project"
        )]
        starter_dir: Option<PathBuf>,

        #[arg(long, help = "Override board slug when generating from --bundle")]
        board_slug: Option<String>,

        #[arg(long, help = "Override MCU family when generating from --bundle")]
        family: Option<String>,

        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },

    #[command(about = "Fork an existing .flsboard.json revision into a new unlocked revision")]
    Fork {
        #[arg(long, value_name = "FILE", help = "Source .flsboard.json profile")]
        from: PathBuf,

        #[arg(long, value_name = "REV", help = "New revision identifier (e.g. r2)")]
        rev: String,

        #[arg(short = 'o', long, value_name = "FILE", help = "Destination .flsboard.json file")]
        out: PathBuf,

        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },

    #[command(about = "Sync a .flsboard.json profile and optional starter generated_pins.rs from a KiCad 10 project, .kicad_sch, or .net file")]
    Sync {
        #[arg(long, value_name = "FILE", help = "Board profile (.flsboard.json) to update")]
        profile: PathBuf,

        #[arg(
            long,
            value_name = "PATH",
            help = "KiCad project directory, .kicad_pro, .kicad_sch, or exported .net netlist"
        )]
        project: PathBuf,

        #[arg(short = 'o', long, value_name = "FILE", help = "Write updated profile here instead of overwriting --profile")]
        out: Option<PathBuf>,

        #[arg(long, value_name = "PATH", help = "Custom MCU family pack JSON or directory")]
        pack: Option<PathBuf>,

        #[arg(
            long,
            value_name = "DIR",
            help = "Update boards/src/generated_pins.rs inside this starter project"
        )]
        starter_dir: Option<PathBuf>,

        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },

    #[command(about = "Verify a KiCad 10 project, .kicad_sch, or .net netlist matches a .flsboard.json profile")]
    Verify {
        #[arg(long, value_name = "FILE", help = "Board profile (.flsboard.json) to verify against")]
        profile: PathBuf,

        #[arg(
            long,
            value_name = "PATH",
            help = "KiCad project directory, .kicad_pro, .kicad_sch, or exported .net netlist"
        )]
        project: PathBuf,

        #[arg(long, value_name = "PATH", help = "Custom MCU family pack JSON or directory")]
        pack: Option<PathBuf>,

        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },

    #[command(about = "Scaffold and validate pluggable MCU family packs")]
    Pack(PcbPackArgs),
}

#[derive(Args)]
struct PcbPackArgs {
    #[command(subcommand)]
    command: PcbPackSubcommand,
}

#[derive(Subcommand)]
enum PcbPackSubcommand {
    #[command(about = "Scaffold a new MCU family pack directory (<out>/<family_id>/pack.json)")]
    Init {
        #[arg(help = "MCU family identifier (e.g. nrf52840, rp2350)")]
        family_id: String,

        #[arg(
            short = 'o',
            long,
            value_name = "DIR",
            default_value = ".",
            help = "Parent directory where <family_id>/ will be created"
        )]
        out: PathBuf,

        #[arg(long, help = "Overwrite existing pack.json if present")]
        force: bool,
    },

    #[command(about = "Validate an MCU family pack directory or pack.json manifest")]
    Check {
        #[arg(value_name = "PATH", help = "Path to pack directory or pack.json")]
        path: PathBuf,

        #[arg(long, help = "Output raw JSON")]
        json: bool,
    },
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

        Commands::Pcb(pcb_args) => {
            let overrides = flowctl::commands::pcb::KiCadRuntimeOverrides {
                kicad_dir: pcb_args.kicad_dir.as_deref(),
                kicad_appimage: pcb_args.kicad_appimage.as_deref(),
                freerouting_bin: pcb_args.freerouting_bin.as_deref(),
            };
            match pcb_args.command {
                PcbSubcommand::Doctor { json } => {
                    flowctl::commands::pcb::run_pcb_doctor(overrides, json)?;
                }
                PcbSubcommand::Lcsc {
                    query,
                    ids,
                    basic_only,
                    json,
                } => {
                    flowctl::commands::pcb::run_pcb_lcsc(
                        query.as_deref(),
                        &ids,
                        basic_only,
                        json,
                    )?;
                }
                PcbSubcommand::Generate {
                    profile,
                    bundle,
                    out,
                    pack,
                    starter_dir,
                    board_slug,
                    family,
                    json,
                } => {
                    let gen_args = flowctl::commands::pcb::GenerateArgs {
                        overrides,
                        profile: profile.as_deref(),
                        bundle: bundle.as_deref(),
                        out_dir: &out,
                        pack_path: pack.as_deref(),
                        starter_dir: starter_dir.as_deref(),
                        board_slug: board_slug.as_deref(),
                        family_override: family.as_deref(),
                        json,
                    };
                    flowctl::commands::pcb::run_pcb_generate(gen_args)?;
                }
                PcbSubcommand::Fork {
                    from,
                    rev,
                    out,
                    json,
                } => {
                    flowctl::commands::pcb::run_pcb_fork(&from, &rev, &out, json)?;
                }
                PcbSubcommand::Sync {
                    profile,
                    project,
                    out,
                    pack,
                    starter_dir,
                    json,
                } => {
                    let sync_args = flowctl::commands::pcb::SyncArgs {
                        overrides,
                        profile_path: &profile,
                        project_path: &project,
                        out_path: out.as_deref(),
                        pack_path: pack.as_deref(),
                        starter_dir: starter_dir.as_deref(),
                        json,
                    };
                    flowctl::commands::pcb::run_pcb_sync(sync_args)?;
                }
                PcbSubcommand::Verify {
                    profile,
                    project,
                    pack,
                    json,
                } => {
                    flowctl::commands::pcb::run_pcb_verify(
                        overrides,
                        &profile,
                        &project,
                        pack.as_deref(),
                        json,
                    )?;
                }
                PcbSubcommand::Pack(pack_args) => match pack_args.command {
                    PcbPackSubcommand::Init {
                        family_id,
                        out,
                        force,
                    } => {
                        flowctl::commands::pcb::run_pcb_pack_init(&family_id, &out, force)?;
                    }
                    PcbPackSubcommand::Check { path, json } => {
                        flowctl::commands::pcb::run_pcb_pack_check(&path, json)?;
                    }
                },
            }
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

    #[test]
    fn cli_parses_all_pcb_subcommands() {
        assert!(Cli::try_parse_from(["flowctl", "pcb", "doctor"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "doctor",
                "--kicad-dir",
                "/opt/kicad-10",
                "--freerouting-bin",
                "/usr/local/bin/freerouting-cli"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "doctor",
                "--kicad-appimage",
                "/home/user/bin/kicad.AppImage"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "doctor",
                "--kicad-dir",
                "/opt/kicad-10",
                "--kicad-appimage",
                "/home/user/bin/kicad.AppImage"
            ])
            .is_err(),
            "--kicad-dir and --kicad-appimage must conflict"
        );
        assert!(Cli::try_parse_from(["flowctl", "pcb", "lcsc", "ESP32", "--basic-only"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "generate",
                "--profile",
                "board.flsboard.json",
                "--out",
                "/tmp/out"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "generate",
                "--bundle",
                "wb.json",
                "--out",
                "/tmp/out"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "generate",
                "--profile",
                "a.json",
                "--bundle",
                "b.json"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "fork",
                "--from",
                "r1.json",
                "--rev",
                "r2",
                "--out",
                "r2.json"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "sync",
                "--profile",
                "b.json",
                "--project",
                "n.net",
                "--starter-dir",
                "./starter"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "flowctl",
                "pcb",
                "verify",
                "--project",
                "n.net",
                "--profile",
                "b.json"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from(["flowctl", "pcb", "pack", "init", "nrf52840", "--out", "/tmp"])
                .is_ok()
        );
        assert!(
            Cli::try_parse_from(["flowctl", "pcb", "pack", "check", "/tmp/nrf52840"]).is_ok()
        );
    }
}
