use std::fs;
use std::path::{Path, PathBuf};

use fls_pcb::{
    GenerationProgress, PcbError, check_easyeda_doctor, default_easyeda_binary,
    emit_generated_pins_rs, extract_protel2_netlist_from_eprj, generate_easyeda_board,
    lookup_lcsc_ids, search_lcsc,
};
use fls_pcb_core::{
    BoardProfile, CoreTemplateRef, FormFactor, LogicalNet, McuFamilyPack, McuHalConfig, McuPinDef,
    NetMismatch, PcbCoreError, PinCap, ProfileViolation, WorkbenchPartInput, builtin_family_pack,
    fork_revision, load_family_pack_json, profile_from_workbench_wiring, sync_profile_from_protel2,
    verify_netlist_matches_profile,
};
use serde::Deserialize;
use serde_json::json;

/// Install and free `HALF_OFFLINE` account instructions printed when EasyEDA Pro is unavailable.
const EASYEDA_INSTALL_INSTRUCTIONS: &str = "\
How to install and activate EasyEDA Pro (free Half-Offline mode):
  1. Download and install EasyEDA Pro Desktop (>= v4.1.128) from https://easyeda.com/page/download
     (FlowSorcery never bundles or redistributes EasyEDA Pro.)
  2. Ensure `easyeda-pro` is on your PATH, in /usr/local/bin/easyeda-pro,
     or pass --easyeda-bin <PATH> / set FLS_EASYEDA_BIN=<PATH>.
  3. Launch EasyEDA Pro (desktop or under Xvfb), sign in with your free EasyEDA account,
     and switch to HALF_OFFLINE mode:
       easyeda-pro mode switch --mode half-offline
  4. Re-run `flowctl pcb doctor` to verify IPC bridge connectivity.";

/// Errors returned by `flowctl pcb` subcommands.
#[derive(Debug, thiserror::Error)]
pub enum PcbCommandError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Core(#[from] PcbCoreError),
    #[error("{0}")]
    Pcb(#[from] PcbError),
    #[error("{0}")]
    Message(String),
}

/// Optional Workbench JSON bundle accepted by `flowctl pcb generate --bundle`.
#[derive(Debug, Deserialize)]
struct WorkbenchBundle {
    #[serde(default = "default_board_slug", alias = "slug")]
    board_slug: String,
    #[serde(default = "default_mcu_family", alias = "family")]
    mcu_family: String,
    #[serde(default = "default_form_factor")]
    form_factor: FormFactor,
    #[serde(default)]
    parts: Vec<WorkbenchPartInput>,
    #[serde(default)]
    nets: Vec<LogicalNet>,
}

fn default_board_slug() -> String {
    "custom-fls-board".to_string()
}

fn default_mcu_family() -> String {
    "esp32s3".to_string()
}

fn default_form_factor() -> FormFactor {
    FormFactor::Medium70x50
}

/// Resolves the EasyEDA Pro binary from `--easyeda-bin`, `FLS_EASYEDA_BIN`, or defaults.
pub fn resolve_easyeda_bin(override_bin: Option<&Path>) -> PathBuf {
    if let Some(path) = override_bin {
        if !path.as_os_str().is_empty() {
            return path.to_path_buf();
        }
    }
    default_easyeda_binary()
}

/// Checks EasyEDA Pro CLI binary presence, IPC bridge connectivity, and `HALF_OFFLINE` mode.
pub fn run_pcb_doctor(easyeda_bin: Option<&Path>, json_out: bool) -> Result<(), PcbCommandError> {
    let binary = resolve_easyeda_bin(easyeda_bin);
    let report = match check_easyeda_doctor(&binary) {
        Ok(report) => report,
        Err(err) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "binary_path": binary,
                        "connected": false,
                        "is_half_offline": false,
                        "error": err.to_string(),
                        "instructions": EASYEDA_INSTALL_INSTRUCTIONS,
                    }))?
                );
            } else {
                eprintln!(
                    "EasyEDA Pro check failed for '{}': {err}\n\n{EASYEDA_INSTALL_INSTRUCTIONS}",
                    binary.display()
                );
            }
            return Err(PcbCommandError::Message(format!(
                "EasyEDA Pro doctor failed for '{}'",
                binary.display()
            )));
        }
    };

    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("EasyEDA Pro Binary: {}", report.binary_path.display());
        println!(
            "IPC Bridge:         {}",
            if report.connected {
                "connected"
            } else {
                "not connected"
            }
        );
        println!(
            "Bridge Version:     {} (match: {})",
            report.bridge_version.as_deref().unwrap_or("unknown"),
            report.version_match
        );
        println!(
            "Run Mode:           {} (HALF_OFFLINE: {})",
            report.run_mode.as_deref().unwrap_or("unknown"),
            report.is_half_offline
        );
        if let Some(ref endpoint) = report.endpoint {
            println!("Endpoint:           {endpoint}");
        }
        if let Some(ref diag) = report.diagnostic {
            eprintln!("\nDiagnostic: {diag}\n\n{EASYEDA_INSTALL_INSTRUCTIONS}");
        }
    }

    if !report.connected || !report.is_half_offline {
        return Err(PcbCommandError::Message(
            report
                .diagnostic
                .unwrap_or_else(|| "EasyEDA Pro is not ready in HALF_OFFLINE mode".to_string()),
        ));
    }

    Ok(())
}

