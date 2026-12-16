use std::fs;
use std::path::{Path, PathBuf};

use fls_pcb::{
    GenerationProgress, KiCadRuntime, PcbError, check_kicad_doctor, emit_generated_pins_rs,
    extract_kicad_netlist, generate_kicad_board, lookup_lcsc_ids, search_lcsc,
};
use fls_pcb_core::{
    BoardProfile, CoreTemplateRef, FormFactor, LogicalNet, McuFamilyPack, McuHalConfig, McuPinDef,
    PcbCoreError, PinCap, ProfileViolation, WorkbenchPartInput, builtin_family_pack, fork_revision,
    load_family_pack_json, profile_from_workbench_wiring, sync_profile_from_kicad_netlist,
    verify_kicad_netlist_matches_profile,
};
use serde::Deserialize;
use serde_json::json;

const JLCPCB_QUOTE_URL: &str = "https://cart.jlcpcb.com/quote";

/// Install instructions printed when KiCad 10 or Freerouting CLI is unavailable.
const KICAD_INSTALL_INSTRUCTIONS: &str = "\
How to install KiCad 10.0.9 + Freerouting v2.6.0 for local PCB builds:
  1. Install KiCad 10.0.9:
     - Download kicad-10.0.9-x86_64.AppImage to ~/bin/kicad-10.0.9-x86_64.AppImage (chmod +x),
     - OR extract KiCad 10.0.9 to /opt/kicad-10 (or pass --kicad-dir <DIR> / set FLS_KICAD_DIR),
     - OR pass --kicad-appimage <PATH> / set FLS_KICAD_APPIMAGE=<PATH>,
     - OR ensure KiCad 10 `kicad-cli` and `python3.11` (with `pcbnew`) are on your PATH.
  2. Install standalone Freerouting v2.6.0 CLI (`freerouting-cli`) to /usr/local/bin/freerouting-cli,
     add it to PATH, or pass --freerouting-bin <PATH> / set FLS_FREEROUTING_BIN=<PATH>.
  3. Re-run `flowctl pcb doctor` to verify KiCad 10 + Freerouting readiness.";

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

/// Optional CLI overrides for KiCad 10 + Freerouting runtime discovery.
#[derive(Debug, Clone, Copy, Default)]
pub struct KiCadRuntimeOverrides<'a> {
    pub kicad_dir: Option<&'a Path>,
    pub kicad_appimage: Option<&'a Path>,
    pub freerouting_bin: Option<&'a Path>,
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

/// Discovers the KiCad 10 + Freerouting runtime, applying explicit CLI overrides over env/auto-discovery.
pub fn discover_kicad_runtime(
    overrides: KiCadRuntimeOverrides<'_>,
) -> Result<KiCadRuntime, PcbError> {
    let dir_override = overrides.kicad_dir.filter(|p| !p.as_os_str().is_empty());
    let app_override = overrides.kicad_appimage.filter(|p| !p.as_os_str().is_empty());
    let fr_override = overrides.freerouting_bin.filter(|p| !p.as_os_str().is_empty());

    if dir_override.is_some() && app_override.is_some() {
        return Err(PcbError::InvalidArgument(
            "specify at most one of --kicad-dir or --kicad-appimage".to_string(),
        ));
    }

    KiCadRuntime::discover_with(|key| match key {
        "FLS_KICAD_DIR" => {
            if let Some(dir) = dir_override {
                Some(dir.as_os_str().to_os_string())
            } else if app_override.is_some() {
                None
            } else {
                std::env::var_os(key)
            }
        }
        "FLS_KICAD_APPIMAGE" => {
            if let Some(app) = app_override {
                Some(app.as_os_str().to_os_string())
            } else if dir_override.is_some() {
                None
            } else {
                std::env::var_os(key)
            }
        }
        "FLS_FREEROUTING_BIN" => {
            if let Some(fr) = fr_override {
                Some(fr.as_os_str().to_os_string())
            } else {
                std::env::var_os(key)
            }
        }
        _ => std::env::var_os(key),
    })
}

