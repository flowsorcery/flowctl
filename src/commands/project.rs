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
    if let Some(fn_start) = smct.find("pub const fn active_delay_us(") {
        let bytes = smct.as_bytes();
        let mut i = fn_start;
        while i < bytes.len() {
            if let Some(next) = skip_rust_non_code(bytes, i) {
                i = next;
                continue;
            }
            if bytes[i] == b'{' {
                let open = i;
                i += 1;
                let mut depth = 1usize;
                while i < bytes.len() && depth > 0 {
                    if let Some(next) = skip_rust_non_code(bytes, i) {
                        i = next;
                        continue;
                    }
                    match bytes[i] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                return smct[open..i].contains("=> Some(");
            }
            i += 1;
        }
    }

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

const MARKER_HSM_MODULES: &str = "// flowctl:hsm-modules";
const MARKER_HSM_EXPORTS: &str = "// flowctl:hsm-exports";
const MARKER_HSM_MESSAGES: &str = "// flowctl:hsm-messages";
const MARKER_HSM_CHANNELS: &str = "// flowctl:hsm-channels";
const MARKER_HSM_TASKS: &str = "// flowctl:hsm-tasks";
const MARKER_HSM_SPAWNS: &str = "// flowctl:hsm-spawns";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeStatus {
    Created,
    Updated,
    SkippedAlreadyWired,
    SkippedSamePath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    pub status: ChangeStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireReport {
    pub project_dir: PathBuf,
    pub chart_name: String,
    pub files: Vec<FileChange>,
    pub todo_line: Option<usize>,
    pub events: Vec<String>,
    pub actions: Vec<String>,
    pub slots: Vec<String>,
    pub guards: Vec<String>,
}

fn contains_word_after(content: &str, prefix: &str, ident: &str) -> bool {
    let mut rest = content;
    while let Some(idx) = rest.find(prefix) {
        let after = &rest[idx + prefix.len()..];
        let trimmed = after.trim_start_matches([' ', '\t']);
        if let Some(tail) = trimmed.strip_prefix(ident) {
            let boundary = tail
                .chars()
                .next()
                .map(|c| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(true);
            if boundary {
                return true;
            }
        }
        rest = &rest[idx + prefix.len()..];
    }
    false
}

fn insert_above_marker(content: &str, marker: &str, block: &str) -> Option<String> {
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        if line.trim() == marker {
            let mut out = String::with_capacity(content.len() + block.len() + 2);
            out.push_str(&content[..offset]);
            out.push_str(block);
            if !block.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&content[offset..]);
            return Some(out);
        }
        offset += line.len();
    }
    if content.trim_end().ends_with(marker) {
        let idx = content.rfind(marker)?;
        let line_start = content[..idx].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let mut out = String::with_capacity(content.len() + block.len() + 2);
        out.push_str(&content[..line_start]);
        out.push_str(block);
        if !block.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&content[line_start..]);
        return Some(out);
    }
    None
}

fn append_block(content: &str, block: &str) -> String {
    let mut out = content.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") && !out.is_empty() {
        out.push('\n');
    }
    out.push_str(block);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn escape_rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn plan_lib_rs(content: &str, meta: &ChartMeta) -> Option<String> {
    if contains_word_after(content, "pub mod ", &meta.name) {
        return None;
    }

    let mod_block = format!(
        "#[allow(\n    dead_code,\n    unused_variables,\n    unused_mut,\n    non_camel_case_types,\n    non_snake_case,\n    clippy::too_many_arguments,\n    clippy::type_complexity\n)]\npub mod {name} {{\n    include!(concat!(env!(\"OUT_DIR\"), \"/{name}.rs\"));\n}}\n\n",
        name = meta.name,
    );

    let mut updated = if let Some(with_marker) =
        insert_above_marker(content, MARKER_HSM_MODULES, &mod_block)
    {
        with_marker
    } else if let Some(pub_use_pos) = content.find("pub use messages::") {
        let line_start = content[..pub_use_pos].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let mut s = String::with_capacity(content.len() + mod_block.len() + 2);
        s.push_str(&content[..line_start]);
        s.push_str(&mod_block);
        s.push_str(&content[line_start..]);
        s
    } else {
        append_block(content, &mod_block)
    };

    if !meta.action_variants.is_empty() {
        let export_line = format!(
            "pub use messages::{{{name}_action_to_command, {pascal}Command}};\n",
            name = meta.name,
            pascal = meta.pascal_name,
        );
        updated = if let Some(with_marker) =
            insert_above_marker(&updated, MARKER_HSM_EXPORTS, &export_line)
        {
            with_marker
        } else {
            append_block(&updated, &export_line)
        };
    }

    Some(updated)
}