/// Searches LCSC or resolves exact `C...` LCSC IDs via EasyEDA Pro's local library bridge.
pub fn run_pcb_lcsc(
    easyeda_bin: Option<&Path>,
    query: Option<&str>,
    ids: &[String],
    basic_only: bool,
    json_out: bool,
) -> Result<(), PcbCommandError> {
    let binary = resolve_easyeda_bin(easyeda_bin);
    let mut results = if !ids.is_empty() {
        map_easyeda_err(lookup_lcsc_ids(&binary, ids), &binary)?
    } else if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        map_easyeda_err(search_lcsc(&binary, q, basic_only), &binary)?
    } else {
        return Err(PcbCommandError::Message(
            "provide a search query or at least one --id <C...>".to_string(),
        ));
    };

    if basic_only {
        results.retain(|r| r.is_basic_part);
    }

    if json_out {
        println!("{}", serde_json::to_string_pretty(&results)?);
        return Ok(());
    }

    if results.is_empty() {
        println!("No matching LCSC parts found.");
        return Ok(());
    }

    println!(
        "{:<10} {:<14} {:<16} {:<24} NAME",
        "LCSC ID", "JLCPCB CLASS", "PACKAGE", "MPN"
    );
    println!("{}", "-".repeat(80));
    for part in results {
        let class_str = if part.is_basic_part {
            "Basic Part"
        } else {
            part.jlcpcb_part_class.as_deref().unwrap_or("Extended")
        };
        println!(
            "{:<10} {:<14} {:<16} {:<24} {}",
            part.lcsc_id,
            class_str,
            part.package.as_deref().unwrap_or("-"),
            part.mpn.as_deref().unwrap_or("-"),
            part.name
        );
    }
    Ok(())
}

/// Arguments for [`run_pcb_generate`].
pub struct GenerateArgs<'a> {
    pub easyeda_bin: Option<&'a Path>,
    pub profile: Option<&'a Path>,
    pub bundle: Option<&'a Path>,
    pub out_dir: &'a Path,
    pub pack_path: Option<&'a Path>,
    pub starter_dir: Option<&'a Path>,
    pub board_slug: Option<&'a str>,
    pub family_override: Option<&'a str>,
    pub json: bool,
}