/// Checks KiCad 10 (`kicad-cli`, `pcbnew`, stock symbols) and Freerouting CLI readiness.
pub fn run_pcb_doctor(
    overrides: KiCadRuntimeOverrides<'_>,
    json_out: bool,
) -> Result<(), PcbCommandError> {
    let runtime = match discover_kicad_runtime(overrides) {
        Ok(rt) => rt,
        Err(err) => {
            emit_doctor_failure(json_out, &err);
            return Err(PcbCommandError::Message(format!(
                "KiCad 10 + Freerouting doctor failed: {err}"
            )));
        }
    };

    let report = match check_kicad_doctor(&runtime) {
        Ok(report) => report,
        Err(err) => {
            emit_doctor_failure(json_out, &err);
            return Err(PcbCommandError::Message(format!(
                "KiCad 10 + Freerouting doctor failed: {err}"
            )));
        }
    };

    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "KiCad CLI Version:  {}",
            report.kicad_version.as_deref().unwrap_or("unknown")
        );
        println!(
            "pcbnew Version:     {}",
            report.pcbnew_version.as_deref().unwrap_or("unknown")
        );
        println!(
            "Specctra DSN/SES:   dsn={}, ses={}",
            report.has_specctra_dsn, report.has_specctra_ses
        );
        println!(
            "Freerouting CLI:    {} ({})",
            report.freerouting_version.as_deref().unwrap_or("not ready"),
            runtime.freerouting_bin().display()
        );
        println!(
            "Stock Data Home:    {}",
            report
                .stock_data_home
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "missing".to_string())
        );
        println!("Ready:              {}", report.ready);
        if let Some(ref diag) = report.diagnostic {
            eprintln!("\nDiagnostic: {diag}\n\n{KICAD_INSTALL_INSTRUCTIONS}");
        }
    }

    if !report.ready {
        return Err(PcbCommandError::Message(
            report
                .diagnostic
                .unwrap_or_else(|| "KiCad 10 + Freerouting runtime is not ready".to_string()),
        ));
    }

    Ok(())
}

fn emit_doctor_failure(json_out: bool, err: &PcbError) {
    if json_out {
        if let Ok(text) = serde_json::to_string_pretty(&json!({
            "ready": false,
            "error": err.to_string(),
            "instructions": KICAD_INSTALL_INSTRUCTIONS,
        })) {
            println!("{text}");
        }
    } else {
        eprintln!("KiCad 10 / Freerouting check failed: {err}\n\n{KICAD_INSTALL_INSTRUCTIONS}");
    }
}

/// Searches LCSC or resolves exact `C...` LCSC IDs via live LCSC / JLCPCB endpoints.
pub fn run_pcb_lcsc(
    query: Option<&str>,
    ids: &[String],
    basic_only: bool,
    json_out: bool,
) -> Result<(), PcbCommandError> {
    let mut results = if !ids.is_empty() {
        lookup_lcsc_ids(ids, basic_only)?
    } else if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        search_lcsc(q, basic_only)?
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
        "{:<10} {:<14} {:<10} {:<16} {:<24} NAME",
        "LCSC ID", "JLCPCB CLASS", "STOCK", "PACKAGE", "MPN"
    );
    println!("{}", "-".repeat(90));
    for part in results {
        let class_str = if part.is_basic_part {
            "Basic Part"
        } else {
            part.jlcpcb_part_class.as_deref().unwrap_or("Extended")
        };
        let stock_str = part
            .stock
            .map(|s| s.to_string())
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{:<10} {:<14} {:<10} {:<16} {:<24} {}",
            part.lcsc_id,
            class_str,
            stock_str,
            part.package.as_deref().unwrap_or("-"),
            part.mpn.as_deref().unwrap_or("-"),
            part.name
        );
    }
    Ok(())
}

/// Arguments for [`run_pcb_generate`].
pub struct GenerateArgs<'a> {
    pub overrides: KiCadRuntimeOverrides<'a>,
    pub profile: Option<&'a Path>,
    pub bundle: Option<&'a Path>,
    pub out_dir: &'a Path,
    pub pack_path: Option<&'a Path>,
    pub starter_dir: Option<&'a Path>,
    pub board_slug: Option<&'a str>,
    pub family_override: Option<&'a str>,
    pub json: bool,
}

