// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! `skills!`: embeds folders of Agent Skills (SEP-2640) in a connector.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use mesher_manifest::{
    DIRECTORY_MIME_TYPE, SKILL_FILE, SKILL_URI_PREFIX, SkillEntry, skill_digest, split_frontmatter,
};
use serde_json::{Map, Value, json};

/// Expands `skills!(<folder>, …)` for the crate in `dir`.
pub(crate) fn expand(input: &str, dir: &Path) -> Result<String, String> {
    let mut skills = Vec::new();
    for root in input.split(',').filter(|part| !part.trim().is_empty()) {
        let root = dir.join(super::string_literal(root)?);
        skills.extend(read_root(&root)?);
    }
    if skills.is_empty() {
        return Err(format!(
            "expected one or more folders of skills, like skills!(\"skills\"), got `{input}`"
        ));
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    if let Some(pair) = skills.windows(2).find(|pair| pair[0].name == pair[1].name) {
        return Err(format!("two skills are named {}", pair[0].name));
    }
    Ok(generate(&skills))
}

/// A skill read from its folder.
struct Read {
    name: String,
    entry: Value,
    /// Each file's path in the skill, MIME type and absolute path.
    files: Vec<(String, &'static str, PathBuf)>,
}

/// The skills in the subfolders of `root`.
fn read_root(root: &Path) -> Result<Vec<Read>, String> {
    let shown = root.display();
    let entries = fs::read_dir(root).map_err(|err| format!("cannot read {shown}: {err}"))?;
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && !hidden(path))
        .collect();
    folders.sort();
    folders.iter().map(|folder| read_skill(folder)).collect()
}

fn hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_none_or(|name| name.starts_with('.'))
}

fn read_skill(folder: &Path) -> Result<Read, String> {
    let shown = folder.display().to_string();
    let name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    let mut relative = Vec::new();
    walk(folder, "", &mut relative)?;
    if !relative.iter().any(|path| path == SKILL_FILE) {
        return Err(format!("{shown} has no {SKILL_FILE}"));
    }
    let skill_md = fs::read(folder.join(SKILL_FILE))
        .map_err(|err| format!("cannot read {shown}/{SKILL_FILE}: {err}"))?;
    let frontmatter =
        frontmatter(&skill_md).map_err(|err| format!("{shown}/{SKILL_FILE}: {err}"))?;

    let mut files = Vec::new();
    let mut resources = Vec::new();
    for path in relative {
        let absolute = folder.join(&path);
        let bytes =
            fs::read(&absolute).map_err(|err| format!("cannot read {shown}/{path}: {err}"))?;
        resources.push(json!({
            "uri": format!("{SKILL_URI_PREFIX}{name}/{path}"),
            "digest": skill_digest(&bytes),
            "size": bytes.len(),
        }));
        files.push((path.clone(), mime_type(&path), absolute));
    }
    let entry = json!({
        "uri": format!("{SKILL_URI_PREFIX}{name}/{SKILL_FILE}"),
        "frontmatter": frontmatter,
        "resources": resources,
    });
    SkillEntry::from_value(entry.clone()).map_err(|err| format!("{shown}: {err}"))?;
    Ok(Read { name, entry, files })
}

/// Every file under `folder`, as paths relative to the skill, in order.
/// Hidden files and folders are left out.
fn walk(folder: &Path, prefix: &str, files: &mut Vec<String>) -> Result<(), String> {
    let shown = folder.display();
    let entries = fs::read_dir(folder).map_err(|err| format!("cannot read {shown}: {err}"))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| !hidden(path))
        .collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let relative = format!("{prefix}{name}");
        if path.is_dir() {
            walk(&path, &format!("{relative}/"), files)?;
        } else {
            files.push(relative);
        }
    }
    Ok(())
}

/// The YAML frontmatter of a `SKILL.md`, as JSON.
fn frontmatter(skill_md: &[u8]) -> Result<Map<String, Value>, String> {
    let text = std::str::from_utf8(skill_md).map_err(|_| "is not UTF-8".to_owned())?;
    let (yaml, _) = split_frontmatter(text)
        .ok_or_else(|| "must begin with YAML frontmatter between --- lines".to_owned())?;
    match serde_saphyr::from_str::<Value>(yaml) {
        Ok(Value::Object(frontmatter)) => Ok(frontmatter),
        Ok(_) => Err("the frontmatter is not a YAML mapping".to_owned()),
        Err(err) => Err(format!("the frontmatter is not YAML: {err}")),
    }
}