/// Generates schematic, routed PCB, DRC checks, Gerber/BOM/PnP/PNGs, `.flsboard.json`, and `generated_pins.rs`.
pub fn run_pcb_generate(args: GenerateArgs<'_>) -> Result<(), PcbCommandError> {
    let (profile, pack) = match (args.profile, args.bundle) {
        (Some(profile_path), None) => {
            let profile = read_board_profile(profile_path)?;
            let pack = resolve_family_pack(&profile.mcu_family, args.pack_path)?;
            (profile, pack)
        }
        (None, Some(bundle_path)) => load_profile_from_bundle(
            bundle_path,
            args.pack_path,
            args.board_slug,
            args.family_override,
        )?,
        _ => {
            return Err(PcbCommandError::Message(
                "specify exactly one of --profile <board.flsboard.json> or --bundle <workbench.json>"
                    .to_string(),
            ));
        }
    };

    let binary = resolve_easyeda_bin(args.easyeda_bin);
    let json_mode = args.json;
    let output = map_easyeda_err(
        generate_easyeda_board(&binary, &profile, &pack, args.out_dir, |stage| {
            let line = format_progress_stage(stage);
            if json_mode {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        }),
        &binary,
    )?;

    let out_profile_path = args.out_dir.join("board.flsboard.json");
    write_board_profile(&out_profile_path, &output.updated_profile)?;

    let pins_rs = emit_generated_pins_rs(&output.updated_profile, &pack);
    let out_pins_path = args.out_dir.join("generated_pins.rs");
    fs::write(&out_pins_path, pins_rs.as_bytes())?;

    let mut starter_pins_path = None;
    if let Some(starter_dir) = args.starter_dir {
        let dest = write_starter_generated_pins(starter_dir, &pins_rs)?;
        starter_pins_path = Some(dest);
    }

    let bom = &output.updated_profile.bom_summary;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "board_slug": output.updated_profile.board_slug,
                "revision": output.updated_profile.revision,
                "netlist_sha256": output.updated_profile.easyeda.netlist_sha256,
                "sch_drc_passed": output.sch_drc_passed,
                "pcb_drc_passed": output.pcb_drc_passed,
                "profile_path": out_profile_path,
                "generated_pins_path": out_pins_path,
                "starter_generated_pins_path": starter_pins_path,
                "easyeda_project_dir": output.project_dir,
                "gerber_zip": output.gerber_zip,
                "bom_csv": output.bom_csv,
                "pnp_csv": output.pnp_csv,
                "sch_png": output.sch_png,
                "pcb_png": output.pcb_png,
                "bom_summary": bom,
                "jlcpcb_quote_url": output.jlcpcb_quote_url,
            }))?
        );
    } else {
        println!(
            "\nGenerated {} ({}) [netlist sha256: {}]",
            output.updated_profile.board_slug,
            output.updated_profile.revision,
            output.updated_profile.easyeda.netlist_sha256
        );
        println!("  Profile:         {}", out_profile_path.display());
        println!("  Pin bindings:    {}", out_pins_path.display());
        if let Some(ref sp) = starter_pins_path {
            println!("  Starter pins:    {}", sp.display());
        }
        println!("  Gerber ZIP:      {}", output.gerber_zip.display());
        println!("  BOM CSV:         {}", output.bom_csv.display());
        println!("  PnP CSV:         {}", output.pnp_csv.display());
        println!("  Schematic PNG:   {}", output.sch_png.display());
        println!("  PCB PNG:         {}", output.pcb_png.display());
        println!("  EasyEDA Project: {}", output.project_dir.display());
        println!(
            "  BOM Summary:     {} total | {} Basic | {} Extended (unique) | {} DNP | Feeder fee: ${:.2}",
            bom.total_parts,
            bom.basic_count,
            bom.extended_unique_count,
            bom.dnp_count,
            bom.estimated_feeder_fee_usd
        );
        if let Some(ref url) = output.jlcpcb_quote_url {
            println!("  JLCPCB Quote:    {url}");
        }
    }

    Ok(())
}

/// Forks an existing `.flsboard.json` revision into a new unlocked revision.
pub fn run_pcb_fork(
    from_path: &Path,
    rev: &str,
    out_path: &Path,
    json_out: bool,
) -> Result<(), PcbCommandError> {
    let parent = read_board_profile(from_path)?;
    let forked = fork_revision(&parent, rev)?;
    write_board_profile(out_path, &forked)?;

    if json_out {
        println!("{}", serde_json::to_string_pretty(&forked)?);
    } else {
        println!(
            "Forked {} ({} -> {}, locked={}) with {} parts -> {}",
            forked.board_slug,
            parent.revision,
            forked.revision,
            forked.locked,
            forked.parts.len(),
            out_path.display()
        );
    }
    Ok(())
}

/// Arguments for [`run_pcb_sync`].
pub struct SyncArgs<'a> {
    pub easyeda_bin: Option<&'a Path>,
    pub profile_path: &'a Path,
    pub eprj_path: Option<&'a Path>,
    pub net_path: Option<&'a Path>,
    pub out_path: Option<&'a Path>,
    pub pack_path: Option<&'a Path>,
    pub starter_dir: Option<&'a Path>,
    pub json: bool,
}