fn plan_messages_rs(content: &str, meta: &ChartMeta) -> Option<String> {
    if meta.action_variants.is_empty() {
        return None;
    }
    let cmd_enum = format!("{}Command", meta.pascal_name);
    let mapper_fn = format!("{}_action_to_command", meta.name);
    if contains_word_after(content, "pub enum ", &cmd_enum)
        || contains_word_after(content, "pub fn ", &mapper_fn)
    {
        return None;
    }

    let mut block = String::new();
    block.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n");
    block.push_str(&format!("pub enum {cmd_enum} {{\n"));
    for (_, variant) in &meta.action_variants {
        block.push_str(&format!("    {variant},\n"));
    }
    block.push_str("}\n\n");
    block.push_str(&format!(
        "/// Translate a `{}.smc` action name into a typed command.\n",
        meta.name
    ));
    block.push_str(&format!(
        "pub fn {mapper_fn}(action: &str) -> Option<{cmd_enum}> {{\n"
    ));
    block.push_str("    match action {\n");
    for (raw, variant) in &meta.action_variants {
        block.push_str(&format!(
            "        \"{}\" => Some({cmd_enum}::{variant}),\n",
            escape_rust_str(raw)
        ));
    }
    block.push_str("        _ => None,\n");
    block.push_str("    }\n");
    block.push_str("}\n\n");

    if let Some(with_marker) = insert_above_marker(content, MARKER_HSM_MESSAGES, &block) {
        Some(with_marker)
    } else {
        Some(append_block(content, &block))
    }
}

fn generate_host_test_rs(meta: &ChartMeta) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "//! Host smoke tests for `{name}.smc` (generated by `flowctl`).\n\n",
        name = meta.name
    ));
    if meta.action_variants.is_empty() {
        out.push_str(&format!("use fls_actors::{name};\n\n", name = meta.name));
        out.push_str("#[test]\n");
        out.push_str(&format!("fn {name}_boots_cleanly_on_host() {{\n", name = meta.name));
        out.push_str(&format!(
            "    let mut rt = {name}::HsmRuntime::new(0);\n",
            name = meta.name
        ));
        out.push_str("    let _ = rt.drain_actions();\n");
        out.push_str("    assert!(!rt.snapshot().leaf_state.is_empty());\n");
        out.push_str("}\n");
    } else {
        out.push_str(&format!(
            "use fls_actors::{{{name}, {name}_action_to_command}};\n\n",
            name = meta.name
        ));
        out.push_str("#[test]\n");
        out.push_str(&format!(
            "fn {name}_boots_and_maps_all_actions() {{\n",
            name = meta.name
        ));
        out.push_str(&format!(
            "    let mut rt = {name}::HsmRuntime::new(0);\n",
            name = meta.name
        ));
        out.push_str("    let _ = rt.drain_actions();\n");
        out.push_str("    assert!(!rt.snapshot().leaf_state.is_empty());\n");
        out.push_str(&format!(
            "    for action in {name}::ACTIONS {{\n",
            name = meta.name
        ));
        out.push_str(&format!(
            "        assert!({name}_action_to_command(action).is_some(), \"unmapped action: {{action}}\");\n",
            name = meta.name
        ));
        out.push_str("    }\n");
        out.push_str("}\n");
    }
    out
}