/// Generates KiCad 10 schematic, Freerouting-routed PCB, ERC/DRC, Gerber/BOM/PnP/PNGs, `.flsboard.json`, and `generated_pins.rs`.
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

    let runtime = discover_kicad_runtime(args.overrides).map_err(map_pcb_err)?;
    let json_mode = args.json;
    let output = generate_kicad_board(&runtime, &profile, &pack, args.out_dir, |stage| {
        let line = format_progress_stage(stage);
        if json_mode {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    })
    .map_err(map_pcb_err)?;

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

    let quote_url = output
        .jlcpcb_quote_url
        .as_deref()
        .unwrap_or(JLCPCB_QUOTE_URL);

    if args.json {
        let payload = build_generate_json_value(
            &output,
            &out_profile_path,
            &out_pins_path,
            starter_pins_path.as_deref(),
            quote_url,
        );
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        for line in format_generate_summary_lines(
            &output,
            &out_profile_path,
            &out_pins_path,
            starter_pins_path.as_deref(),
            quote_url,
        ) {
            println!("{line}");
        }
        if let Some(warning) = format_unverified_cpl_warning(&output.unverified_cpl_parts) {
            eprintln!("{warning}");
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
    pub overrides: KiCadRuntimeOverrides<'a>,
    pub profile_path: &'a Path,
    pub project_path: &'a Path,
    pub out_path: Option<&'a Path>,
    pub pack_path: Option<&'a Path>,
    pub starter_dir: Option<&'a Path>,
    pub json: bool,
}

/// Synchronizes a `.flsboard.json` profile (and optional `starter-dir` pins) from a KiCad 10 project, `.kicad_sch`, or `.net` file.
pub fn run_pcb_sync(args: SyncArgs<'_>) -> Result<(), PcbCommandError> {
    let profile = read_board_profile(args.profile_path)?;
    let pack = resolve_family_pack(&profile.mcu_family, args.pack_path)?;
    let netlist_text = read_kicad_netlist_source(args.overrides, args.project_path)?;

    let report = sync_profile_from_kicad_netlist(&profile, &pack, &netlist_text)?;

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

/// Verifies that a KiCad 10 project, `.kicad_sch`, or `.net` file matches a `.flsboard.json` profile, exiting non-zero with exact pin diffs on mismatch.
pub fn run_pcb_verify(
    overrides: KiCadRuntimeOverrides<'_>,
    profile_path: &Path,
    project_path: &Path,
    pack_path: Option<&Path>,
    json_out: bool,
) -> Result<(), PcbCommandError> {
    let profile = read_board_profile(profile_path)?;
    let pack = resolve_family_pack(&profile.mcu_family, pack_path)?;
    let netlist_text = read_kicad_netlist_source(overrides, project_path)?;

    match verify_kicad_netlist_matches_profile(&profile, &pack, &netlist_text) {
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
                    eprintln!("  - {mismatch}");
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

fn read_kicad_netlist_source(
    overrides: KiCadRuntimeOverrides<'_>,
    project_path: &Path,
) -> Result<String, PcbCommandError> {
    if project_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("net"))
    {
        return Ok(fs::read_to_string(project_path)?);
    }

    if !project_path.exists() {
        return Err(PcbCommandError::Pcb(PcbError::MissingArtifact(format!(
            "KiCad project, schematic, or netlist path does not exist: {}",
            project_path.display()
        ))));
    }

    let runtime = discover_kicad_runtime(overrides).map_err(map_pcb_err)?;
    extract_kicad_netlist(&runtime, project_path).map_err(map_pcb_err)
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

fn build_generate_json_value(
    output: &fls_pcb::GenerationOutput,
    out_profile_path: &Path,
    out_pins_path: &Path,
    starter_pins_path: Option<&Path>,
    quote_url: &str,
) -> serde_json::Value {
    json!({
        "board_slug": output.updated_profile.board_slug,
        "revision": output.updated_profile.revision,
        "netlist_sha256": output.updated_profile.eda.netlist_sha256,
        "erc_passed": output.erc_passed,
        "pcb_drc_passed": output.pcb_drc_passed,
        "profile_path": out_profile_path,
        "generated_pins_path": out_pins_path,
        "starter_generated_pins_path": starter_pins_path,
        "kicad_project_dir": output.project_dir,
        "kicad_project_zip": output.kicad_project_zip,
        "gerber_zip": output.gerber_zip,
        "bom_csv": output.bom_csv,
        "pnp_csv": output.pnp_csv,
        "sch_svg": output.sch_svg,
        "sch_png": output.sch_png,
        "pcb_png": output.pcb_png,
        "pcb_bottom_png": output.pcb_bottom_png,
        "bom_summary": &output.updated_profile.bom_summary,
        "jlcpcb_quote_url": quote_url,
        "unverified_cpl_parts": output.unverified_cpl_parts,
    })
}

fn format_generate_summary_lines(
    output: &fls_pcb::GenerationOutput,
    out_profile_path: &Path,
    out_pins_path: &Path,
    starter_pins_path: Option<&Path>,
    quote_url: &str,
) -> Vec<String> {
    let bom = &output.updated_profile.bom_summary;
    let mut lines = vec![
        format!(
            "\nGenerated {} ({}) [netlist sha256: {}]",
            output.updated_profile.board_slug,
            output.updated_profile.revision,
            output.updated_profile.eda.netlist_sha256
        ),
        format!("  Profile:         {}", out_profile_path.display()),
        format!("  Pin bindings:    {}", out_pins_path.display()),
    ];
    if let Some(sp) = starter_pins_path {
        lines.push(format!("  Starter pins:    {}", sp.display()));
    }
    lines.extend([
        format!("  KiCad Project:   {}", output.project_dir.display()),
        format!("  Project ZIP:     {}", output.kicad_project_zip.display()),
        format!("  Gerber ZIP:      {}", output.gerber_zip.display()),
        format!("  BOM CSV:         {}", output.bom_csv.display()),
        format!("  PnP CSV:         {}", output.pnp_csv.display()),
        format!("  Schematic SVG:   {}", output.sch_svg.display()),
        format!("  Schematic PNG:   {}", output.sch_png.display()),
        format!("  PCB Top PNG:     {}", output.pcb_png.display()),
        format!("  PCB Bottom PNG:  {}", output.pcb_bottom_png.display()),
        format!(
            "  BOM Summary:     {} total | {} Basic | {} Extended (unique) | {} DNP | Feeder fee: ${:.2}",
            bom.total_parts,
            bom.basic_count,
            bom.extended_unique_count,
            bom.dnp_count,
            bom.estimated_feeder_fee_usd
        ),
        format!("  JLCPCB Quote:    {quote_url}"),
    ]);
    lines
}

fn format_unverified_cpl_warning(unverified_cpl_parts: &[String]) -> Option<String> {
    if unverified_cpl_parts.is_empty() {
        return None;
    }
    Some(format!(
        "warning: cpl_rotation_verified: false for {} part(s) — verify orientation in JLCPCB 3D PCBA viewer: {}",
        unverified_cpl_parts.len(),
        unverified_cpl_parts.join(", ")
    ))
}

fn map_pcb_err(err: PcbError) -> PcbCommandError {
    match err {
        PcbError::BinaryNotFound(msg) => {
            PcbCommandError::Message(format!("{msg}\n\n{KICAD_INSTALL_INSTRUCTIONS}"))
        }
        PcbError::CliSpawn { binary, source } => PcbCommandError::Message(format!(
            "Failed to launch tool binary '{}': {source}\n\n{KICAD_INSTALL_INSTRUCTIONS}",
            binary.display()
        )),
        other => PcbCommandError::Pcb(other),
    }
}

fn format_progress_stage(stage: GenerationProgress) -> &'static str {
    match stage {
        GenerationProgress::ResolvingLcsc => "[1/6] Resolving LCSC parts...",
        GenerationProgress::BuildingSchematic => "[2/6] Building KiCad 10 schematic...",
        GenerationProgress::SchematicDrc => "[3/6] Running KiCad schematic ERC & netlist parity...",
        GenerationProgress::PcbLayoutAndRoute => {
            "[4/6] Packing courtyards & routing PCB with Freerouting..."
        }
        GenerationProgress::PcbDrc => "[5/6] Running KiCad PCB DRC...",
        GenerationProgress::Exporting => {
            "[6/6] Exporting Gerber, BOM, PnP, renders, and project ZIP..."
        }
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
            kicad_symbol: None,
            kicad_footprint: None,
            has_usb_c: has_usb,
            reserved_pins: vec!["RESET".to_string()],
            antenna_keepout_edge: Some("north".to_string()),
            notes: Some(
                "Replace placeholder LCSC ID, pin table, and hazards with datasheet values."
                    .to_string(),
            ),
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

    #[test]
    fn discover_kicad_runtime_rejects_conflicting_dir_and_appimage() {
        let err = discover_kicad_runtime(KiCadRuntimeOverrides {
            kicad_dir: Some(Path::new("/opt/kicad-10")),
            kicad_appimage: Some(Path::new("/tmp/kicad.AppImage")),
            freerouting_bin: None,
        })
        .expect_err("both --kicad-dir and --kicad-appimage must be rejected");
        assert!(err.to_string().contains("--kicad-dir"));
    }

    #[test]
    fn generate_summary_includes_all_artifacts_quote_url_and_cpl_warnings() {
        let pack = builtin_family_pack("esp32s3").expect("esp32s3 pack");
        let profile = profile_from_workbench_wiring(
            "smoke-gen",
            &pack,
            FormFactor::Compact50x40,
            &[],
            &[],
        )
        .expect("profile");
        let out_dir = Path::new("/tmp/pcb-out");
        let output = fls_pcb::GenerationOutput {
            updated_profile: profile,
            project_dir: out_dir.join("smoke-gen-r1"),
            kicad_project_zip: out_dir.join("kicad_project.zip"),
            gerber_zip: out_dir.join("gerber.zip"),
            bom_csv: out_dir.join("bom.csv"),
            pnp_csv: out_dir.join("pnp.csv"),
            netlist_text: String::new(),
            sch_svg: out_dir.join("schematic.svg"),
            sch_png: out_dir.join("schematic.png"),
            pcb_png: out_dir.join("pcb.png"),
            pcb_bottom_png: out_dir.join("pcb-bottom.png"),
            erc_passed: true,
            pcb_drc_passed: true,
            jlcpcb_quote_url: Some(JLCPCB_QUOTE_URL.to_string()),
            unverified_cpl_parts: vec!["U2 (C123456)".to_string()],
        };

        let summary = format_generate_summary_lines(
            &output,
            &out_dir.join("board.flsboard.json"),
            &out_dir.join("generated_pins.rs"),
            None,
            JLCPCB_QUOTE_URL,
        )
        .join("\n");
        for expected in [
            "kicad_project.zip",
            "gerber.zip",
            "bom.csv",
            "pnp.csv",
            "schematic.svg",
            "schematic.png",
            "pcb.png",
            "pcb-bottom.png",
            "https://cart.jlcpcb.com/quote",
        ] {
            assert!(
                summary.contains(expected),
                "expected '{expected}' in generate summary:\n{summary}"
            );
        }

        let warning = format_unverified_cpl_warning(&output.unverified_cpl_parts)
            .expect("expected warning for unverified CPL part");
        assert!(warning.contains("cpl_rotation_verified: false"));
        assert!(warning.contains("U2 (C123456)"));
        assert!(format_unverified_cpl_warning(&[]).is_none());

        let json_val = build_generate_json_value(
            &output,
            &out_dir.join("board.flsboard.json"),
            &out_dir.join("generated_pins.rs"),
            None,
            JLCPCB_QUOTE_URL,
        );
        assert_eq!(json_val["jlcpcb_quote_url"], "https://cart.jlcpcb.com/quote");
        assert_eq!(json_val["unverified_cpl_parts"][0], "U2 (C123456)");
        assert!(
            json_val["pcb_bottom_png"]
                .as_str()
                .unwrap()
                .ends_with("pcb-bottom.png")
        );
    }
}
