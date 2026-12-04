use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::domain::analysis::RepoAnalysis;
use crate::domain::balance::{ImbalanceKind, Severity};
use crate::domain::repo_graph::NodeRole;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GeneratedArtifactsDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_json: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_md: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagrams: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryMetricsDto {
    pub total_code_lines: usize,
    pub total_test_lines: usize,
    pub prod_file_count: usize,
    pub folded_node_count: usize,
    pub group_count: usize,
    pub core_node_count: usize,
    pub thin_endpoint_count: usize,
    pub folded_cluster_count: usize,
    pub fat_endpoint_count: usize,
    pub max_depth_layer: usize,
    pub cycle_count: usize,
    pub mutual_group_pair_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreSummaryDto {
    pub overall: f64,
    pub volume: f64,
    pub coupling: f64,
    pub complexity: f64,
    pub test: f64,
    pub volume_gini: f64,
    pub group_volume_gini: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeMetricsDto {
    pub tower_eccentricity: f64,
    pub tower_group_chords: usize,
    pub city_districts: usize,
    pub polyhedron_isotropy: f64,
    pub polyhedron_group_hulls: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FindingDto {
    pub kind: String,
    pub severity: String,
    pub target_node_id: Option<String>,
    pub file_path: Option<String>,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutualGroupPairDto {
    pub group_a: String,
    pub group_b: String,
    pub a_to_b: usize,
    pub b_to_a: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupReportDto {
    pub name: String,
    pub node_count: usize,
    pub code_lines: usize,
    pub test_lines: usize,
    pub pub_items: usize,
    pub unsafe_count: usize,
    pub cycle_nodes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeReportDto {
    pub id: String,
    pub name: String,
    pub group_name: String,
    pub relative_path: String,
    pub role: String,
    pub code_lines: usize,
    pub test_lines: usize,
    pub test_ratio: f64,
    pub pub_items: usize,
    pub fn_count: usize,
    pub max_fn_lines: usize,
    #[serde(default)]
    pub max_fn_complexity: usize,
    pub complexity_score: usize,
    pub unsafe_count: usize,
    pub fan_in: usize,
    pub fan_out: usize,
    pub instability: f64,
    pub depth_layer: usize,
    pub in_cycle: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredReportDto {
    pub schema_version: String,
    pub repo_name: String,
    pub root_path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    pub crate_names: Vec<String>,
    pub summary: SummaryMetricsDto,
    pub scores: ScoreSummaryDto,
    pub shape_metrics: ShapeMetricsDto,
    pub findings: Vec<FindingDto>,
    pub cycles: Vec<Vec<String>>,
    pub mutual_group_pairs: Vec<MutualGroupPairDto>,
    pub groups: Vec<GroupReportDto>,
    pub nodes: Vec<NodeReportDto>,
    #[serde(default)]
    pub artifacts: GeneratedArtifactsDto,
}

impl From<&RepoAnalysis> for StructuredReportDto {
    fn from(a: &RepoAnalysis) -> Self {
        Self {
            schema_version: "2.0".to_string(),
            repo_name: a.repo_name.clone(),
            root_path: a.root_path.clone(),
            languages: a.languages.clone(),
            crate_names: a.crate_names.clone(),
            summary: build_summary(a),
            scores: build_scores(a),
            shape_metrics: build_shape_metrics(a),
            findings: build_findings(a),
            cycles: a.raw.topology.cycles.clone(),
            mutual_group_pairs: build_mutual_group_pairs(a),
            groups: build_groups(a),
            nodes: build_nodes(a),
            artifacts: GeneratedArtifactsDto::default(),
        }
    }
}

fn build_summary(a: &RepoAnalysis) -> SummaryMetricsDto {
    let b = &a.balance;
    SummaryMetricsDto {
        total_code_lines: b.total_code_lines,
        total_test_lines: b.total_test_lines,
        prod_file_count: a.raw.nodes.len(),
        folded_node_count: a.folded.nodes.len(),
        group_count: a.folded.groups.len(),
        core_node_count: b.core_node_count,
        thin_endpoint_count: b.thin_endpoint_count,
        folded_cluster_count: b.folded_cluster_count,
        fat_endpoint_count: b.fat_endpoint_count,
        max_depth_layer: a.folded.topology.max_depth_layer,
        cycle_count: a.raw.topology.cycles.len(),
        mutual_group_pair_count: a.raw.topology.mutual_group_pairs.len(),
    }
}

fn build_scores(a: &RepoAnalysis) -> ScoreSummaryDto {
    let b = &a.balance;
    ScoreSummaryDto {
        overall: round1(b.overall_score),
        volume: round1(b.volume_score),
        coupling: round1(b.coupling_score),
        complexity: round1(b.complexity_score),
        test: round1(b.test_score),
        volume_gini: round3(b.volume_gini),
        group_volume_gini: round3(b.group_volume_gini),
    }
}

fn build_shape_metrics(a: &RepoAnalysis) -> ShapeMetricsDto {
    ShapeMetricsDto {
        tower_eccentricity: round3(a.folded.planar.eccentricity),
        tower_group_chords: a.folded.planar.group_chords.len(),
        city_districts: a.folded.city.districts.len(),
        polyhedron_isotropy: round3(a.folded.planar_polyhedron.isotropy),
        polyhedron_group_hulls: a.folded.planar_polyhedron.group_hulls.len(),
    }
}

fn build_findings(a: &RepoAnalysis) -> Vec<FindingDto> {
    let path_map: HashMap<&str, &str> = a
        .raw
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.relative_path.as_str()))
        .collect();

    a.balance
        .findings
        .iter()
        .map(|f| FindingDto {
            kind: format_finding_kind(f.kind).to_string(),
            severity: format_severity(f.severity).to_string(),
            target_node_id: f.target_node_id.clone(),
            file_path: f
                .target_node_id
                .as_deref()
                .and_then(|id| path_map.get(id).copied())
                .map(str::to_string),
            title: f.title.clone(),
            detail: f.detail.clone(),
        })
        .collect()
}

fn build_mutual_group_pairs(a: &RepoAnalysis) -> Vec<MutualGroupPairDto> {
    a.raw
        .topology
        .mutual_group_pairs
        .iter()
        .map(|p| MutualGroupPairDto {
            group_a: p.group_a.clone(),
            group_b: p.group_b.clone(),
            a_to_b: p.a_to_b,
            b_to_a: p.b_to_a,
        })
        .collect()
}

fn build_groups(a: &RepoAnalysis) -> Vec<GroupReportDto> {
    a.raw
        .groups
        .iter()
        .map(|g| GroupReportDto {
            name: g.name.clone(),
            node_count: g.node_count,
            code_lines: g.code_lines,
            test_lines: g.test_lines,
            pub_items: g.pub_items,
            unsafe_count: g.unsafe_count,
            cycle_nodes: g.cycle_nodes,
        })
        .collect()
}

fn build_nodes(a: &RepoAnalysis) -> Vec<NodeReportDto> {
    a.raw
        .nodes
        .iter()
        .map(|n| NodeReportDto {
            id: n.id.clone(),
            name: n.name.clone(),
            group_name: n.group_name.clone(),
            relative_path: n.relative_path.clone(),
            role: format_role(n.role).to_string(),
            code_lines: n.metrics.code_lines,
            test_lines: n.metrics.test_lines,
            test_ratio: round3(n.metrics.test_ratio()),
            pub_items: n.metrics.pub_items,
            fn_count: n.metrics.fn_count,
            max_fn_lines: n.metrics.max_fn_lines,
            max_fn_complexity: n.metrics.max_fn_complexity,
            complexity_score: n.metrics.complexity_score,
            unsafe_count: n.metrics.unsafe_count,
            fan_in: n.metrics.fan_in,
            fan_out: n.metrics.fan_out,
            instability: round3(n.metrics.instability),
            depth_layer: n.metrics.depth_layer,
            in_cycle: n.metrics.in_cycle,
        })
        .collect()
}

fn format_finding_kind(kind: ImbalanceKind) -> &'static str {
    match kind {
        ImbalanceKind::GodModule => "god_module",
        ImbalanceKind::FatEndpoint => "fat_endpoint",
        ImbalanceKind::DependencyCycle => "dependency_cycle",
        ImbalanceKind::MutualGroupCoupling => "mutual_group_coupling",
        ImbalanceKind::UnstableFoundation => "unstable_foundation",
        ImbalanceKind::ComplexityHotspot => "complexity_hotspot",
        ImbalanceKind::UnsafeCluster => "unsafe_cluster",
        ImbalanceKind::UntestedModule => "untested_module",
    }
}

fn format_severity(s: Severity) -> &'static str {
    match s {
        Severity::Warning => "warning",
        Severity::Critical => "critical",
    }
}

fn format_role(role: NodeRole) -> &'static str {
    match role {
        NodeRole::Core => "core",
        NodeRole::Wiring => "wiring",
        NodeRole::ThinEndpoint => "thin_endpoint",
        NodeRole::FatEndpoint => "fat_endpoint",
        NodeRole::EndpointCluster => "endpoint_cluster",
    }
}

pub(crate) fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub(crate) fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{GraphNode, NodeKind, NodeMetrics, RawScannedRepo};

    #[test]
    fn converts_repo_analysis_to_structured_report_dto_with_file_paths() {
        let raw = RawScannedRepo {
            repo_name: "sample".to_string(),
            root_path: "/tmp/sample".to_string(),
            languages: vec!["rust".to_string()],
            crate_names: vec!["sample".to_string()],
            nodes: vec![GraphNode {
                id: "sample::core::engine".to_string(),
                name: "engine".to_string(),
                qualified_name: "sample::core::engine".to_string(),
                crate_name: "sample".to_string(),
                group_name: "core".to_string(),
                relative_path: "src/core/engine.rs".to_string(),
                kind: NodeKind::File,
                role: NodeRole::Core,
                parent_id: None,
                is_entry_or_wiring: false,
                cluster_members: Vec::new(),
                metrics: NodeMetrics {
                    code_lines: 120,
                    test_lines: 0,
                    pub_items: 4,
                    fn_count: 3,
                    max_fn_lines: 115,
                    max_fn_complexity: 8,
                    complexity_score: 20,
                    ..NodeMetrics::default()
                },
            }],
            edges: Vec::new(),
        };

        let analysis = RepoAnalysis::from_raw(raw);
        let dto = StructuredReportDto::from(&analysis);

        assert_eq!(dto.schema_version, "2.0");
        assert_eq!(dto.summary.prod_file_count, 1);
        assert_eq!(dto.nodes[0].role, "core");
        assert!(dto
            .findings
            .iter()
            .any(|f| f.kind == "complexity_hotspot"
                && f.file_path.as_deref() == Some("src/core/engine.rs")));
        assert_eq!(round1(12.34), 12.3);
        assert_eq!(round3(0.1236), 0.124);
    }
}