/// Skip a Rust comment or literal starting at `bytes[i]`, returning the next index
/// if a comment/literal was consumed.
fn skip_rust_non_code(bytes: &[u8], i: usize) -> Option<usize> {
    let len = bytes.len();
    if i >= len {
        return None;
    }

    // Line comment: // ...
    if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
        let mut j = i + 2;
        while j < len && bytes[j] != b'\n' {
            j += 1;
        }
        return Some(j);
    }

    // Nested block comment: /* ... */
    if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
        let mut j = i + 2;
        let mut depth = 1usize;
        while j + 1 < len && depth > 0 {
            if bytes[j] == b'/' && bytes[j + 1] == b'*' {
                depth += 1;
                j += 2;
            } else if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                depth -= 1;
                j += 2;
            } else {
                j += 1;
            }
        }
        return Some(if depth > 0 { len } else { j });
    }

    // Raw string: r"...", r#"..."#, br#"..."#, cr#"..."#
    let raw_start = if bytes[i] == b'r' {
        Some(i + 1)
    } else if (bytes[i] == b'b' || bytes[i] == b'c') && i + 1 < len && bytes[i + 1] == b'r' {
        Some(i + 2)
    } else {
        None
    };
    if let Some(mut j) = raw_start {
        let mut hashes = 0usize;
        while j < len && bytes[j] == b'#' {
            hashes += 1;
            j += 1;
        }
        if j < len && bytes[j] == b'"' {
            j += 1;
            while j < len {
                if bytes[j] == b'"' {
                    let mut matched = 0usize;
                    while matched < hashes && j + 1 + matched < len && bytes[j + 1 + matched] == b'#'
                    {
                        matched += 1;
                    }
                    if matched == hashes {
                        return Some(j + 1 + hashes);
                    }
                }
                j += 1;
            }
            return Some(len);
        }
    }

    // Normal / byte / c string: "...", b"...", c"..."
    let str_start = if bytes[i] == b'"' {
        Some(i + 1)
    } else if (bytes[i] == b'b' || bytes[i] == b'c') && i + 1 < len && bytes[i + 1] == b'"' {
        Some(i + 2)
    } else {
        None
    };
    if let Some(mut j) = str_start {
        while j < len {
            if bytes[j] == b'\\' && j + 1 < len {
                j += 2;
            } else if bytes[j] == b'"' {
                return Some(j + 1);
            } else {
                j += 1;
            }
        }
        return Some(len);
    }

    // Char or byte-char literal: 'x', '\'', '\x7f', '\u{...}', b'x'
    // Must not misclassify lifetimes like `'static`.
    let char_start = if bytes[i] == b'\'' {
        Some(i + 1)
    } else if bytes[i] == b'b' && i + 1 < len && bytes[i + 1] == b'\'' {
        Some(i + 2)
    } else {
        None
    };
    if let Some(j) = char_start {
        if j < len && bytes[j] == b'\\' {
            let mut k = j + 2;
            while k < len && k < j + 16 && bytes[k] != b'\'' && bytes[k] != b'\n' {
                k += 1;
            }
            if k < len && bytes[k] == b'\'' {
                return Some(k + 1);
            }
        } else if j < len && bytes[j] != b'\'' && bytes[j] != b'\n' {
            let s = std::str::from_utf8(&bytes[j..]).ok();
            if let Some(ch) = s.and_then(|t| t.chars().next()) {
                let close = j + ch.len_utf8();
                if close < len && bytes[close] == b'\'' {
                    return Some(close + 1);
                }
            }
        }
    }

    None
}

