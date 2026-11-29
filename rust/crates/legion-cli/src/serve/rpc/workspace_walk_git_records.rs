use super::Limits;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Component, Path},
};
pub(super) struct Listing {
    files: Vec<String>,
    directories: BTreeSet<String>,
    seen: BTreeSet<String>,
    pending: Vec<u8>,
    discarding: bool,
    retained_bytes: usize,
    pub read_bytes: usize,
    pub incomplete: bool,
    pub skipped: usize,
    limits: Limits,
}
impl Listing {
    pub fn new(limits: Limits) -> Self {
        Self {
            files: Vec::new(),
            directories: BTreeSet::new(),
            seen: BTreeSet::new(),
            pending: Vec::new(),
            discarding: false,
            retained_bytes: 0,
            read_bytes: 0,
            incomplete: false,
            skipped: 0,
            limits,
        }
    }
    pub fn feed(&mut self, bytes: &[u8]) -> bool {
        for &byte in bytes {
            self.read_bytes += 1;
            if self.read_bytes > self.limits.bytes {
                self.incomplete = true;
                return false;
            }
            if byte == 0 {
                if !self.discarding {
                    let record = std::mem::take(&mut self.pending);
                    if !self.record(record) {
                        return false;
                    }
                }
                self.pending.clear();
                self.discarding = false;
            } else if !self.discarding {
                if self.pending.len() >= self.limits.record {
                    self.incomplete = true;
                    self.skipped += 1;
                    self.pending.clear();
                    self.discarding = true;
                } else {
                    self.pending.push(byte);
                }
            }
        }
        true
    }
    pub fn eof(&mut self) {
        if !self.pending.is_empty() || self.discarding {
            self.incomplete = true;
        }
    }
    fn record(&mut self, record: Vec<u8>) -> bool {
        if record.is_empty() {
            return true;
        }
        let Ok(record) = String::from_utf8(record) else {
            self.incomplete = true;
            self.skipped += 1;
            return true;
        };
        if record.contains('\\') {
            self.incomplete = true;
            self.skipped += 1;
            return true;
        }
        let rel = record;
        if rel.split('/').any(super::super::is_git_segment) {
            return true;
        }
        if Path::new(&rel)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            self.incomplete = true;
            self.skipped += 1;
            return true;
        }
        if self.seen.contains(&rel) {
            return true;
        }
        let mut bytes = rel.len();
        let mut ancestors = Vec::new();
        let mut parent = Path::new(&rel).parent();
        while let Some(path) = parent {
            let Some(name) = path.to_str() else {
                self.incomplete = true;
                self.skipped += 1;
                return true;
            };
            if name.is_empty() {
                break;
            }
            if !self.directories.contains(name) {
                bytes += name.len();
                ancestors.push(name.to_owned());
            }
            if !self.fits(ancestors.len() + 1, bytes) {
                self.incomplete = true;
                return false;
            }
            parent = path.parent();
        }
        if !self.fits(ancestors.len() + 1, bytes) {
            self.incomplete = true;
            return false;
        }
        self.retained_bytes += bytes;
        self.directories.extend(ancestors);
        self.seen.insert(rel.clone());
        self.files.push(rel);
        true
    }
    fn fits(&self, entries: usize, bytes: usize) -> bool {
        self.files.len() + self.directories.len() + entries <= self.limits.entries
            && self.retained_bytes + bytes <= self.limits.bytes
    }
    pub fn output(self) -> (Vec<Value>, bool, usize) {
        let mut result = Vec::with_capacity(self.directories.len() + self.files.len());
        result.extend(
            self.directories
                .iter()
                .map(|path| super::super::make_entry(path, "directory")),
        );
        result.extend(
            self.files
                .iter()
                .map(|path| super::super::make_entry(path, "file")),
        );
        (result, self.incomplete, self.skipped)
    }
}
