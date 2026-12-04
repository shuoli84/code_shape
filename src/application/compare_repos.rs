use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::ports::{AppError, LanguageFilter, ScanOptions};
use crate::application::report_dto::{
    diff_structured_reports, DiffReportDto, StructuredReportDto,
};
use crate::domain::analysis::RepoAnalysis;

pub struct CompareReposUseCase {
    analyzer: Arc<AnalyzeRepoUseCase>,
}

impl CompareReposUseCase {
    pub fn new(analyzer: Arc<AnalyzeRepoUseCase>) -> Self {
        Self { analyzer }
    }

    pub fn execute(
        &self,
        before_target: &Path,
        after_target: &Path,
    ) -> Result<(DiffReportDto, Option<RepoAnalysis>), AppError> {
        self.execute_with_options(before_target, after_target, &ScanOptions::default())
    }

    pub fn execute_with_lang(
        &self,
        before_target: &Path,
        after_target: &Path,
        lang: LanguageFilter,
    ) -> Result<(DiffReportDto, Option<RepoAnalysis>), AppError> {
        self.execute_with_options(
            before_target,
            after_target,
            &ScanOptions {
                lang,
                excludes: Vec::new(),
            },
        )
    }

    pub fn execute_with_options(
        &self,
        before_target: &Path,
        after_target: &Path,
        options: &ScanOptions,
    ) -> Result<(DiffReportDto, Option<RepoAnalysis>), AppError> {
        let (before_report, _) = self.load_target(before_target, options)?;
        let (after_report, after_analysis) = self.load_target(after_target, options)?;
        Ok((
            diff_structured_reports(&before_report, &after_report),
            after_analysis,
        ))
    }

    fn load_target(
        &self,
        target: &Path,
        options: &ScanOptions,
    ) -> Result<(StructuredReportDto, Option<RepoAnalysis>), AppError> {
        if !target.exists() {
            return Err(AppError::InvalidPath(target.display().to_string()));
        }
        if target.is_file() {
            let content = fs::read_to_string(target).map_err(|e| {
                AppError::InvalidReport(format!("无法读取基线报告 {}: {e}", target.display()))
            })?;
            let dto: StructuredReportDto = serde_json::from_str(&content).map_err(|e| {
                AppError::InvalidReport(format!("解析报告 JSON 失败 {}: {e}", target.display()))
            })?;
            return Ok((dto, None));
        }

        let analysis = self.analyzer.execute_with_options(target, options)?;
        let dto = StructuredReportDto::from(&analysis);
        Ok((dto, Some(analysis)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::RepoScannerPort;
    use crate::domain::repo_graph::{GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo};
    use tempfile::TempDir;

    struct StubScanner {
        code_lines: usize,
        test_lines: usize,
    }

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
                        code_lines: self.code_lines,
                        test_lines: self.test_lines,
                        pub_items: 2,
                        fn_count: 2,
                        max_fn_lines: 20,
                        ..NodeMetrics::default()
                    },
                }],
                edges: Vec::new(),
            })
        }
    }

    #[test]
    fn compares_baseline_report_file_with_scanned_directory() {
        let dir = TempDir::new().expect("tempdir");
        let before_analyzer = AnalyzeRepoUseCase::new(Arc::new(StubScanner {
            code_lines: 120,
            test_lines: 0,
        }));
        let before_analysis = before_analyzer.execute(dir.path()).expect("before");
        let before_dto = StructuredReportDto::from(&before_analysis);
        let before_json = dir.path().join("before.json");
        fs::write(
            &before_json,
            serde_json::to_string(&before_dto).expect("serialize"),
        )
        .expect("write json");

        let after_analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner {
            code_lines: 120,
            test_lines: 40,
        })));
        let comparer = CompareReposUseCase::new(after_analyzer);
        let (diff, after_analysis) = comparer
            .execute(&before_json, dir.path())
            .expect("compare");

        assert_eq!(diff.verdict, "improved");
        assert!(!diff.degraded);
        assert!(after_analysis.is_some());
    }

    #[test]
    fn rejects_missing_path_and_invalid_json_report() {
        let dir = TempDir::new().expect("tempdir");
        let analyzer = Arc::new(AnalyzeRepoUseCase::new(Arc::new(StubScanner {
            code_lines: 50,
            test_lines: 20,
        })));
        let comparer = CompareReposUseCase::new(analyzer);

        let missing = dir.path().join("does_not_exist.json");
        let err = comparer
            .execute(&missing, dir.path())
            .expect_err("missing path should fail");
        assert!(matches!(err, AppError::InvalidPath(_)));

        let broken = dir.path().join("broken.json");
        fs::write(&broken, "{not-valid-json").expect("write broken");
        let err = comparer
            .execute_with_lang(&broken, dir.path(), LanguageFilter::Rust)
            .expect_err("broken json should fail");
        assert!(matches!(err, AppError::InvalidReport(_)));
    }
}
