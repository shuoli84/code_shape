use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use crate::application::ports::{AppError, LanguageFilter, RepoScannerPort, ScanOptions};
use crate::domain::repo_graph::RawScannedRepo;
use crate::infrastructure::cargo_scanner::CargoRepoScanner;
use crate::infrastructure::cpp_scanner::CppRepoScanner;
use crate::infrastructure::exclude_matcher::ExcludeMatcher;

pub struct MultiLangRepoScanner {
    rust_scanner: CargoRepoScanner,
    cpp_scanner: CppRepoScanner,
}

impl MultiLangRepoScanner {
    pub fn new() -> Self {
        Self {
            rust_scanner: CargoRepoScanner::new(),
            cpp_scanner: CppRepoScanner::new(),
        }
    }
}

impl Default for MultiLangRepoScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl RepoScannerPort for MultiLangRepoScanner {
    fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
        self.scan_repo_with_options(path, &ScanOptions::default())
    }

    fn scan_repo_with_lang(
        &self,
        path: &Path,
        lang: LanguageFilter,
    ) -> Result<RawScannedRepo, AppError> {
        self.scan_repo_with_options(
            path,
            &ScanOptions {
                lang,
                excludes: Vec::new(),
            },
        )
    }

    fn scan_repo_with_options(
        &self,
        path: &Path,
        options: &ScanOptions,
    ) -> Result<RawScannedRepo, AppError> {
        let excludes = ExcludeMatcher::new(&options.excludes);
        match options.lang {
            LanguageFilter::Rust => self
                .rust_scanner
                .scan_repo_optional_with_excludes(path, &excludes)?
                .ok_or_else(|| AppError::EmptyRepo(format!("{} (lang=Rust)", path.display()))),
            LanguageFilter::Cpp => self
                .cpp_scanner
                .scan_repo_optional_with_excludes(path, &excludes)?
                .ok_or_else(|| AppError::EmptyRepo(format!("{} (lang=C++)", path.display()))),
            LanguageFilter::Auto => {
                let rust_opt = self
                    .rust_scanner
                    .scan_repo_optional_with_excludes(path, &excludes)?;
                let cpp_opt = self
                    .cpp_scanner
                    .scan_repo_optional_with_excludes(path, &excludes)?;
                match (rust_opt, cpp_opt) {
                    (Some(rust_repo), None) => Ok(rust_repo),
                    (None, Some(cpp_repo)) => Ok(cpp_repo),
                    (Some(rust_repo), Some(cpp_repo)) => Ok(merge_scanned_repos(rust_repo, cpp_repo)),
                    (None, None) => Err(AppError::EmptyRepo(format!(
                        "{} (lang={})",
                        path.display(),
                        options.lang.display_name()
                    ))),
                }
            }
        }
    }
}

fn merge_scanned_repos(mut rust_repo: RawScannedRepo, mut cpp_repo: RawScannedRepo) -> RawScannedRepo {
    let mut existing_ids: HashSet<String> = rust_repo.nodes.iter().map(|n| n.id.clone()).collect();
    let mut id_remap: HashMap<String, String> = HashMap::new();

    for node in &mut cpp_repo.nodes {
        let orig_id = node.id.clone();
        if existing_ids.contains(&orig_id) {
            let new_id = format!("cpp::{orig_id}");
            node.id = new_id.clone();
            node.qualified_name = new_id.clone();
            id_remap.insert(orig_id, new_id.clone());
            existing_ids.insert(new_id);
        } else {
            existing_ids.insert(orig_id);
        }
    }

    if !id_remap.is_empty() {
        for node in &mut cpp_repo.nodes {
            if let Some(pid) = &node.parent_id {
                if let Some(mapped) = id_remap.get(pid) {
                    node.parent_id = Some(mapped.clone());
                }
            }
        }
        for edge in &mut cpp_repo.edges {
            if let Some(mapped) = id_remap.get(&edge.from_id) {
                edge.from_id = mapped.clone();
            }
            if let Some(mapped) = id_remap.get(&edge.to_id) {
                edge.to_id = mapped.clone();
            }
        }
    }

    let mut lang_set: BTreeSet<String> = BTreeSet::new();
    lang_set.extend(rust_repo.languages);
    lang_set.extend(cpp_repo.languages);

    let mut crate_set: BTreeSet<String> = BTreeSet::new();
    crate_set.extend(rust_repo.crate_names);
    crate_set.extend(cpp_repo.crate_names);

    rust_repo.nodes.extend(cpp_repo.nodes);
    rust_repo.edges.extend(cpp_repo.edges);
    rust_repo.languages = lang_set.into_iter().collect();
    rust_repo.crate_names = crate_set.into_iter().collect();
    rust_repo
}
