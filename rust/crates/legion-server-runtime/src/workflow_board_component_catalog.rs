//! Operator-owned asset descriptions; loading a catalog grants no workflow authority.
use crate::workflow_board_component_assurance::{ExpectedComponentHost, TrustedComponentAssets};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 64 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    schema_version: String,
    entries: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    id: String,
    host_path: PathBuf,
    component_path: PathBuf,
    component_sha256: String,
    identity: ExpectedComponentHost,
}

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub digest: String,
    pub assets: TrustedComponentAssets,
}

#[derive(Debug)]
pub struct ComponentAssetCatalog {
    entries: BTreeMap<String, CatalogEntry>,
}

impl ComponentAssetCatalog {
    pub fn get(&self, id: &str) -> Option<&CatalogEntry> {
        self.entries.get(id)
    }
}

/// The caller supplies an environment operator setting, never a project-authored path.
pub fn load(operator_path: Option<&Path>) -> Result<Option<ComponentAssetCatalog>, String> {
    let Some(path) = operator_path else {
        return Ok(None);
    };
    if !path.is_absolute()
        || !fs::symlink_metadata(path)
            .map_err(|e| e.to_string())?
            .is_file()
    {
        return Err("Component catalog must be an absolute regular file".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Component catalog is not a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Component catalog exceeds its byte limit".into());
    }
    let document: Document = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if document.schema_version != "legion-component-assets/v1" || document.entries.len() > 32 {
        return Err("Unsupported component catalog version or entry count".into());
    }
    let mut entries = BTreeMap::new();
    for entry in document.entries {
        validate(&entry)?;
        let encoded = serde_json::to_vec(&entry).map_err(|e| e.to_string())?;
        let digest = format!("{:x}", Sha256::digest(encoded));
        let id = entry.id;
        let value = CatalogEntry {
            digest,
            assets: TrustedComponentAssets {
                host_path: entry.host_path,
                component_path: entry.component_path,
                component_sha256: entry.component_sha256,
                identity: entry.identity,
            },
        };
        if entries.insert(id, value).is_some() {
            return Err("Duplicate component catalog ID".into());
        }
    }
    Ok(Some(ComponentAssetCatalog { entries }))
}

fn validate(entry: &Entry) -> Result<(), String> {
    let sha = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if entry.id.is_empty()
        || entry.id.len() > 128
        || !entry
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        || !entry.host_path.is_absolute()
        || !entry.component_path.is_absolute()
        || entry.host_path.as_os_str().len() > 4096
        || entry.component_path.as_os_str().len() > 4096
        || !sha(&entry.component_sha256)
        || !sha(&entry.identity.host_sha256)
        || !(1..=64 * 1024 * 1024).contains(&entry.identity.host_bytes)
        || entry.identity.version.is_empty()
        || entry.identity.version.len() > 128
        || entry.identity.abi != "legion-validator/v1"
        || entry.identity.target.is_empty()
        || entry.identity.target.len() > 128
        || entry.identity.settings_digest
            != crate::workflow_board_component_assurance::SETTINGS_SHA256
        || !entry.identity.guard_verified
    {
        return Err("Invalid pinned component catalog entry".into());
    }
    Ok(())
}
