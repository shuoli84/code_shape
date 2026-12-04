pub mod analysis_dto;
pub mod diff_dto;
pub mod formatter;

pub use self::analysis_dto::{
    FindingDto, GeneratedArtifactsDto, GroupReportDto, MutualGroupPairDto, NodeReportDto,
    ScoreSummaryDto, ShapeMetricsDto, StructuredReportDto, SummaryMetricsDto,
};
pub use self::diff_dto::{diff_structured_reports, DiffReportDto, NodeChangeDto, ScoreDeltaDto};
pub use self::formatter::{
    format_diff_markdown, format_diff_text, format_report_markdown, format_report_text,
};
