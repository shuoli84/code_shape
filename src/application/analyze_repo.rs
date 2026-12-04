use std::path::Path;
use std::sync::Arc;

use crate::application::ports::{AppError, LanguageFilter, RepoScannerPort, ScanOptions};
use crate::domain::analysis::RepoAnalysis;

pub struct AnalyzeRepoUseCase {
    scanner: Arc<dyn RepoScannerPort>,
}

impl AnalyzeRepoUseCase {
    pub fn new(scanner: Arc<dyn RepoScannerPort>) -> Self {
        Self { scanner }
    }

    pub fn execute(&self, repo_path: &Path) -> Result<RepoAnalysis, AppError> {
        self.execute_with_options(repo_path, &ScanOptions::default())
    }

    pub fn execute_with_lang(
        &self,
        repo_path: &Path,
        lang: LanguageFilter,
    ) -> Result<RepoAnalysis, AppError> {
        self.execute_with_options(
            repo_path,
            &ScanOptions {
                lang,
                excludes: Vec::new(),
            },
        )
    }

    pub fn execute_with_options(
        &self,
        repo_path: &Path,
        options: &ScanOptions,
    ) -> Result<RepoAnalysis, AppError> {
        let raw = self.scanner.scan_repo_with_options(repo_path, options)?;
        if raw.nodes.is_empty() {
            return Err(AppError::EmptyRepo(format!(
                "{} (lang={})",
                repo_path.display(),
                options.lang.display_name()
            )));
        }

        Ok(RepoAnalysis::from_raw(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo};

    struct StubScanner;
    impl RepoScannerPort for StubScanner {
        fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
            Ok(RawScannedRepo {
                repo_name: "stub".to_string(),
                root_path: path.display().to_string(),
                languages: vec!["rust".to_string()],
                crate_names: vec!["stub".to_string()],
                nodes: vec![GraphNode {
                    id: "stub::core".to_string(),
                    name: "core".to_string(),
                    qualified_name: "stub::core".to_string(),
                    crate_name: "stub".to_string(),
                    group_name: "core".to_string(),
                    relative_path: "src/core.rs".to_string(),
                    kind: NodeKind::File,
                    role: NodeRole::Core,
                    parent_id: None,
                    is_entry_or_wiring: false,
                    cluster_members: Vec::new(),
                    metrics: NodeMetrics {
                        code_lines: 80,
                        test_lines: 30,
                        pub_items: 4,
                        ..NodeMetrics::default()
                    },
                }],
                edges: Vec::new(),
            })
        }
    }

    struct EmptyScanner;
    impl RepoScannerPort for EmptyScanner {
        fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
            Ok(RawScannedRepo {
                repo_name: "empty".to_string(),
                root_path: path.display().to_string(),
                languages: Vec::new(),
                crate_names: Vec::new(),
                nodes: Vec::new(),
                edges: Vec::new(),
            })
        }
    }

    #[test]
    fn analyze_use_case_orchestrates_folded_and_raw_layouts() {
        let uc = AnalyzeRepoUseCase::new(Arc::new(StubScanner));
        let res = uc.execute(Path::new("/tmp/stub")).expect("should succeed");
        assert_eq!(res.folded.nodes.len(), 1);
        assert_eq!(res.raw.nodes.len(), 1);
        assert_eq!(res.folded.planar.tiles.len(), 1);
        assert_eq!(res.folded.planar_polyhedron.nodes.len(), 1);
    }

    #[test]
    fn analyze_use_case_rejects_empty_repo() {
        let uc = AnalyzeRepoUseCase::new(Arc::new(EmptyScanner));
        let err = uc
            .execute_with_lang(Path::new("/tmp/empty"), LanguageFilter::Rust)
            .expect_err("empty repo should return error");
        assert!(matches!(err, AppError::EmptyRepo(_)));
    }
}