fn find_fn_main_pos(src: &str) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(next) = skip_rust_non_code(bytes, i) {
            i = next;
            continue;
        }
        for pat in ["async fn main(", "fn main("] {
            if bytes[i..].starts_with(pat.as_bytes()) {
                let prev_ok = i == 0
                    || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if prev_ok {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn find_fn_main_item_start(src: &str, main_pos: usize) -> usize {
    let mut line_start = src[..main_pos].rfind('\n').map(|p| p + 1).unwrap_or(0);
    loop {
        if line_start == 0 {
            break;
        }
        let prev_end = line_start - 1;
        let prev_start = src[..prev_end].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let prev_line = src[prev_start..prev_end].trim();
        if prev_line.starts_with("#[") {
            line_start = prev_start;
        } else {
            break;
        }
    }
    line_start
}

fn find_fn_main_body_bounds(
    src: &str,
    main_pos: usize,
    file: &Path,
) -> Result<(usize, usize), ProjectError> {
    let bytes = src.as_bytes();
    let mut i = main_pos;
    let mut open_brace = None;
    while i < bytes.len() {
        if let Some(next) = skip_rust_non_code(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'{' {
            open_brace = Some(i);
            i += 1;
            break;
        }
        i += 1;
    }
    let Some(open) = open_brace else {
        return Err(ProjectError::MissingAnchor {
            file: file.to_path_buf(),
            anchor: "async fn main opening brace",
        });
    };

    let mut depth = 1usize;
    while i < bytes.len() {
        if let Some(next) = skip_rust_non_code(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((open, i));
                }
            }
            _ => {}
        }
        i += 1;
    }

    Err(ProjectError::MissingAnchor {
        file: file.to_path_buf(),
        anchor: "async fn main closing brace",
    })
}

fn build_main_channel_block(meta: &ChartMeta) -> String {
    format!(
        "static {const_name}_EVENTS: static_cell::StaticCell<\n    embassy_sync::channel::Channel<\n        embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,\n        fls_actors::{name}::HsmEvent,\n        8,\n    >,\n> = static_cell::StaticCell::new();\n",
        const_name = meta.const_name,
        name = meta.name,
    )
}

fn build_main_task_block(meta: &ChartMeta) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "// ─────────────────────────────────────────────────────────────────\n// Layer 3→4: {pascal} HSM (`smc/{name}.smc`)\n// ─────────────────────────────────────────────────────────────────\n\n",
        pascal = meta.pascal_name,
        name = meta.name,
    ));

    if !meta.action_variants.is_empty() {
        out.push_str(&format!(
            "fn dispatch_{name}_actions(actions: &[Option<&'static str>]) {{\n",
            name = meta.name
        ));
        out.push_str("    for action in actions.iter().flatten() {\n");
        out.push_str(&format!(
            "        // Optional: forward commands to a dedicated hardware worker channel.\n        match fls_actors::{name}_action_to_command(action) {{\n",
            name = meta.name
        ));
        for (raw, variant) in &meta.action_variants {
            out.push_str(&format!(
                "            Some(fls_actors::{pascal}Command::{variant}) => defmt::info!(\"[{name}] action: {raw_esc}\"),\n",
                pascal = meta.pascal_name,
                name = meta.name,
                raw_esc = escape_rust_str(raw),
            ));
        }
        out.push_str("            None => {}\n");
        out.push_str("        }\n");
        out.push_str("    }\n");
        out.push_str("}\n\n");
    }

    out.push_str("#[embassy_executor::task]\n");
    out.push_str(&format!(
        "async fn {name}_task(\n    events: embassy_sync::channel::Receiver<\n        'static,\n        embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,\n        fls_actors::{name}::HsmEvent,\n        8,\n    >,\n) {{\n",
        name = meta.name
    ));
    out.push_str(&format!(
        "    let mut rt = fls_actors::{name}::HsmRuntime::new(0);\n",
        name = meta.name
    ));
    if !meta.action_variants.is_empty() {
        out.push_str("    let (init_acts, init_n) = rt.drain_actions();\n");
        out.push_str(&format!(
            "    dispatch_{name}_actions(&init_acts[..init_n]);\n\n",
            name = meta.name
        ));
    } else {
        out.push_str("    let _ = rt.drain_actions();\n\n");
    }

    out.push_str("    loop {\n");
    if meta.has_after_timers {
        out.push_str("        let ev = match rt.snapshot().active_delay_us {\n");
        out.push_str("            Some(us) => match embassy_futures::select::select(\n");
        out.push_str("                events.receive(),\n");
        out.push_str("                embassy_time::Timer::after(embassy_time::Duration::from_micros(us)),\n");
        out.push_str("            )\n");
        out.push_str("            .await\n");
        out.push_str("            {\n");
        out.push_str("                embassy_futures::select::Either::First(ev) => ev,\n");
        out.push_str(&format!(
            "                embassy_futures::select::Either::Second(()) => fls_actors::{name}::HsmEvent::__After,\n",
            name = meta.name
        ));
        out.push_str("            },\n");
        out.push_str("            None => events.receive().await,\n");
        out.push_str("        };\n\n");
    } else {
        out.push_str("        let ev = events.receive().await;\n");
    }

    if !meta.action_variants.is_empty() {
        out.push_str("        let (_, actions, n_acts, _, _) = rt.step_and_collect(ev);\n");
        out.push_str(&format!(
            "        dispatch_{name}_actions(&actions[..n_acts]);\n",
            name = meta.name
        ));
    } else {
        out.push_str("        let _ = rt.step_and_collect(ev);\n");
    }
    out.push_str("    }\n");
    out.push_str("}\n\n");
    out
}