/// The MIME type of a file, from its extension.
fn mime_type(path: &str) -> &'static str {
    let extension = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    match extension.to_ascii_lowercase().as_str() {
        "md" => "text/markdown",
        "txt" => "text/plain",
        "json" => "application/json",
        "yml" | "yaml" => "application/yaml",
        "toml" => "application/toml",
        "html" => "text/html",
        "csv" => "text/csv",
        "sh" => "text/x-shellscript",
        "py" => "text/x-python",
        "rs" => "text/x-rust",
        "js" => "text/javascript",
        "ts" => "text/x-typescript",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// The MCP `Resource`s directly inside each directory of `skill`, keyed by
/// the directory's path in the skill (`""` for its root).
fn directories(skill: &Read) -> BTreeMap<String, Vec<Value>> {
    let root = format!("{SKILL_URI_PREFIX}{}", skill.name);
    let mut children: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    children.entry(String::new()).or_default();
    for (path, mime_type, _) in &skill.files {
        let resource = skill.entry["resources"]
            .as_array()
            .and_then(|all| all.iter().find(|r| r["uri"] == format!("{root}/{path}")))
            .cloned()
            .unwrap_or_default();
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut child = json!({
            "uri": resource["uri"],
            "name": name,
            "mimeType": mime_type,
            "size": resource["size"],
        });
        if path == SKILL_FILE {
            child["name"] = skill.entry["frontmatter"]["name"].clone();
            child["description"] = skill.entry["frontmatter"]["description"].clone();
        }
        children
            .entry(parent.to_owned())
            .or_default()
            .insert(name.to_owned(), child);
        // Each folder on the way is a child of the one above it.
        let mut folder = parent;
        while !folder.is_empty() {
            let (above, name) = folder.rsplit_once('/').unwrap_or(("", folder));
            let directory = json!({
                "uri": format!("{root}/{folder}"),
                "name": name,
                "mimeType": DIRECTORY_MIME_TYPE,
            });
            children
                .entry(above.to_owned())
                .or_default()
                .insert(name.to_owned(), directory);
            folder = above;
        }
    }
    children
        .into_iter()
        .map(|(folder, items)| (folder, items.into_values().collect()))
        .collect()
}

fn generate(skills: &[Read]) -> String {
    let sdk = "::mesher_sdk::skills";
    let mut code = String::new();
    code.push_str(
        "/// The skills `mesher_sdk::skills!` embedded; return them from \
         `Connector::skills`.\n",
    );
    let _ = writeln!(code, "pub static SKILLS: {sdk}::Skills = {sdk}::Skills {{");
    code.push_str("    skills: &[\n");
    for skill in skills {
        let uri = skill.entry["uri"].as_str().unwrap_or_default();
        let _ = writeln!(
            code,
            "        {sdk}::Skill {{ uri: {uri:?}, entry: {:?}, files: &[",
            skill.entry.to_string()
        );
        for (path, mime_type, absolute) in &skill.files {
            let _ = writeln!(
                code,
                "            {sdk}::SkillFile {{ uri: {:?}, mime_type: {mime_type:?}, bytes: \
                 ::core::include_bytes!({:?}) }},",
                format!("{SKILL_URI_PREFIX}{}/{path}", skill.name),
                absolute.display().to_string(),
            );
        }
        code.push_str("        ] },\n");
    }
    code.push_str("    ],\n    directories: &[\n");
    for skill in skills {
        for (folder, children) in directories(skill) {
            let uri = if folder.is_empty() {
                format!("{SKILL_URI_PREFIX}{}", skill.name)
            } else {
                format!("{SKILL_URI_PREFIX}{}/{folder}", skill.name)
            };
            let _ = writeln!(
                code,
                "        {sdk}::Directory {{ uri: {uri:?}, children: {:?} }},",
                Value::Array(children).to_string()
            );
        }
    }
    code.push_str("    ],\n};\n");
    code
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