/// Synchronizes a `.flsboard.json` profile (and optional `starter-dir` pins) from Protel2 `.net` or `.eprj3`.
pub fn run_pcb_sync(args: SyncArgs<'_>) -> Result<(), PcbCommandError> {
    let profile = read_board_profile(args.profile_path)?;
    let pack = resolve_family_pack(&profile.mcu_family, args.pack_path)?;
    let protel_text = read_protel_source(args.easyeda_bin, args.eprj_path, args.net_path)?;

    let report = sync_profile_from_protel2(&profile, &pack, &protel_text)?;

    if !report.hazard_violations.is_empty() {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            for w in &report.smc_impact_warnings {
                eprintln!("warning: {w}");
            }
            for violation in &report.hazard_violations {
                eprintln!("error: {}", format_profile_violation(violation));
            }
        }
        return Err(PcbCommandError::Message(format!(
            "sync aborted with {} pin/profile violation(s)",
            report.hazard_violations.len()
        )));
    }

    let dest_profile = args.out_path.unwrap_or(args.profile_path);
    write_board_profile(dest_profile, &report.synced_profile)?;

    let mut starter_pins_path = None;
    if let Some(starter_dir) = args.starter_dir {
        let pins_rs = emit_generated_pins_rs(&report.synced_profile, &pack);
        starter_pins_path = Some(write_starter_generated_pins(starter_dir, &pins_rs)?);
    }

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "profile_path": dest_profile,
                "starter_generated_pins_path": starter_pins_path,
                "netlist_sha256": report.netlist_sha256,
                "pin_changes": report.pin_changes,
                "smc_impact_warnings": report.smc_impact_warnings,
            }))?
        );
    } else {
        println!(
            "Synced {} ({}) -> {} [sha256: {}]",
            report.synced_profile.board_slug,
            report.synced_profile.revision,
            dest_profile.display(),
            report.netlist_sha256
        );
        if report.pin_changes.is_empty() {
            println!("  Pin changes: none");
        } else {
            for change in &report.pin_changes {
                println!(
                    "  Pin change: {} ({}) pin {}: {} -> {}",
                    change.logical_part_id,
                    change.designator,
                    change.part_pin,
                    change.from_signal.as_deref().unwrap_or("<none>"),
                    change.to_signal.as_deref().unwrap_or("<none>")
                );
            }
        }
        for warn in &report.smc_impact_warnings {
            eprintln!("warning: {warn}");
        }
        if let Some(ref sp) = starter_pins_path {
            println!("  Updated: {}", sp.display());
        }
    }

    Ok(())
}

/// Verifies that a Protel2 `.net` (or `.eprj3`) matches a `.flsboard.json` profile, exiting non-zero with exact pin diffs on mismatch.
pub fn run_pcb_verify(
    easyeda_bin: Option<&Path>,
    profile_path: &Path,
    net_path: Option<&Path>,
    eprj_path: Option<&Path>,
    pack_path: Option<&Path>,
    json_out: bool,
) -> Result<(), PcbCommandError> {
    let profile = read_board_profile(profile_path)?;
    let pack = resolve_family_pack(&profile.mcu_family, pack_path)?;
    let protel_text = read_protel_source(easyeda_bin, eprj_path, net_path)?;

    match verify_netlist_matches_profile(&profile, &pack, &protel_text) {
        Ok(()) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "matched": true,
                        "board_slug": profile.board_slug,
                        "revision": profile.revision,
                    }))?
                );
            } else {
                println!(
                    "Netlist matches board profile '{}' ({}).",
                    profile.board_slug, profile.revision
                );
            }
            Ok(())
        }
        Err(mismatches) => {
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "matched": false,
                        "mismatches": mismatches,
                    }))?
                );
            } else {
                eprintln!(
                    "Netlist verification failed for '{}' ({}) with {} mismatch(es):",
                    profile.board_slug,
                    profile.revision,
                    mismatches.len()
                );
                for mismatch in &mismatches {
                    eprintln!("  - {}", format_net_mismatch(mismatch));
                }
            }
            Err(PcbCommandError::Message(format!(
                "netlist verification failed with {} mismatch(es)",
                mismatches.len()
            )))
        }
    }
}

/// Scaffolds a new pluggable `McuFamilyPack` directory (`<out>/<family_id>/pack.json` + `README.md`).
pub fn run_pcb_pack_init(
    family_id: &str,
    out_dir: &Path,
    force: bool,
) -> Result<(), PcbCommandError> {
    let slug = family_id.trim();
    if !is_valid_slug(slug) {
        return Err(PcbCommandError::Message(format!(
            "invalid family_id '{family_id}': must be non-empty alphanumeric/hyphen/underscore"
        )));
    }

    let pack_dir = out_dir.join(slug);
    let pack_json_path = pack_dir.join("pack.json");
    let readme_path = pack_dir.join("README.md");

    if pack_json_path.exists() && !force {
        return Err(PcbCommandError::Message(format!(
            "{} already exists (pass --force to overwrite)",
            pack_json_path.display()
        )));
    }

    fs::create_dir_all(&pack_dir)?;
    let pack = starter_family_pack_template(slug);
    let json_text = serde_json::to_string_pretty(&pack)?;
    // Ensure template satisfies fls-pcb-core pack validation
    let _ = load_family_pack_json(&json_text)?;

    fs::write(&pack_json_path, format!("{json_text}\n"))?;
    fs::write(&readme_path, render_pack_readme(&pack))?;

    println!(
        "Initialized MCU family pack '{}' -> {}",
        pack.family_id,
        pack_dir.display()
    );
    println!("  Pack manifest: {}", pack_json_path.display());
    println!(
        "  Next: edit pin definitions and run `flowctl pcb pack check {}`",
        pack_dir.display()
    );
    Ok(())
}

