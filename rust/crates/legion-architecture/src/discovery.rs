use crate::{
    AnalysisCoverage, AnalysisOptions, AnalysisProgress, Cache, hash,
    parser::{self, ParsedFile},
};
use ignore::{Walk, WalkBuilder};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub(crate) struct DiscoveredFiles {
    pub coverage: AnalysisCoverage,
    pub files: BTreeMap<String, ParsedFile>,
    pub all_files: BTreeMap<String, String>,
    pub git_hashes: BTreeMap<String, (String, String)>,
}

pub(crate) fn discover(
    root: &Path,
    options: &AnalysisOptions,
    previous: Option<&Cache>,
    progress: &mut impl FnMut(AnalysisProgress),
    cancelled: &dyn Fn() -> bool,
) -> DiscoveredFiles {
    let mut coverage = AnalysisCoverage::default();
    let mut files = BTreeMap::new();
    let mut all_files = BTreeMap::new();
    let mut git_hashes = BTreeMap::new();
    let walker = source_files(root, options);
    progress(AnalysisProgress {
        phase: "discovering".to_owned(),
        completed: 0,
        total: 0,
    });
    for entry in walker {
        if cancelled() {
            break;
        }
        let Ok(entry) = entry else {
            coverage.skipped_files += 1;
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        if coverage.files >= options.max_files {
            coverage.limited = true;
            break;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        coverage.files += 1;
        let Ok(metadata) = entry.metadata() else {
            coverage.skipped_files += 1;
            continue;
        };
        if metadata.len() > options.max_file_bytes {
            coverage.skipped_files += 1;
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            coverage.skipped_files += 1;
            continue;
        };
        let digest = hash(&bytes);
        git_hashes.insert(relative.clone(), crate::git_hashes(&bytes));
        all_files.insert(relative.clone(), digest.clone());
        if parser::language(&relative).is_none() {
            coverage.unsupported_files += 1;
            continue;
        }
        let Ok(content) = std::str::from_utf8(&bytes) else {
            coverage.skipped_files += 1;
            continue;
        };
        let parsed = if let Some(cached) = previous
            .and_then(|cache| cache.files.get(&relative))
            .filter(|file| file.hash == digest)
        {
            coverage.reused_files += 1;
            cached.clone()
        } else {
            let Ok(file) = parser::parse(&relative, content, digest) else {
                coverage.skipped_files += 1;
                continue;
            };
            file
        };
        coverage.analyzed_files += 1;
        coverage.limited |= parsed.syntax_errors;
        files.insert(relative, parsed);
        progress(AnalysisProgress {
            phase: "parsing".to_owned(),
            completed: coverage.analyzed_files,
            total: coverage.files,
        });
    }
    coverage.languages = files
        .values()
        .map(|file| file.language.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    DiscoveredFiles {
        coverage,
        files,
        all_files,
        git_hashes,
    }
}

fn source_files(root: &Path, options: &AnalysisOptions) -> Walk {
    let cache_directory = options
        .cache_dir
        .as_ref()
        .and_then(|p| p.canonicalize().ok());
    WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        .require_git(false)
        .filter_entry(move |entry| {
            if cache_directory
                .as_ref()
                .is_some_and(|p| entry.path().starts_with(p))
            {
                return false;
            }
            !entry.file_type().is_some_and(|t| t.is_symlink())
                && !matches!(
                    entry.file_name().to_str(),
                    Some(
                        ".git"
                            | ".hg"
                            | ".svn"
                            | "node_modules"
                            | "target"
                            | "dist"
                            | "build"
                            | ".next"
                            | ".venv"
                            | "venv"
                            | "__pycache__"
                            | ".legioncode"
                            | ".t3"
                            | ".gradle"
                            | "Pods"
                            | ".build"
                            | ".repos"
                    )
                )
        })
        .build()
}
