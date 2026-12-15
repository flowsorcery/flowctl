use crate::client::{ClientError, CompileRequest, CompileResponse, FlsClient};
use crate::commands::project::{
    clone_starter_project, format_wire_reminder, normalize_hsm_name, validate_project_target,
    wire_into_project, ProjectError, ProjectTarget,
};
use base64::Engine;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum CompileFormat {
    #[default]
    Smct,
    Smcb,
}

impl CompileFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Smct => "smct",
            Self::Smcb => "smcb",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CompileError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Client error: {0}")]
    Client(#[from] ClientError),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("--format smcb requires -o/--out <path> (or --json)")]
    MissingOutputPath,
    #[error("server response missing smcb_b64 payload")]
    MissingSmcbPayload,
    #[error("--project and --new-project require --format smct")]
    ProjectRequiresSmct,
    #[error("{0}")]
    Project(#[from] ProjectError),
}

pub struct CompileArgs<'a> {
    pub file: &'a Path,
    pub name: Option<&'a str>,
    pub board: Option<&'a str>,
    pub out: Option<&'a Path>,
    pub svg: Option<&'a Path>,
    pub json: bool,
    pub format: CompileFormat,
    pub project: Option<&'a ProjectTarget>,
}

fn raw_chart_name(args: &CompileArgs<'_>) -> String {
    args.name
        .map(str::to_string)
        .or_else(|| {
            args.file
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "machine".to_string())
}

pub fn preflight_compile(args: &CompileArgs<'_>) -> Result<Option<String>, CompileError> {
    if let Some(target) = args.project {
        if args.format != CompileFormat::Smct {
            return Err(CompileError::ProjectRequiresSmct);
        }
        let normalized = normalize_hsm_name(&raw_chart_name(args))?;
        validate_project_target(target)?;
        return Ok(Some(normalized));
    }

    if args.format == CompileFormat::Smcb && args.out.is_none() && !args.json {
        return Err(CompileError::MissingOutputPath);
    }

    Ok(None)
}

pub fn build_compile_request(args: &CompileArgs<'_>, source: String) -> CompileRequest {
    let name = raw_chart_name(args);

    CompileRequest {
        source,
        name,
        instances: 1,
        log_macro: "defmt".to_string(),
        direction: None,
        theme: None,
        title: None,
        format: Some(args.format.as_str().to_string()),
    }
}

pub fn decode_smcb_output(resp: &CompileResponse) -> Result<Vec<u8>, CompileError> {
    let b64 = resp
        .smcb_b64
        .as_deref()
        .ok_or(CompileError::MissingSmcbPayload)?;
    let bytes = base64::prelude::BASE64_STANDARD.decode(b64)?;
    Ok(bytes)
}

fn write_output_file(path: &Path, bytes: &[u8]) -> Result<(), CompileError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, bytes)?;
    Ok(())
}

pub fn write_compile_outputs(
    resp: &CompileResponse,
    args: &CompileArgs<'_>,
) -> Result<(), CompileError> {
    for warning in &resp.warnings {
        eprintln!("warning: {warning}");
    }

    if args.format == CompileFormat::Smcb && args.out.is_none() && !args.json {
        return Err(CompileError::MissingOutputPath);
    }

    if let Some(out_path) = args.out {
        match args.format {
            CompileFormat::Smcb => {
                let bytes = decode_smcb_output(resp)?;
                write_output_file(out_path, &bytes)?;
                println!("Binary statechart written to {}", out_path.display());
            }
            CompileFormat::Smct => {
                write_output_file(out_path, resp.smct.as_bytes())?;
                println!("Rust module written to {}", out_path.display());
            }
        }
    }

    if let Some(svg_path) = args.svg {
        write_output_file(svg_path, resp.svg.as_bytes())?;
        println!("SVG diagram written to {}", svg_path.display());
    }

    if args.json {
        let json_str = serde_json::to_string_pretty(&resp)?;
        println!("{json_str}");
    } else if args.format == CompileFormat::Smct
        && args.out.is_none()
        && args.svg.is_none()
        && args.project.is_none()
    {
        println!("{}", resp.smct);
    }

    Ok(())
}

