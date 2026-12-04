use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::application::analyze_repo::AnalyzeRepoUseCase;
use crate::application::ports::{AppError, LanguageFilter, ScanOptions};
use crate::application::report_dto::{DiffReportDto, StructuredReportDto};
use crate::domain::analysis::RepoAnalysis;
use crate::domain::diff::{compare_snapshots, AnalysisSnapshot};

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
        let (before_snapshot, _) = self.load_target(before_target, options)?;
        let (after_snapshot, after_analysis) = self.load_target(after_target, options)?;
        let diff = compare_snapshots(&before_snapshot, &after_snapshot);
        Ok((DiffReportDto::from(&diff), after_analysis))
    }

    fn load_target(
        &self,
        target: &Path,
        options: &ScanOptions,
    ) -> Result<(AnalysisSnapshot, Option<RepoAnalysis>), AppError> {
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
            return Ok((AnalysisSnapshot::from(&dto), None));
        }

        let analysis = self.analyzer.execute_with_options(target, options)?;
        let dto = StructuredReportDto::from(&analysis);
        Ok((AnalysisSnapshot::from(&dto), Some(analysis)))
    }
}
