use crate::client::CompileResponse;
use std::path::{Path, PathBuf};

pub const DEFAULT_STARTER_REPO: &str = "https://github.com/flowsorcery/fls-starter.git";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectTarget {
    Existing(PathBuf),
    New { dir: PathBuf, repo: String },
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("invalid state machine name '{0}': must be a valid Rust identifier (e.g. 'alerter' or 'my_pump')")]
    InvalidName(String),
    #[error("'{dir}' is not an fls-starter project (missing {missing})")]
    NotAStarterProject { dir: PathBuf, missing: &'static str },
    #[error("target directory '{0}' already exists and is not empty")]
    TargetDirNotEmpty(PathBuf),
    #[error("failed to clone fls-starter repository: {0}")]
    GitCloneFailed(String),
    #[error("could not find insertion anchor ({anchor}) in {}", file.display())]
    MissingAnchor { file: PathBuf, anchor: &'static str },
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartMeta {
    pub name: String,
    pub pascal_name: String,
    pub const_name: String,
    pub events: Vec<String>,
    pub actions: Vec<String>,
    pub action_variants: Vec<(String, String)>,
    pub slots: Vec<String>,
    pub guards: Vec<String>,
    pub has_after_timers: bool,
}

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
    "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
    "mut", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "try", "typeof", "unsized", "virtual", "yield", "gen",
];

pub fn normalize_hsm_name(raw: &str) -> Result<String, ProjectError> {
    let normalized = raw.trim().to_ascii_lowercase().replace('-', "_");
    let mut chars = normalized.chars();
    let Some(first) = chars.next() else {
        return Err(ProjectError::InvalidName(raw.to_string()));
    };
    if !(first.is_ascii_lowercase() || first == '_') {
        return Err(ProjectError::InvalidName(raw.to_string()));
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(ProjectError::InvalidName(raw.to_string()));
    }
    if normalized == "_"
        || normalized == "messages"
        || RUST_KEYWORDS.contains(&normalized.as_str())
    {
        return Err(ProjectError::InvalidName(raw.to_string()));
    }
    Ok(normalized)
}

pub fn to_pascal_case(raw: &str) -> String {
    let mut out = String::new();
    for part in raw.split(|c: char| !c.is_ascii_alphanumeric()) {
        if part.is_empty() {
            continue;
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            for ch in chars {
                out.push(ch.to_ascii_lowercase());
            }
        }
    }
    if out.is_empty() {
        out.push_str("Action");
    } else if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert_str(0, "Action");
    } else if out == "Self" {
        out.push_str("Action");
    }
    out
}

fn extract_const_str_slice(smct: &str, const_name: &str) -> Vec<String> {
    let needle = format!("pub const {const_name}: &[&str] = &[");
    let Some(start) = smct.find(&needle) else {
        return Vec::new();
    };
    let rest = &smct[start + needle.len()..];
    let mut values = Vec::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b']' => break,
            b'"' => {
                i += 1;
                let mut s = String::new();
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 1;
                        match bytes[i] {
                            b'n' => s.push('\n'),
                            b'r' => s.push('\r'),
                            b't' => s.push('\t'),
                            b'\\' => s.push('\\'),
                            b'"' => s.push('"'),
                            other => s.push(other as char),
                        }
                        i += 1;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        let ch = rest[i..].chars().next().unwrap();
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                values.push(s);
            }
            _ => i += 1,
        }
    }
    values
}

fn has_after_event(smct: &str) -> bool {
    let Some(start) = smct.find("pub enum HsmEvent") else {
        return false;
    };
    let rest = &smct[start..];
    let Some(end) = rest.find('}') else {
        return false;
    };
    rest[..end].contains("__After")
}

fn build_action_variants(actions: &[String]) -> Vec<(String, String)> {
    let mut seen: Vec<String> = Vec::new();
    let mut pairs = Vec::with_capacity(actions.len());
    for action in actions {
        let base = to_pascal_case(action);
        let mut candidate = base.clone();
        let mut suffix = 2usize;
        while seen.contains(&candidate) {
            candidate = format!("{base}{suffix}");
            suffix += 1;
        }
        seen.push(candidate.clone());
        pairs.push((action.clone(), candidate));
    }
    pairs
}

