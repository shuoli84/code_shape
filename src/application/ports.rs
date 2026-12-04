use std::path::Path;

use thiserror::Error;

use crate::domain::analysis::RepoAnalysis;
use crate::domain::repo_graph::{RawScannedRepo, ShapeMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricLens {
    Volume,
    Coupling,
    Complexity,
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    SlateCyan,
    BlueprintIndigo,
    CarbonRust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Svg,
    Png,
    Both,
}

#[derive(Debug, Clone, Copy)]
pub struct DiagramRenderOptions {
    pub mode: ShapeMode,
    pub lens: MetricLens,
    pub theme: ThemeId,
    pub folded: bool,
    pub show_edges: bool,
    pub png_scale: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguageFilter {
    #[default]
    Auto,
    Rust,
    Cpp,
}

impl LanguageFilter {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Rust / C++",
            Self::Rust => "Rust (.rs)",
            Self::Cpp => "C++ (.h/.hpp/.c/.cc/.cpp/.cxx)",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanOptions {
    pub lang: LanguageFilter,
    pub excludes: Vec<String>,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("路径不存在或无法访问: {0}")]
    InvalidPath(String),
    #[error("未在目标路径下发现任何受支持的源文件: {0}")]
    EmptyRepo(String),
    #[error("仓库扫描失败: {0}")]
    ScanFailed(String),
    #[error("报告解析失败: {0}")]
    InvalidReport(String),
    #[error("渲染导出失败: {0}")]
    RenderFailed(String),
}

pub trait RepoScannerPort: Send + Sync {
    fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError>;

    fn scan_repo_with_lang(
        &self,
        path: &Path,
        _lang: LanguageFilter,
    ) -> Result<RawScannedRepo, AppError> {
        self.scan_repo(path)
    }

    fn scan_repo_with_options(
        &self,
        path: &Path,
        options: &ScanOptions,
    ) -> Result<RawScannedRepo, AppError> {
        self.scan_repo_with_lang(path, options.lang)
    }
}

pub trait DiagramRendererPort: Send + Sync {
    fn render_svg(
        &self,
        analysis: &RepoAnalysis,
        options: DiagramRenderOptions,
    ) -> Result<String, AppError>;

    fn render_png(
        &self,
        analysis: &RepoAnalysis,
        options: DiagramRenderOptions,
    ) -> Result<Vec<u8>, AppError>;
}
