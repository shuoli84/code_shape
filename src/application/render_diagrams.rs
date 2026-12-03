use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::application::ports::{
    AppError, DiagramRenderOptions, DiagramRendererPort, ImageFormat, MetricLens, ThemeId,
};
use crate::domain::analysis::RepoAnalysis;
use crate::domain::repo_graph::ShapeMode;

#[derive(Debug, Clone)]
pub struct RenderBatchRequest {
    pub modes: Vec<ShapeMode>,
    pub format: ImageFormat,
    pub lens: MetricLens,
    pub theme: ThemeId,
    pub folded: bool,
    pub show_edges: bool,
    pub png_scale: u8,
}

pub struct RenderDiagramsUseCase {
    renderer: Arc<dyn DiagramRendererPort>,
}

impl RenderDiagramsUseCase {
    pub fn new(renderer: Arc<dyn DiagramRendererPort>) -> Self {
        Self { renderer }
    }

    pub fn render_to_dir(
        &self,
        analysis: &RepoAnalysis,
        out_dir: &Path,
        req: &RenderBatchRequest,
    ) -> Result<Vec<PathBuf>, AppError> {
        fs::create_dir_all(out_dir).map_err(|e| {
            AppError::RenderFailed(format!("无法创建输出目录 {}: {e}", out_dir.display()))
        })?;

        let mut written = Vec::new();
        for &mode in &req.modes {
            let stem = match mode {
                ShapeMode::Tower => "tower",
                ShapeMode::City => "city",
                ShapeMode::Polyhedron => "polyhedron",
            };
            let opts = DiagramRenderOptions {
                mode,
                lens: req.lens,
                theme: req.theme,
                folded: req.folded,
                show_edges: req.show_edges,
                png_scale: req.png_scale,
            };

            if matches!(req.format, ImageFormat::Svg | ImageFormat::Both) {
                let svg = self.renderer.render_svg(analysis, opts)?;
                let path = out_dir.join(format!("{stem}.svg"));
                fs::write(&path, svg.as_bytes()).map_err(|e| {
                    AppError::RenderFailed(format!("写入 {} 失败: {e}", path.display()))
                })?;
                written.push(path);
            }

            if matches!(req.format, ImageFormat::Png | ImageFormat::Both) {
                let png = self.renderer.render_png(analysis, opts)?;
                let path = out_dir.join(format!("{stem}.png"));
                fs::write(&path, &png).map_err(|e| {
                    AppError::RenderFailed(format!("写入 {} 失败: {e}", path.display()))
                })?;
                written.push(path);
            }
        }
        Ok(written)
    }
}
