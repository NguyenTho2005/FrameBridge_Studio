use crate::db::models::SkillSource;
use crate::paths::resolve_executable;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDependencyStatus {
    pub name: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub location: String,
    pub source_label: String,
    pub compatible_agents: Vec<String>,
    pub supported_engines: Vec<String>,
    pub available: bool,
    pub dependencies: Vec<SkillDependencyStatus>,
    pub estimated_tokens: usize,
    pub is_mech_pixel: bool,
    pub body_preview: String,
}

pub fn default_skill_scan_roots() -> Vec<(String, PathBuf)> {
    let Some(home) = dirs::home_dir() else {
        return vec![];
    };
    vec![
        ("~/.agents/skills".into(), home.join(".agents/skills")),
        ("~/.gemini/skills".into(), home.join(".gemini/skills")),
        ("~/.claude/skills".into(), home.join(".claude/skills")),
        (
            "~/.config/opencode/skills".into(),
            home.join(".config/opencode/skills"),
        ),
    ]
}

pub fn discover_skills(custom_sources: &[SkillSource]) -> Vec<SkillInfo> {
    let mut skills = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    for (label, root) in default_skill_scan_roots() {
        if root.is_dir() {
            scan_dir_for_skills(&root, &label, &mut seen_paths, &mut skills);
        }
    }

    for src in custom_sources {
        if !src.enabled {
            continue;
        }
        let p = PathBuf::from(&src.path);
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
            if let Some(info) = parse_skill_file(&p, "Manual SKILL.md", &mut seen_paths) {
                skills.push(info);
            }
        } else if p.is_dir() {
            scan_dir_for_skills(&p, &src.path, &mut seen_paths, &mut skills);
        }
    }

    skills.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    skills
}

fn scan_dir_for_skills(
    dir: &Path,
    source_label: &str,
    seen_paths: &mut HashSet<PathBuf>,
    out: &mut Vec<SkillInfo>,
) {
    // Direct SKILL.md inside dir
    let direct = dir.join("SKILL.md");
    if direct.is_file() {
        if let Some(info) = parse_skill_file(&direct, source_label, seen_paths) {
            out.push(info);
        }
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let candidate = p.join("SKILL.md");
            if candidate.is_file() {
                if let Some(info) = parse_skill_file(&candidate, source_label, seen_paths) {
                    out.push(info);
                }
            }
        }
    }
}

pub fn parse_skill_file(
    path: &Path,
    source_label: &str,
    seen_paths: &mut HashSet<PathBuf>,
) -> Option<SkillInfo> {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !seen_paths.insert(canon.clone()) {
        return None;
    }
    let raw = fs::read_to_string(&canon).ok()?;
    let (frontmatter, body) = split_frontmatter(&raw);

    let fallback_name = canon
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("unnamed-skill")
        .to_string();

    let name = frontmatter
        .get("name")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);

    let description = frontmatter
        .get("description")
        .cloned()
        .unwrap_or_else(|| first_non_empty_line(&body).unwrap_or_default());

    let combined_lower = format!("{name}\n{description}\n{body}").to_lowercase();
    let is_mech_pixel = name.to_lowercase().contains("mech-pixel")
        || canon
            .parent()
            .map(|p| p.join("scripts/mech.cjs").exists())
            .unwrap_or(false);

    let mut supported_engines = Vec::new();
    if combined_lower.contains("hyperframes") {
        supported_engines.push("hyperframes".to_string());
    }
    if combined_lower.contains("raea") {
        supported_engines.push("raea".to_string());
    }
    if supported_engines.is_empty() {
        supported_engines.push("hyperframes".to_string());
        supported_engines.push("raea".to_string());
    }

    let compatible_agents = vec![
        "opencode".into(),
        "codex".into(),
        "claude".into(),
        "gemini".into(),
        "agy".into(),
        "custom_cli".into(),
    ];

    let mut dep_names: Vec<&str> = Vec::new();
    if is_mech_pixel || combined_lower.contains("node ") {
        dep_names.push("node");
    }
    if combined_lower.contains("ffmpeg") || is_mech_pixel {
        dep_names.push("ffmpeg");
    }
    if supported_engines.iter().any(|e| e == "raea") && name.eq_ignore_ascii_case("raea") {
        dep_names.push("raea");
    }
    if combined_lower.contains("blender") && name.to_lowercase().contains("blender") {
        dep_names.push("blender");
    }

    let dependencies: Vec<SkillDependencyStatus> = dep_names
        .into_iter()
        .map(|d| SkillDependencyStatus {
            name: d.to_string(),
            available: resolve_executable(d).is_some(),
        })
        .collect();

    let available = dependencies.iter().all(|d| d.available);
    let compact = compact_skill_instructions(&body, 1400);
    let estimated_tokens = (compact.len() / 4).max(1);

    let id = format!(
        "{}::{}",
        name.to_lowercase().replace(' ', "-"),
        canon.to_string_lossy()
    );

    Some(SkillInfo {
        id,
        name,
        description,
        location: canon.to_string_lossy().into_owned(),
        source_label: source_label.to_string(),
        compatible_agents,
        supported_engines,
        available,
        dependencies,
        estimated_tokens,
        is_mech_pixel,
        body_preview: body.chars().take(140).collect(),
    })
}