/// Validates a custom `McuFamilyPack` directory or `pack.json` file.
pub fn run_pcb_pack_check(path: &Path, json_out: bool) -> Result<(), PcbCommandError> {
    let pack_file = resolve_pack_json_path(path)?;
    let raw = fs::read_to_string(&pack_file)?;
    let pack = load_family_pack_json(&raw)?;
    let extra_errors = validate_pack_semantics(&pack);

    if !extra_errors.is_empty() {
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "valid": false,
                    "path": pack_file,
                    "family_id": pack.family_id,
                    "errors": extra_errors,
                }))?
            );
        } else {
            eprintln!("Pack check failed for {}:", pack_file.display());
            for err in &extra_errors {
                eprintln!("  - {err}");
            }
        }
        return Err(PcbCommandError::Message(format!(
            "MCU family pack '{}' failed validation ({} error(s))",
            pack.family_id,
            extra_errors.len()
        )));
    }

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "valid": true,
                "path": pack_file,
                "family_id": pack.family_id,
                "arch": pack.arch,
                "target_triple": pack.target_triple,
                "pin_count": pack.pins.len(),
                "core_template_count": pack.core_templates.len(),
            }))?
        );
    } else {
        println!(
            "MCU family pack '{}' is valid ({}, target={}, {} pins, {} core template(s)).",
            pack.family_id,
            pack_file.display(),
            pack.target_triple,
            pack.pins.len(),
            pack.core_templates.len()
        );
    }

    Ok(())
}

fn load_profile_from_bundle(
    bundle_path: &Path,
    pack_path: Option<&Path>,
    board_slug_override: Option<&str>,
    family_override: Option<&str>,
) -> Result<(BoardProfile, McuFamilyPack), PcbCommandError> {
    let raw = fs::read_to_string(bundle_path)?;
    let bundle: WorkbenchBundle = serde_json::from_str(&raw)?;
    let slug = board_slug_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&bundle.board_slug);
    let family_id = family_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&bundle.mcu_family);
    let pack = resolve_family_pack(family_id, pack_path)?;
    let profile = profile_from_workbench_wiring(
        slug,
        &pack,
        bundle.form_factor,
        &bundle.parts,
        &bundle.nets,
    )?;
    Ok((profile, pack))
}

fn read_board_profile(path: &Path) -> Result<BoardProfile, PcbCommandError> {
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

fn write_board_profile(path: &Path, profile: &BoardProfile) -> Result<(), PcbCommandError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(profile)?;
    fs::write(path, format!("{json}\n"))?;
    Ok(())
}

fn resolve_family_pack(
    family_id: &str,
    pack_path: Option<&Path>,
) -> Result<McuFamilyPack, PcbCommandError> {
    if let Some(path) = pack_path {
        let pack_file = resolve_pack_json_path(path)?;
        let raw = fs::read_to_string(&pack_file)?;
        let pack = load_family_pack_json(&raw)?;
        if pack.family_id != family_id {
            return Err(PcbCommandError::Message(format!(
                "pack '{}' has family_id '{}' which does not match profile mcu_family '{}'",
                pack_file.display(),
                pack.family_id,
                family_id
            )));
        }
        return Ok(pack);
    }

    builtin_family_pack(family_id).ok_or_else(|| {
        PcbCommandError::Message(format!(
            "unknown MCU family '{family_id}' (not a built-in pack; pass --pack <path/to/pack.json>)"
        ))
    })
}

fn resolve_pack_json_path(path: &Path) -> Result<PathBuf, PcbCommandError> {
    if path.is_dir() {
        let candidate = path.join("pack.json");
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(PcbCommandError::Message(format!(
            "no pack.json found inside directory {}",
            path.display()
        )));
    }
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    Err(PcbCommandError::Message(format!(
        "MCU family pack path does not exist: {}",
        path.display()
    )))
}

