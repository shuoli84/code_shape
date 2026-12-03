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

#[derive(Debug, Error)]
pub enum AppError {
    #[error("路径不存在或无法访问: {0}")]
    InvalidPath(String),
    #[error("未在目标路径下发现任何 Rust 源文件 (.rs): {0}")]
    EmptyRustRepo(String),
    #[error("仓库扫描失败: {0}")]
    ScanFailed(String),
    #[error("报告解析失败: {0}")]
    InvalidReport(String),
    #[error("渲染导出失败: {0}")]
    RenderFailed(String),
}

pub trait RepoScannerPort: Send + Sync {
    fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError>;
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