/// Token-optimized skill context builder: includes ONLY the selected skills,
/// trims verbose boilerplate, and includes the exact SKILL.md path so capable
/// coding agents can read deeper references on demand.
pub fn build_skill_prompt_context(
    selected_ids: &[String],
    all_skills: &[SkillInfo],
    engine_id: &str,
) -> String {
    if selected_ids.is_empty() {
        return String::new();
    }

    let selected: Vec<&SkillInfo> = all_skills
        .iter()
        .filter(|s| {
            selected_ids
                .iter()
                .any(|sel| sel == &s.id || sel.eq_ignore_ascii_case(&s.name))
        })
        .collect();

    if selected.is_empty() {
        return String::new();
    }

    let mut out = String::from("## Active FrameBridge Skills (Selected Only)\n");
    out.push_str(&format!("Target video engine: `{engine_id}`\n"));

    for skill in selected {
        let Ok(raw) = fs::read_to_string(&skill.location) else {
            continue;
        };
        let (_, body) = split_frontmatter(&raw);
        let compact = compact_skill_instructions(&body, 1600);
        out.push_str(&format!(
            "\n### Skill: {} (`{}`)\n{}\n",
            skill.name, skill.location, compact
        ));
    }
    out
}

fn split_frontmatter(raw: &str) -> (BTreeMap<String, String>, String) {
    let mut map = BTreeMap::new();
    let trimmed = raw.trim_start_matches('\u{feff}');
    if let Some(rest) = trimmed.strip_prefix("---\n").or_else(|| trimmed.strip_prefix("---\r\n")) {
        if let Some(end_idx) = rest.find("\n---") {
            let fm = &rest[..end_idx];
            let body = rest[end_idx + 4..].trim_start().to_string();
            for line in fm.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                    if !key.is_empty() && !val.is_empty() {
                        map.insert(key, val);
                    }
                }
            }
            return (map, body);
        }
    }
    (map, raw.to_string())
}

fn first_non_empty_line(s: &str) -> Option<String> {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.chars().take(180).collect())
}

fn compact_skill_instructions(body: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for line in body.lines() {
        let trimmed = line.trim_end();
        if out.len() + trimmed.len() + 1 > max_chars {
            out.push_str("\n[truncated — read full SKILL.md if more detail needed]");
            break;
        }
        out.push_str(trimmed);
        out.push('\n');
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_skill_frontmatter_and_limits_prompt_context() {
        let tmp = std::env::temp_dir().join(format!("fb_skill_test_{}", uuid::Uuid::new_v4()));
        let s1_dir = tmp.join("mech-pixel");
        let s2_dir = tmp.join("unused-skill");
        fs::create_dir_all(s1_dir.join("scripts")).unwrap();
        fs::create_dir_all(&s2_dir).unwrap();
        fs::write(s1_dir.join("scripts/mech.cjs"), "// mech").unwrap();
        fs::write(
            s1_dir.join("SKILL.md"),
            "---\nname: mech-pixel\ndescription: Mechanical 9:16 pixel animation\n---\n\nRun mech workflow cleanly.\n",
        )
        .unwrap();
        fs::write(
            s2_dir.join("SKILL.md"),
            "---\nname: unused-skill\ndescription: Should not appear\n---\n\nSECRET_UNUSED_MARKER\n",
        )
        .unwrap();

        let mut seen = HashSet::new();
        let mut found = Vec::new();
        scan_dir_for_skills(&tmp, "test", &mut seen, &mut found);
        assert_eq!(found.len(), 2);

        let ctx = build_skill_prompt_context(&["mech-pixel".into()], &found, "hyperframes");
        assert!(ctx.contains("mech-pixel"));
        assert!(!ctx.contains("SECRET_UNUSED_MARKER"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
