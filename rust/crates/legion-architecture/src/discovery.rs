use crate::{
    AnalysisCoverage, AnalysisOptions, AnalysisProgress, Cache, hash,
    parser::{self, ParsedFile},
};
use ignore::{Walk, WalkBuilder};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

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
    progress(AnalysisProgress {
        phase: "discovering".to_owned(),
        completed: 0,
        total: 0,
    });
    let mut sources = Vec::new();
    for entry in source_files(root, options) {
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
        coverage.files += 1;
        if entry
            .metadata()
            .is_ok_and(|metadata| metadata.len() <= options.max_file_bytes)
        {
            sources.push((relative_path(root, entry.path()), entry.into_path()));
        } else {
            coverage.skipped_files += 1;
        }
    }
    read_sources(&sources, previous, cancelled, |relative, source| {
        let Some((git, digest, parsed)) = source else {
            coverage.skipped_files += 1;
            return;
        };
        git_hashes.insert(relative.to_owned(), git);
        all_files.insert(relative.to_owned(), digest);
        let (parsed, reused) = match parsed {
            Parsed::Unsupported => {
                coverage.unsupported_files += 1;
                return;
            }
            Parsed::Failed => {
                coverage.skipped_files += 1;
                return;
            }
            Parsed::File(parsed, reused) => (parsed, reused),
        };
        coverage.reused_files += usize::from(reused);
        coverage.analyzed_files += 1;
        coverage.limited |= parsed.syntax_errors;
        files.insert(relative.to_owned(), *parsed);
        progress(AnalysisProgress {
            phase: "parsing".to_owned(),
            completed: coverage.analyzed_files,
            total: coverage.files,
        });
    });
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

enum Parsed {
    Unsupported,
    Failed,
    /// The parsed file, and whether it came from the previous scan.
    File(Box<ParsedFile>, bool),
}

/// The git hashes, content hash and parse of a file; `None` when it cannot be read.
type Source = Option<((String, String), String, Parsed)>;

fn read_source(relative: &str, path: &Path, previous: Option<&Cache>) -> Source {
    let bytes = fs::read(path).ok()?;
    let digest = hash(&bytes);
    let git = crate::git_hashes(&bytes);
    if parser::language(relative).is_none() {
        return Some((git, digest, Parsed::Unsupported));
    }
    let cached = previous
        .and_then(|cache| cache.files.get(relative))
        .filter(|file| file.hash == digest);
    let parsed = if let Some(cached) = cached {
        Parsed::File(Box::new(cached.clone()), true)
    } else {
        std::str::from_utf8(&bytes)
            .ok()
            .and_then(|content| parser::parse(relative, content, digest.clone()).ok())
            .map_or(Parsed::Failed, |file| Parsed::File(Box::new(file), false))
    };
    Some((git, digest, parsed))
}

/// Reads on half the cores, which leaves the rest for the app while a first scan runs.
fn read_sources(
    sources: &[(String, PathBuf)],
    previous: Option<&Cache>,
    cancelled: &dyn Fn() -> bool,
    mut each: impl FnMut(&str, Source),
) {
    let workers = std::thread::available_parallelism()
        .map_or(1, |cores| cores.get() / 2)
        .clamp(1, 8);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let (sender, results) = mpsc::sync_channel(workers * 4);
        for _ in 0..workers {
            let (sender, next) = (sender.clone(), &next);
            scope.spawn(move || {
                while let Some((relative, path)) = sources.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let source = read_source(relative, path, previous);
                    if sender.send((relative, source)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(sender);
        // Leaving early drops the receiver, which stops the workers.
        for (relative, source) in results {
            if cancelled() {
                break;
            }
            each(relative, source);
        }
    });
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every source file's name, size and modification time, without reading the files.
pub(crate) fn fingerprint(root: &Path, options: &AnalysisOptions) -> String {
    let mut files: Vec<_> = source_files(root, options)
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .take(options.max_files)
        .map(|entry| {
            let stamp = entry
                .metadata()
                .ok()
                .map(|metadata| (metadata.len(), metadata.modified().ok()));
            format!("{}\0{stamp:?}", relative_path(root, entry.path()))
        })
        .collect();
    files.sort_unstable();
    hash(files.join("\n").as_bytes())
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