pub fn extract_chart_meta(name: &str, resp: &CompileResponse) -> Result<ChartMeta, ProjectError> {
    let norm = normalize_hsm_name(name)?;
    let pascal_name = to_pascal_case(&norm);
    let const_name = norm.to_ascii_uppercase();

    let events = if resp.events.is_empty() {
        extract_const_str_slice(&resp.smct, "EVENTS")
    } else {
        resp.events.clone()
    };
    let guards = if resp.guards.is_empty() {
        extract_const_str_slice(&resp.smct, "GUARDS")
    } else {
        resp.guards.clone()
    };
    let slots = if resp.slots.is_empty() {
        extract_const_str_slice(&resp.smct, "SLOTS")
    } else {
        resp.slots.clone()
    };
    let actions = extract_const_str_slice(&resp.smct, "ACTIONS");
    let action_variants = build_action_variants(&actions);
    let has_after_timers = has_after_event(&resp.smct);

    Ok(ChartMeta {
        name: norm,
        pascal_name,
        const_name,
        events,
        actions,
        action_variants,
        slots,
        guards,
        has_after_timers,
    })
}

pub fn validate_project_target(target: &ProjectTarget) -> Result<(), ProjectError> {
    match target {
        ProjectTarget::Existing(dir) => {
            if !dir.is_dir() {
                return Err(ProjectError::NotAStarterProject {
                    dir: dir.clone(),
                    missing: "project directory",
                });
            }
            if !dir.join("smc").is_dir() {
                return Err(ProjectError::NotAStarterProject {
                    dir: dir.clone(),
                    missing: "smc/",
                });
            }
            for rel in ["actors/src/lib.rs", "actors/src/messages.rs", "app/src/main.rs"] {
                if !dir.join(rel).is_file() {
                    return Err(ProjectError::NotAStarterProject {
                        dir: dir.clone(),
                        missing: rel,
                    });
                }
            }
            Ok(())
        }
        ProjectTarget::New { dir, .. } => {
            if dir.exists() {
                if !dir.is_dir() {
                    return Err(ProjectError::TargetDirNotEmpty(dir.clone()));
                }
                if std::fs::read_dir(dir)?.next().is_some() {
                    return Err(ProjectError::TargetDirNotEmpty(dir.clone()));
                }
            }
            Ok(())
        }
    }
}