fn read_protel_source(
    easyeda_bin: Option<&Path>,
    eprj_path: Option<&Path>,
    net_path: Option<&Path>,
) -> Result<String, PcbCommandError> {
    match (eprj_path, net_path) {
        (None, Some(net)) => Ok(fs::read_to_string(net)?),
        (Some(eprj), None) => {
            let binary = resolve_easyeda_bin(easyeda_bin);
            map_easyeda_err(extract_protel2_netlist_from_eprj(&binary, eprj), &binary)
        }
        _ => Err(PcbCommandError::Message(
            "specify exactly one of --net <protel.net> or --eprj <project.eprj3>".to_string(),
        )),
    }
}

fn write_starter_generated_pins(
    starter_dir: &Path,
    pins_rs: &str,
) -> Result<PathBuf, PcbCommandError> {
    let boards_src = starter_dir.join("boards").join("src");
    if !boards_src.is_dir() {
        return Err(PcbCommandError::Message(format!(
            "starter directory '{}' is missing boards/src/",
            starter_dir.display()
        )));
    }
    let dest = boards_src.join("generated_pins.rs");
    fs::write(&dest, pins_rs.as_bytes())?;
    Ok(dest)
}

fn map_easyeda_err<T>(res: Result<T, PcbError>, binary: &Path) -> Result<T, PcbCommandError> {
    res.map_err(|err| match err {
        PcbError::CliSpawn { .. } => PcbCommandError::Message(format!(
            "Failed to launch EasyEDA Pro CLI at '{}': {err}\n\n{EASYEDA_INSTALL_INSTRUCTIONS}",
            binary.display()
        )),
        other => PcbCommandError::Pcb(other),
    })
}

fn format_progress_stage(stage: GenerationProgress) -> &'static str {
    match stage {
        GenerationProgress::ResolvingLcsc => "[1/6] Resolving LCSC parts...",
        GenerationProgress::BuildingSchematic => "[2/6] Building schematic in EasyEDA Pro...",
        GenerationProgress::SchematicDrc => "[3/6] Running schematic DRC...",
        GenerationProgress::PcbLayoutAndRoute => "[4/6] Laying out and routing PCB...",
        GenerationProgress::PcbDrc => "[5/6] Running PCB DRC...",
        GenerationProgress::Exporting => "[6/6] Exporting Gerber, BOM, PnP, netlist, and PNGs...",
    }
}

fn format_profile_violation(v: &ProfileViolation) -> String {
    match v {
        ProfileViolation::FamilyMismatch {
            profile_family,
            pack_family,
        } => format!("MCU family mismatch: profile '{profile_family}' vs pack '{pack_family}'"),
        ProfileViolation::UnknownCoreTemplate {
            template_id,
            family_id,
        } => format!("unknown core template '{template_id}' for family '{family_id}'"),
        ProfileViolation::DuplicateDesignator { designator } => {
            format!("duplicate component designator '{designator}'")
        }
        ProfileViolation::DuplicateLogicalPartId { part_id } => {
            format!("duplicate logical_part_id '{part_id}'")
        }
        ProfileViolation::UnknownPin { pin, part_id } => {
            format!("unknown MCU pin '{pin}' referenced by part '{part_id}'")
        }
        ProfileViolation::PinHazard {
            pin,
            hazard,
            part_id,
        } => format!("pin hazard on {pin} ({hazard:?}) for part '{part_id}'"),
        ProfileViolation::UnsupportedPinCapability {
            pin,
            required,
            part_id,
        } => format!("pin {pin} lacks required capability {required:?} for part '{part_id}'"),
        ProfileViolation::PinConflict { pin, part_ids } => {
            format!("pin conflict on {pin}: claimed by {}", part_ids.join(", "))
        }
    }
}

fn format_net_mismatch(mismatch: &NetMismatch) -> String {
    match mismatch {
        NetMismatch::ParseError { message } => format!("netlist parse error: {message}"),
        NetMismatch::ProfileValidationFailed { violation_count } => {
            format!("board profile validation failed with {violation_count} violation(s)")
        }
        NetMismatch::MissingNet {
            net_name,
            expected_endpoints,
        } => format!(
            "missing net '{net_name}' (expected endpoints: {})",
            expected_endpoints.join(", ")
        ),
        NetMismatch::UnexpectedNet {
            net_name,
            actual_endpoints,
        } => format!(
            "unexpected net '{net_name}' (actual endpoints: {})",
            actual_endpoints.join(", ")
        ),
        NetMismatch::EndpointMismatch {
            net_name,
            missing_endpoints,
            extra_endpoints,
        } => format!(
            "net '{net_name}' endpoint mismatch: missing [{}], extra [{}]",
            missing_endpoints.join(", "),
            extra_endpoints.join(", ")
        ),
    }
}