pub async fn run_compile(client: &FlsClient, args: CompileArgs<'_>) -> Result<(), CompileError> {
    let normalized_project_name = preflight_compile(&args)?;

    let source = fs::read_to_string(args.file)?;
    let mut req = build_compile_request(&args, source.clone());
    if let Some(ref norm) = normalized_project_name {
        req.name = norm.clone();
    }
    let resp = client.compile(&req).await?;
    write_compile_outputs(&resp, &args)?;

    if let Some(target) = args.project {
        let project_dir = match target {
            ProjectTarget::Existing(dir) => dir.as_path(),
            ProjectTarget::New { dir, repo } => {
                clone_starter_project(repo, dir)?;
                dir.as_path()
            }
        };
        let chart_name = normalized_project_name
            .as_deref()
            .unwrap_or(req.name.as_str());
        let report = wire_into_project(project_dir, args.file, &source, &resp, chart_name)?;
        let reminder = format_wire_reminder(&report);
        if args.json {
            eprint!("{reminder}");
        } else {
            print!("{reminder}");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_args_format_smcb_decodes_b64_and_writes_raw_bytes() {
        let manifest_toml = include_str!("../../Cargo.toml");
        assert!(
            !manifest_toml.contains("fls-hsmc")
                && !manifest_toml.contains("fls-ota")
                && !manifest_toml.contains("rune"),
            "flowctl must stay a thin HTTP client with zero compiler/OTA/rune deps"
        );

        let raw_smcb = b"SMCB\x02\x00\x00\x00\xde\xad\xbe\xef".to_vec();
        let resp = CompileResponse {
            smct: String::new(),
            svg: String::new(),
            states: vec![],
            events: vec![],
            guards: vec![],
            slots: vec![],
            warnings: vec![],
            smcb_b64: Some(base64::prelude::BASE64_STANDARD.encode(&raw_smcb)),
        };

        let decoded = decode_smcb_output(&resp).expect("decode smcb_b64");
        assert_eq!(decoded, raw_smcb);

        let dir = tempfile::tempdir().unwrap();
        let out_path = dir.path().join("blink.smcb");
        let args = CompileArgs {
            file: Path::new("blink.smc"),
            name: Some("blink"),
            board: None,
            out: Some(&out_path),
            svg: None,
            json: false,
            format: CompileFormat::Smcb,
            project: None,
        };
        let req = build_compile_request(&args, "initial; Off; initial => Off;".to_string());
        assert_eq!(req.format.as_deref(), Some("smcb"));

        write_compile_outputs(&resp, &args).expect("write smcb output");
        let written = fs::read(&out_path).unwrap();
        assert_eq!(written, raw_smcb);
        assert_eq!(&written[0..4], b"SMCB");
    }

    #[test]
    fn compile_args_format_smcb_requires_out_without_json() {
        let resp = CompileResponse {
            smct: String::new(),
            svg: String::new(),
            states: vec![],
            events: vec![],
            guards: vec![],
            slots: vec![],
            warnings: vec![],
            smcb_b64: Some(base64::prelude::BASE64_STANDARD.encode(b"SMCB\x02\x00\x00\x00")),
        };

        let no_out_args = CompileArgs {
            file: Path::new("blink.smc"),
            name: None,
            board: None,
            out: None,
            svg: None,
            json: false,
            format: CompileFormat::Smcb,
            project: None,
        };
        let err = write_compile_outputs(&resp, &no_out_args)
            .expect_err("format=smcb without -o or --json must refuse cleanly");
        assert!(matches!(err, CompileError::MissingOutputPath));

        let json_args = CompileArgs {
            json: true,
            ..no_out_args
        };
        write_compile_outputs(&resp, &json_args)
            .expect("format=smcb with --json should allow omitting -o");
    }

    #[test]
    fn compile_rejects_smcb_with_project_flag() {
        let dir = tempfile::tempdir().unwrap();
        let target = crate::commands::project::ProjectTarget::Existing(dir.path().to_path_buf());
        let args = CompileArgs {
            file: Path::new("alerter.smc"),
            name: Some("alerter"),
            board: None,
            out: Some(Path::new("out.smcb")),
            svg: None,
            json: false,
            format: CompileFormat::Smcb,
            project: Some(&target),
        };
        let err = preflight_compile(&args).expect_err("smcb + --project must fail preflight");
        assert!(matches!(err, CompileError::ProjectRequiresSmct));
    }

    #[test]
    fn compile_project_preflight_validates_before_network_call() {
        let empty = tempfile::tempdir().unwrap();
        let bad_target =
            crate::commands::project::ProjectTarget::Existing(empty.path().to_path_buf());
        let bad_dir_args = CompileArgs {
            file: Path::new("alerter.smc"),
            name: None,
            board: None,
            out: None,
            svg: None,
            json: false,
            format: CompileFormat::Smct,
            project: Some(&bad_target),
        };
        let err = preflight_compile(&bad_dir_args).expect_err("non-starter dir must fail");
        assert!(matches!(
            err,
            CompileError::Project(crate::commands::project::ProjectError::NotAStarterProject { .. })
        ));

        let fresh_parent = tempfile::tempdir().unwrap();
        let fresh_target = crate::commands::project::ProjectTarget::New {
            dir: fresh_parent.path().join("new_app"),
            repo: crate::commands::project::DEFAULT_STARTER_REPO.to_string(),
        };
        let bad_name_args = CompileArgs {
            file: Path::new("match.smc"),
            name: None,
            board: None,
            out: None,
            svg: None,
            json: false,
            format: CompileFormat::Smct,
            project: Some(&fresh_target),
        };
        let err = preflight_compile(&bad_name_args).expect_err("keyword name must fail");
        assert!(matches!(
            err,
            CompileError::Project(crate::commands::project::ProjectError::InvalidName(_))
        ));
    }
}
