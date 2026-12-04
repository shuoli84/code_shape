use serde::{Deserialize, Serialize};

use crate::application::report_dto::analysis_dto::{
    round1, round3, FindingDto, GeneratedArtifactsDto, NodeReportDto, StructuredReportDto,
};
use crate::domain::diff::{
    compare_snapshots, AnalysisSnapshot, DiffReport, DiffVerdict, NodeChange, ScoreDelta,
    SnapshotFinding, SnapshotNode,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreDeltaDto {
    pub overall: f64,
    pub volume: f64,
    pub coupling: f64,
    pub complexity: f64,
    pub test: f64,
    pub volume_gini: f64,
    pub tower_eccentricity: f64,
    pub polyhedron_isotropy: f64,
    pub code_lines: isize,
    pub test_lines: isize,
    pub prod_files: isize,
    pub fat_endpoints: isize,
    pub cycles: isize,
    pub mutual_group_pairs: isize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeChangeDto {
    pub node_id: String,
    pub relative_path: String,
    pub is_new_file: bool,
    pub reasons: Vec<String>,
    pub before_code_lines: usize,
    pub after_code_lines: usize,
    pub before_max_fn_lines: usize,
    pub after_max_fn_lines: usize,
    #[serde(default)]
    pub before_max_fn_complexity: usize,
    #[serde(default)]
    pub after_max_fn_complexity: usize,
    pub before_complexity: usize,
    pub after_complexity: usize,
    pub before_test_ratio: f64,
    pub after_test_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReportDto {
    pub schema_version: String,
    pub verdict: String,
    pub degraded: bool,
    pub verdict_reasons: Vec<String>,
    pub before_repo: String,
    pub after_repo: String,
    pub before_overall: f64,
    pub after_overall: f64,
    pub deltas: ScoreDeltaDto,
    pub added_findings: Vec<FindingDto>,
    pub resolved_findings: Vec<FindingDto>,
    pub persisting_findings_count: usize,
    pub node_regressions: Vec<NodeChangeDto>,
    pub node_improvements: Vec<NodeChangeDto>,
    #[serde(default)]
    pub artifacts: GeneratedArtifactsDto,
}

pub fn diff_structured_reports(
    before: &StructuredReportDto,
    after: &StructuredReportDto,
) -> DiffReportDto {
    let before_snapshot = AnalysisSnapshot::from(before);
    let after_snapshot = AnalysisSnapshot::from(after);
    let diff = compare_snapshots(&before_snapshot, &after_snapshot);
    DiffReportDto::from(&diff)
}

impl From<&StructuredReportDto> for AnalysisSnapshot {
    fn from(dto: &StructuredReportDto) -> Self {
        Self {
            repo_name: dto.repo_name.clone(),
            overall_score: dto.scores.overall,
            volume_score: dto.scores.volume,
            coupling_score: dto.scores.coupling,
            complexity_score: dto.scores.complexity,
            test_score: dto.scores.test,
            volume_gini: dto.scores.volume_gini,
            group_volume_gini: dto.scores.group_volume_gini,
            tower_eccentricity: dto.shape_metrics.tower_eccentricity,
            polyhedron_isotropy: dto.shape_metrics.polyhedron_isotropy,
            total_code_lines: dto.summary.total_code_lines,
            total_test_lines: dto.summary.total_test_lines,
            prod_file_count: dto.summary.prod_file_count,
            folded_node_count: dto.summary.folded_node_count,
            core_node_count: dto.summary.core_node_count,
            thin_endpoint_count: dto.summary.thin_endpoint_count,
            fat_endpoint_count: dto.summary.fat_endpoint_count,
            cycle_count: dto.summary.cycle_count,
            mutual_group_pair_count: dto.summary.mutual_group_pair_count,
            findings: map_snapshot_findings(&dto.findings),
            nodes: map_snapshot_nodes(&dto.nodes),
        }
    }
}

fn map_snapshot_findings(findings: &[FindingDto]) -> Vec<SnapshotFinding> {
    findings
        .iter()
        .map(|f| SnapshotFinding {
            kind: f.kind.clone(),
            severity: f.severity.clone(),
            target_node_id: f.target_node_id.clone(),
            file_path: f.file_path.clone(),
            title: f.title.clone(),
            detail: f.detail.clone(),
        })
        .collect()
}

fn map_snapshot_nodes(nodes: &[NodeReportDto]) -> Vec<SnapshotNode> {
    nodes
        .iter()
        .map(|n| SnapshotNode {
            id: n.id.clone(),
            name: n.name.clone(),
            group_name: n.group_name.clone(),
            relative_path: n.relative_path.clone(),
            role: n.role.clone(),
            code_lines: n.code_lines,
            test_lines: n.test_lines,
            test_ratio: n.test_ratio,
            max_fn_lines: n.max_fn_lines,
            max_fn_complexity: n.max_fn_complexity,
            complexity_score: n.complexity_score,
            unsafe_count: n.unsafe_count,
            fan_in: n.fan_in,
            fan_out: n.fan_out,
            in_cycle: n.in_cycle,
        })
        .collect()
}

impl From<&ScoreDelta> for ScoreDeltaDto {
    fn from(d: &ScoreDelta) -> Self {
        Self {
            overall: round1(d.overall),
            volume: round1(d.volume),
            coupling: round1(d.coupling),
            complexity: round1(d.complexity),
            test: round1(d.test),
            volume_gini: round3(d.volume_gini),
            tower_eccentricity: round3(d.tower_eccentricity),
            polyhedron_isotropy: round3(d.polyhedron_isotropy),
            code_lines: d.code_lines,
            test_lines: d.test_lines,
            prod_files: d.prod_files,
            fat_endpoints: d.fat_endpoints,
            cycles: d.cycles,
            mutual_group_pairs: d.mutual_group_pairs,
        }
    }
}

impl From<&NodeChange> for NodeChangeDto {
    fn from(c: &NodeChange) -> Self {
        Self {
            node_id: c.node_id.clone(),
            relative_path: c.relative_path.clone(),
            is_new_file: c.is_new_file,
            reasons: c.reasons.clone(),
            before_code_lines: c.before_code_lines,
            after_code_lines: c.after_code_lines,
            before_max_fn_lines: c.before_max_fn_lines,
            after_max_fn_lines: c.after_max_fn_lines,
            before_max_fn_complexity: c.before_max_fn_complexity,
            after_max_fn_complexity: c.after_max_fn_complexity,
            before_complexity: c.before_complexity,
            after_complexity: c.after_complexity,
            before_test_ratio: round3(c.before_test_ratio),
            after_test_ratio: round3(c.after_test_ratio),
        }
    }
}

impl From<&DiffReport> for DiffReportDto {
    fn from(r: &DiffReport) -> Self {
        Self {
            schema_version: "2.0".to_string(),
            verdict: r.verdict.as_str().to_string(),
            degraded: r.verdict == DiffVerdict::Degraded,
            verdict_reasons: r.verdict_reasons.clone(),
            before_repo: r.before_repo.clone(),
            after_repo: r.after_repo.clone(),
            before_overall: round1(r.before_overall),
            after_overall: round1(r.after_overall),
            deltas: ScoreDeltaDto::from(&r.deltas),
            added_findings: r.added_findings.iter().map(finding_from_snapshot).collect(),
            resolved_findings: r
                .resolved_findings
                .iter()
                .map(finding_from_snapshot)
                .collect(),
            persisting_findings_count: r.persisting_findings_count,
            node_regressions: r.node_regressions.iter().map(NodeChangeDto::from).collect(),
            node_improvements: r
                .node_improvements
                .iter()
                .map(NodeChangeDto::from)
                .collect(),
            artifacts: GeneratedArtifactsDto::default(),
        }
    }
}

fn finding_from_snapshot(f: &SnapshotFinding) -> FindingDto {
    FindingDto {
        kind: f.kind.clone(),
        severity: f.severity.clone(),
        target_node_id: f.target_node_id.clone(),
        file_path: f.file_path.clone(),
        title: f.title.clone(),
        detail: f.detail.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::report_dto::analysis_dto::{
        ScoreSummaryDto, ShapeMetricsDto, SummaryMetricsDto,
    };

    fn sample_report(overall: f64, findings: Vec<FindingDto>) -> StructuredReportDto {
        StructuredReportDto {
            schema_version: "2.0".to_string(),
            repo_name: "demo".to_string(),
            root_path: "/tmp/demo".to_string(),
            languages: vec!["rust".to_string()],
            crate_names: vec!["demo".to_string()],
            summary: SummaryMetricsDto {
                total_code_lines: 300,
                total_test_lines: 100,
                prod_file_count: 3,
                folded_node_count: 3,
                group_count: 2,
                core_node_count: 3,
                thin_endpoint_count: 0,
                folded_cluster_count: 0,
                fat_endpoint_count: 0,
                max_depth_layer: 2,
                cycle_count: 0,
                mutual_group_pair_count: 0,
            },
            scores: ScoreSummaryDto {
                overall,
                volume: overall,
                coupling: overall,
                complexity: overall,
                test: overall,
                volume_gini: 0.2,
                group_volume_gini: 0.15,
            },
            shape_metrics: ShapeMetricsDto {
                tower_eccentricity: 0.05,
                tower_group_chords: 2,
                city_districts: 2,
                polyhedron_isotropy: 0.95,
                polyhedron_group_hulls: 2,
            },
            findings,
            cycles: Vec::new(),
            mutual_group_pairs: Vec::new(),
            groups: Vec::new(),
            nodes: Vec::new(),
            artifacts: GeneratedArtifactsDto::default(),
        }
    }

    #[test]
    fn diff_structured_reports_detects_improvement_and_degradation() {
        let finding = FindingDto {
            kind: "complexity_hotspot".to_string(),
            severity: "warning".to_string(),
            target_node_id: Some("demo::a".to_string()),
            file_path: Some("src/a.rs".to_string()),
            title: "hotspot".to_string(),
            detail: "too long".to_string(),
        };
        let before = sample_report(75.0, vec![finding]);
        let after = sample_report(82.0, Vec::new());

        let improved = diff_structured_reports(&before, &after);
        assert_eq!(improved.verdict, "improved");
        assert!(!improved.degraded);
        assert_eq!(improved.resolved_findings.len(), 1);

        let degraded = diff_structured_reports(&after, &before);
        assert_eq!(degraded.verdict, "degraded");
        assert!(degraded.degraded);
        assert_eq!(degraded.added_findings.len(), 1);
    }
}