fn validate_pack_semantics(pack: &McuFamilyPack) -> Vec<String> {
    let mut errors = Vec::new();
    if !is_valid_slug(&pack.family_id) {
        errors.push(format!(
            "family_id '{}' must be alphanumeric/hyphen/underscore",
            pack.family_id
        ));
    }
    if pack.core_templates.is_empty() {
        errors.push("core_templates must contain at least one core template".to_string());
    }
    for tpl in &pack.core_templates {
        if tpl.template_id.trim().is_empty() {
            errors.push("core_template.template_id must not be empty".to_string());
        }
        if tpl.module_lcsc_id.trim().is_empty() {
            errors.push(format!(
                "core_template '{}' module_lcsc_id must not be empty",
                tpl.template_id
            ));
        }
        if tpl.module_part_number.trim().is_empty() {
            errors.push(format!(
                "core_template '{}' module_part_number must not be empty",
                tpl.template_id
            ));
        }
        for sig in &tpl.reserved_pins {
            if pack.resolve_pin(sig).is_none() {
                errors.push(format!(
                    "core_template '{}' reserved_pins references unknown signal '{sig}'",
                    tpl.template_id
                ));
            }
        }
    }

    let has_ground = pack
        .pins
        .iter()
        .any(|p| p.capabilities.contains(&PinCap::Ground));
    let has_power = pack
        .pins
        .iter()
        .any(|p| p.capabilities.contains(&PinCap::Power));
    let has_gpio = pack
        .pins
        .iter()
        .any(|p| p.capabilities.contains(&PinCap::Gpio));
    if !has_ground {
        errors.push("pins must include at least one Ground pin".to_string());
    }
    if !has_power {
        errors.push("pins must include at least one Power pin".to_string());
    }
    if !has_gpio {
        errors.push("pins must include at least one Gpio pin".to_string());
    }
    errors
}

fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn starter_family_pack_template(family_id: &str) -> McuFamilyPack {
    let lower = family_id.to_ascii_lowercase();
    let (display_name, arch, target_triple, hal, module_pn, module_lcsc, has_usb) =
        if lower.starts_with("nrf52840") {
            (
                "Nordic nRF52840 (Template)".to_string(),
                "arm".to_string(),
                "thumbv7em-none-eabihf".to_string(),
                McuHalConfig {
                    crate_name: "embassy-nrf".to_string(),
                    crate_version: "0.3".to_string(),
                    features: vec!["nrf52840".to_string(), "gpiote".to_string()],
                    executor_crate: "embassy-executor".to_string(),
                    time_driver: "rtc1".to_string(),
                    flasher: "probe-rs".to_string(),
                    output_ext: "elf".to_string(),
                },
                "MDBT50Q-1MV2".to_string(),
                "C511450".to_string(),
                true,
            )
        } else if lower.starts_with("rp2350") || lower.starts_with("rp2040") {
            (
                format!("Raspberry Pi {} (Template)", family_id.to_ascii_uppercase()),
                "arm".to_string(),
                "thumbv8m.main-none-eabihf".to_string(),
                McuHalConfig {
                    crate_name: "embassy-rp".to_string(),
                    crate_version: "0.4".to_string(),
                    features: vec![lower.clone()],
                    executor_crate: "embassy-executor".to_string(),
                    time_driver: "timer".to_string(),
                    flasher: "probe-rs".to_string(),
                    output_ext: "elf".to_string(),
                },
                "RP2350A".to_string(),
                "C2927080".to_string(),
                true,
            )
        } else {
            (
                format!("{} (Custom Embassy Family Pack)", family_id.to_ascii_uppercase()),
                "arm".to_string(),
                "thumbv7em-none-eabihf".to_string(),
                McuHalConfig {
                    crate_name: "embassy-stm32".to_string(),
                    crate_version: "0.2".to_string(),
                    features: vec![lower.clone()],
                    executor_crate: "embassy-executor".to_string(),
                    time_driver: "tim2".to_string(),
                    flasher: "probe-rs".to_string(),
                    output_ext: "elf".to_string(),
                },
                format!("{}-MODULE", family_id.to_ascii_uppercase()),
                "C000000".to_string(),
                false,
            )
        };

    McuFamilyPack {
        family_id: family_id.to_string(),
        display_name,
        arch,
        target_triple,
        hal,
        has_native_usb_console: has_usb,
        cloud_build_supported: false,
        core_templates: vec![CoreTemplateRef {
            template_id: format!("{lower}-core-v1"),
            display_name: format!("{} USB-C + 3.3V LDO Core", family_id.to_ascii_uppercase()),
            module_lcsc_id: module_lcsc,
            module_part_number: module_pn,
            has_usb_c: has_usb,
            reserved_pins: vec!["RESET".to_string()],
            antenna_keepout_edge: Some("north".to_string()),
            notes: Some("Replace placeholder LCSC ID, pin table, and hazards with datasheet values.".to_string()),
        }],
        pins: vec![
            McuPinDef {
                physical_pin: Some(1),
                signal: "GND".to_string(),
                capabilities: vec![PinCap::Ground],
                hazards: Vec::new(),
                aliases: Vec::new(),
                notes: None,
            },
            McuPinDef {
                physical_pin: Some(2),
                signal: "3V3".to_string(),
                capabilities: vec![PinCap::Power],
                hazards: Vec::new(),
                aliases: vec!["VCC".to_string(), "VDD".to_string()],
                notes: None,
            },
            McuPinDef {
                physical_pin: Some(3),
                signal: "RESET".to_string(),
                capabilities: vec![PinCap::Reset],
                hazards: Vec::new(),
                aliases: vec!["NRST".to_string()],
                notes: None,
            },
            McuPinDef {
                physical_pin: Some(4),
                signal: "IO1".to_string(),
                capabilities: vec![
                    PinCap::Gpio,
                    PinCap::Adc,
                    PinCap::Pwm,
                    PinCap::I2cSda,
                    PinCap::Spi,
                    PinCap::Uart,
                ],
                hazards: Vec::new(),
                aliases: vec!["GPIO1".to_string()],
                notes: None,
            },
            McuPinDef {
                physical_pin: Some(5),
                signal: "IO2".to_string(),
                capabilities: vec![
                    PinCap::Gpio,
                    PinCap::Adc,
                    PinCap::Pwm,
                    PinCap::I2cScl,
                    PinCap::Spi,
                    PinCap::Uart,
                ],
                hazards: Vec::new(),
                aliases: vec!["GPIO2".to_string()],
                notes: None,
            },
        ],
    }
}