fn build_main_spawn_block(meta: &ChartMeta) -> String {
    format!(
        "    let {name}_events = {const_name}_EVENTS.init(embassy_sync::channel::Channel::new());\n    let _{name}_tx = {name}_events.sender(); // TODO(flowctl): pass to a producer or upstream HSM task\n    spawner.spawn({name}_task({name}_events.receiver()).expect(\"spawn {name}_task\"));\n",
        name = meta.name,
        const_name = meta.const_name,
    )
}

fn find_todo_line(content: &str, name: &str) -> Option<usize> {
    let needle = format!("let _{name}_tx");
    content
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(&needle) && line.contains("TODO(flowctl)"))
        .map(|(idx, _)| idx + 1)
}

fn plan_main_rs(
    content: &str,
    meta: &ChartMeta,
    main_path: &Path,
) -> Result<Option<(String, Option<usize>)>, ProjectError> {
    let channel_static = format!("{}_EVENTS", meta.const_name);
    let task_fn = format!("{}_task", meta.name);
    if contains_word_after(content, "static ", &channel_static)
        || contains_word_after(content, "async fn ", &task_fn)
    {
        return Ok(None);
    }

    let channel_block = build_main_channel_block(meta);
    let task_block = build_main_task_block(meta);
    let spawn_block = build_main_spawn_block(meta);

    // 1. Insert channel static
    let mut updated = if let Some(s) =
        insert_above_marker(content, MARKER_HSM_CHANNELS, &channel_block)
    {
        s
    } else if let Some(status_pos) = content.find("static STATUS:") {
        let line_start = content[..status_pos].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let mut s = String::with_capacity(content.len() + channel_block.len() + 2);
        s.push_str(&content[..line_start]);
        s.push_str(&channel_block);
        s.push_str(&content[line_start..]);
        s
    } else if let Some(main_pos) = find_fn_main_pos(content) {
        let insert_at = find_fn_main_item_start(content, main_pos);
        let mut s = String::with_capacity(content.len() + channel_block.len() + 2);
        s.push_str(&content[..insert_at]);
        s.push_str(&channel_block);
        s.push('\n');
        s.push_str(&content[insert_at..]);
        s
    } else {
        return Err(ProjectError::MissingAnchor {
            file: main_path.to_path_buf(),
            anchor: "async fn main",
        });
    };

    // 2. Insert task block
    updated = if let Some(s) = insert_above_marker(&updated, MARKER_HSM_TASKS, &task_block) {
        s
    } else if let Some(main_pos) = find_fn_main_pos(&updated) {
        let insert_at = find_fn_main_item_start(&updated, main_pos);
        let mut s = String::with_capacity(updated.len() + task_block.len() + 2);
        s.push_str(&updated[..insert_at]);
        s.push_str(&task_block);
        s.push_str(&updated[insert_at..]);
        s
    } else {
        return Err(ProjectError::MissingAnchor {
            file: main_path.to_path_buf(),
            anchor: "async fn main",
        });
    };

    // 3. Insert spawn block inside main()
    updated = if let Some(s) = insert_above_marker(&updated, MARKER_HSM_SPAWNS, &spawn_block) {
        s
    } else {
        let Some(main_pos) = find_fn_main_pos(&updated) else {
            return Err(ProjectError::MissingAnchor {
                file: main_path.to_path_buf(),
                anchor: "async fn main",
            });
        };
        let (open, close) = find_fn_main_body_bounds(&updated, main_pos, main_path)?;
        let body = &updated[open..close];
        let insert_at = if let Some(rel) = body.find("// Priority assignment table") {
            let abs = open + rel;
            updated[..abs].rfind('\n').map(|p| p + 1).unwrap_or(abs)
        } else {
            updated[..close].rfind('\n').map(|p| p + 1).unwrap_or(close)
        };
        let mut s = String::with_capacity(updated.len() + spawn_block.len() + 2);
        s.push_str(&updated[..insert_at]);
        s.push_str(&spawn_block);
        s.push_str(&updated[insert_at..]);
        s
    };

    let todo_line = find_todo_line(&updated, &meta.name);
    Ok(Some((updated, todo_line)))
}

fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

pub fn wire_into_project(
    project_dir: &Path,
    smc_source_path: &Path,
    smc_source: &str,
    resp: &CompileResponse,
    name: &str,
) -> Result<WireReport, ProjectError> {
    validate_project_target(&ProjectTarget::Existing(project_dir.to_path_buf()))?;
    let meta = extract_chart_meta(name, resp)?;

    let lib_path = project_dir.join("actors/src/lib.rs");
    let messages_path = project_dir.join("actors/src/messages.rs");
    let main_path = project_dir.join("app/src/main.rs");
    let test_path = project_dir.join(format!("actors/tests/{}_test.rs", meta.name));
    let smc_dest = project_dir.join(format!("smc/{}.smc", meta.name));
    let smct_dest = project_dir.join(format!("smc/{}.smct", meta.name));

    // Plan all Rust edits in memory before touching disk (all-or-nothing).
    let lib_orig = std::fs::read_to_string(&lib_path)?;
    let messages_orig = std::fs::read_to_string(&messages_path)?;
    let main_orig = std::fs::read_to_string(&main_path)?;

    let planned_lib = plan_lib_rs(&lib_orig, &meta);
    let already_in_lib = planned_lib.is_none();
    let planned_messages = if already_in_lib {
        None
    } else {
        plan_messages_rs(&messages_orig, &meta)
    };
    let planned_main = plan_main_rs(&main_orig, &meta, &main_path)?;
    let planned_test = if test_path.exists() || already_in_lib {
        None
    } else {
        Some(generate_host_test_rs(&meta))
    };

    let mut files = Vec::new();

    // 1. Copy/write smc/<name>.smc (no-op if source already is destination)
    if paths_refer_to_same_file(smc_source_path, &smc_dest) {
        files.push(FileChange {
            path: smc_dest.clone(),
            status: ChangeStatus::SkippedSamePath,
        });
    } else {
        let existed = smc_dest.exists();
        std::fs::write(&smc_dest, smc_source)?;
        files.push(FileChange {
            path: smc_dest,
            status: if existed {
                ChangeStatus::Updated
            } else {
                ChangeStatus::Created
            },
        });
    }

    // 2. Write smc/<name>.smct
    let smct_existed = smct_dest.exists();
    std::fs::write(&smct_dest, resp.smct.as_bytes())?;
    files.push(FileChange {
        path: smct_dest,
        status: if smct_existed {
            ChangeStatus::Updated
        } else {
            ChangeStatus::Created
        },
    });

    // 3. Apply planned Rust edits
    if let Some(new_lib) = planned_lib {
        std::fs::write(&lib_path, new_lib)?;
        files.push(FileChange {
            path: lib_path,
            status: ChangeStatus::Updated,
        });
    } else {
        files.push(FileChange {
            path: lib_path,
            status: ChangeStatus::SkippedAlreadyWired,
        });
    }

    if let Some(new_messages) = planned_messages {
        std::fs::write(&messages_path, new_messages)?;
        files.push(FileChange {
            path: messages_path,
            status: ChangeStatus::Updated,
        });
    } else if !meta.action_variants.is_empty() {
        files.push(FileChange {
            path: messages_path,
            status: ChangeStatus::SkippedAlreadyWired,
        });
    }

    if let Some(new_test) = planned_test {
        if let Some(parent) = test_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&test_path, new_test)?;
        files.push(FileChange {
            path: test_path,
            status: ChangeStatus::Created,
        });
    } else {
        files.push(FileChange {
            path: test_path,
            status: ChangeStatus::SkippedAlreadyWired,
        });
    }

    let todo_line = if let Some((new_main, line)) = planned_main {
        std::fs::write(&main_path, new_main)?;
        files.push(FileChange {
            path: main_path,
            status: ChangeStatus::Updated,
        });
        line
    } else {
        files.push(FileChange {
            path: main_path,
            status: ChangeStatus::SkippedAlreadyWired,
        });
        find_todo_line(&main_orig, &meta.name)
    };

    Ok(WireReport {
        project_dir: project_dir.to_path_buf(),
        chart_name: meta.name,
        files,
        todo_line,
        events: meta.events,
        actions: meta.actions,
        slots: meta.slots,
        guards: meta.guards,
    })
}