pub fn clone_starter_project(repo: &str, dest: &Path) -> Result<(), ProjectError> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("clone");
    if repo.contains("://") || repo.contains('@') {
        cmd.args(["--depth", "1"]);
    }
    cmd.arg(repo).arg(dest);

    let output = cmd.output().map_err(|e| {
        ProjectError::GitCloneFailed(format!("failed to invoke git: {e}"))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ProjectError::GitCloneFailed(if stderr.is_empty() {
            format!("git clone exited with {}", output.status)
        } else {
            stderr
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn resp_with_smct(smct: &str) -> CompileResponse {
        CompileResponse {
            smct: smct.to_string(),
            svg: String::new(),
            states: vec!["Quiet".into()],
            events: vec!["fault_detected".into(), "fault_cleared".into()],
            guards: vec![],
            slots: vec![],
            warnings: vec![],
            smcb_b64: None,
        }
    }

    #[test]
    fn normalize_hsm_name_accepts_snake_and_converts_hyphens() {
        assert_eq!(normalize_hsm_name("my-pump").unwrap(), "my_pump");
        assert_eq!(normalize_hsm_name("Alerter").unwrap(), "alerter");
        assert_eq!(normalize_hsm_name("sensor_2").unwrap(), "sensor_2");
    }

    #[test]
    fn normalize_hsm_name_rejects_invalid_and_keywords() {
        for bad in ["", "1pump", "match", "type", "self", "messages", "bad/name", "a.b"] {
            let err = normalize_hsm_name(bad).expect_err(&format!("should reject '{bad}'"));
            assert!(matches!(err, ProjectError::InvalidName(_)), "bad='{bad}' err={err:?}");
        }
    }

    #[test]
    fn extract_chart_meta_parses_actions_timers_and_deduplicates_variants() {
        let smct = r#"
pub const STATES: &[&str] = &["Quiet", "Active.Warning"];
pub const EVENTS: &[&str] = &["fault_detected", "fault_cleared"];
pub const GUARDS: &[&str] = &[];
pub const ACTIONS: &[&str] = &["alert_chirp", "self", "alert-chirp"];
pub const SLOTS: &[&str] = &[];

pub enum HsmEvent {
    FaultDetected,
    FaultCleared,
    __After,
}
"#;
        let resp = resp_with_smct(smct);
        let meta = extract_chart_meta("my-alerter", &resp).expect("extract meta");
        assert_eq!(meta.name, "my_alerter");
        assert_eq!(meta.pascal_name, "MyAlerter");
        assert_eq!(meta.const_name, "MY_ALERTER");
        assert_eq!(meta.actions, vec!["alert_chirp", "self", "alert-chirp"]);
        assert_eq!(
            meta.action_variants,
            vec![
                ("alert_chirp".to_string(), "AlertChirp".to_string()),
                ("self".to_string(), "SelfAction".to_string()),
                ("alert-chirp".to_string(), "AlertChirp2".to_string()),
            ]
        );
        assert!(meta.has_after_timers);

        let no_timer_smct = r#"
pub const STATES: &[&str] = &["Idle"];
pub const EVENTS: &[&str] = &["ping"];
pub const GUARDS: &[&str] = &["armed"];
pub const ACTIONS: &[&str] = &[];
pub const SLOTS: &[&str] = &["threshold"];

pub enum HsmEvent {
    Ping,
}
"#;
        let mut bare_resp = resp_with_smct(no_timer_smct);
        bare_resp.events.clear();
        let meta2 = extract_chart_meta("pulse", &bare_resp).expect("extract bare meta");
        assert!(meta2.actions.is_empty());
        assert!(meta2.action_variants.is_empty());
        assert!(!meta2.has_after_timers);
        assert_eq!(meta2.events, vec!["ping"]);
        assert_eq!(meta2.guards, vec!["armed"]);
        assert_eq!(meta2.slots, vec!["threshold"]);
    }

    #[test]
    fn validate_project_target_checks_existing_and_new_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let err = validate_project_target(&ProjectTarget::Existing(dir.path().to_path_buf()))
            .expect_err("empty dir is not a starter project");
        assert!(matches!(err, ProjectError::NotAStarterProject { .. }));

        // Empty dir is valid for --new-project
        validate_project_target(&ProjectTarget::New {
            dir: dir.path().to_path_buf(),
            repo: DEFAULT_STARTER_REPO.to_string(),
        })
        .expect("empty dir allowed for --new-project");

        // Non-existent subdir is valid for --new-project
        validate_project_target(&ProjectTarget::New {
            dir: dir.path().join("fresh"),
            repo: DEFAULT_STARTER_REPO.to_string(),
        })
        .expect("non-existent dir allowed for --new-project");

        // Populate minimal starter layout
        fs::create_dir_all(dir.path().join("smc")).unwrap();
        fs::create_dir_all(dir.path().join("actors/src")).unwrap();
        fs::create_dir_all(dir.path().join("app/src")).unwrap();
        fs::write(dir.path().join("actors/src/lib.rs"), "").unwrap();
        fs::write(dir.path().join("actors/src/messages.rs"), "").unwrap();
        fs::write(dir.path().join("app/src/main.rs"), "").unwrap();

        validate_project_target(&ProjectTarget::Existing(dir.path().to_path_buf()))
            .expect("valid starter layout");

        let err = validate_project_target(&ProjectTarget::New {
            dir: dir.path().to_path_buf(),
            repo: DEFAULT_STARTER_REPO.to_string(),
        })
        .expect_err("non-empty dir rejected for --new-project");
        assert!(matches!(err, ProjectError::TargetDirNotEmpty(_)));
    }

    #[test]
    fn clone_starter_project_clones_local_git_repo() {
        let src = tempfile::tempdir().unwrap();
        fs::write(src.path().join("README.md"), "starter fixture\n").unwrap();
        for args in [
            vec!["init"],
            vec!["config", "user.email", "test@example.com"],
            vec!["config", "user.name", "Test"],
            vec!["add", "."],
            vec!["commit", "-m", "init"],
        ] {
            let out = Command::new("git")
                .args(&args)
                .current_dir(src.path())
                .output()
                .expect("run git");
            assert!(out.status.success(), "git {:?} failed: {:?}", args, out);
        }

        let dest_parent = tempfile::tempdir().unwrap();
        let dest = dest_parent.path().join("cloned");
        clone_starter_project(src.path().to_str().unwrap(), &dest).expect("clone local repo");
        assert_eq!(
            fs::read_to_string(dest.join("README.md")).unwrap(),
            "starter fixture\n"
        );
    }
}