fn render_pack_readme(pack: &McuFamilyPack) -> String {
    format!(
        "# {} MCU Family Pack\n\n\
         - **Family ID:** `{}`\n\
         - **Target Triple:** `{}`\n\
         - **HAL Crate:** `{}`\n\n\
         ## Next Steps\n\n\
         1. Update `pack.json` with your module's exact `module_lcsc_id`, physical pin numbers,\n\
            capabilities (`Gpio`, `Adc`, `Pwm`, `I2cSda`, `I2cScl`, `Spi`, `Uart`), and `hazards`.\n\
         2. Validate your pack with:\n\n\
         ```bash\n\
         flowctl pcb pack check .\n\
         ```\n",
        pack.display_name, pack.family_id, pack.target_triple, pack.hal.crate_name
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn pack_init_creates_valid_pack_and_check_rejects_broken_pack() {
        let dir = TempDir::new().unwrap();
        run_pcb_pack_init("nrf52840", dir.path(), false).expect("init nrf52840");
        let pack_dir = dir.path().join("nrf52840");
        run_pcb_pack_check(&pack_dir, false).expect("check valid pack");

        // Break core_templates -> pack check must fail
        let pack_file = pack_dir.join("pack.json");
        let mut pack: McuFamilyPack =
            serde_json::from_str(&fs::read_to_string(&pack_file).unwrap()).unwrap();
        pack.core_templates.clear();
        fs::write(&pack_file, serde_json::to_string_pretty(&pack).unwrap()).unwrap();

        let err = run_pcb_pack_check(&pack_dir, false).expect_err("empty core_templates must fail");
        assert!(err.to_string().contains("failed validation"));
    }

    #[test]
    fn load_bundle_builds_validated_board_profile() {
        let dir = TempDir::new().unwrap();
        let bundle_path = dir.path().join("workbench.json");
        fs::write(
            &bundle_path,
            serde_json::to_string_pretty(&json!({
                "board_slug": "smoke-bundle",
                "mcu_family": "esp32s3",
                "form_factor": "compact-50x40",
                "parts": [
                    {
                        "id": "led1",
                        "part_id": "led",
                        "bindings": [
                            { "part_pin": "A", "mcu_signal": "IO4", "role": "GpioOut" },
                            { "part_pin": "K", "mcu_signal": "GND", "role": "Ground" }
                        ]
                    }
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        let (profile, pack) =
            load_profile_from_bundle(&bundle_path, None, None, None).expect("load bundle");
        assert_eq!(profile.board_slug, "smoke-bundle");
        assert_eq!(pack.family_id, "esp32s3");
        assert_eq!(profile.parts.len(), 1);
    }
}