pub fn format_wire_reminder(report: &WireReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "\nWired HSM '{}' into {}\n",
        report.chart_name,
        report.project_dir.display()
    ));

    for fc in &report.files {
        let rel = fc
            .path
            .strip_prefix(&report.project_dir)
            .unwrap_or(&fc.path);
        let label = match fc.status {
            ChangeStatus::Created => "created",
            ChangeStatus::Updated => "updated",
            ChangeStatus::SkippedAlreadyWired => "skipped (already wired)",
            ChangeStatus::SkippedSamePath => "kept (source already in smc/)",
        };
        out.push_str(&format!("  [{label}] {}\n", rel.display()));
    }

    out.push_str("\nNext steps / TODO:\n");
    if let Some(line) = report.todo_line {
        out.push_str(&format!(
            "  1. Connect input events at app/src/main.rs:{line} (pass `_{name}_tx` to a producer or upstream HSM task).\n",
            name = report.chart_name
        ));
    } else {
        out.push_str(&format!(
            "  1. Verify input event routing into `{name}_task` in app/src/main.rs.\n",
            name = report.chart_name
        ));
    }

    if !report.events.is_empty() {
        out.push_str(&format!("     Events: {}\n", report.events.join(", ")));
    }
    if !report.slots.is_empty() {
        out.push_str(&format!(
            "     Slots: {} (set via `rt.set_slot(...)` before stepping)\n",
            report.slots.join(", ")
        ));
    }
    if !report.guards.is_empty() {
        out.push_str(&format!(
            "     Guards: {} (set via `rt.set_guard(...)` before stepping)\n",
            report.guards.join(", ")
        ));
    }
    if !report.actions.is_empty() {
        out.push_str(&format!(
            "  2. Optional: `dispatch_{name}_actions` logs actions via `defmt::info!` by default — wire to a hardware worker channel if needed.\n     Actions: {}\n",
            report.actions.join(", "),
            name = report.chart_name,
        ));
    }

    out.push_str("\nVerify your project:\n");
    out.push_str(&format!("  cd {}\n", report.project_dir.display()));
    out.push_str("  cargo test -p fls-actors\n");
    out.push_str("  cargo run-pico        # or: cargo run-u5 | cargo +esp run-esp\n");
    out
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
    __Step,
}

pub const fn active_delay_us(state: &State) -> Option<u64> {
    match state {
        State::Quiet {} => None,
        State::Warning {} => Some(5000000),
    }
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
    __After,
    __Step,
}

pub const fn active_delay_us(state: &State) -> Option<u64> {
    match state {
        State::Idle {} => None,
    }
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

    #[test]
    fn find_fn_main_handles_non_ascii_utf8_outside_comments_without_panicking() {
        let src = "const α: usize = 1;\nasync fn main() {}\n";
        let pos = find_fn_main_pos(src).expect("should find async fn main after non-ASCII ident");
        assert_eq!(&src[pos..pos + 14], "async fn main(");

        let unclosed = "/* unclosed block comment α";
        assert_eq!(find_fn_main_pos(unclosed), None);
    }
}
