use std::path::Path;
use std::sync::Arc;

use crate::application::ports::{AppError, LanguageFilter, RepoScannerPort, ScanOptions};
use crate::domain::analysis::{RepoAnalysis, ShapeViewData};
use crate::domain::balance::evaluate_balance;
use crate::domain::city_layout::compute_city_layout;
use crate::domain::planar_layout::compute_planar_layout;
use crate::domain::planar_polyhedron_layout::compute_planar_polyhedron_layout;
use crate::domain::repo_graph::{summarize_groups, DependencyEdge, GraphNode, NodeRole};
use crate::domain::role_classifier::{build_folded_graph, classify_node_roles};
use crate::domain::topology::{analyze_topology, TopologySummary};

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
        let mut raw = self.scanner.scan_repo_with_options(repo_path, options)?;
        if raw.nodes.is_empty() {
            return Err(AppError::EmptyRepo(format!(
                "{} (lang={})",
                repo_path.display(),
                options.lang.display_name()
            )));
        }

        let raw_topology = analyze_topology(&mut raw.nodes, &mut raw.edges);
        classify_node_roles(&mut raw.nodes, &raw.edges);

        let (folded_nodes, folded_edges, folded_topology) =
            build_folded_graph(&raw.nodes, &raw.edges);
        let folded_cluster_count = folded_nodes
            .iter()
            .filter(|n| n.role == NodeRole::EndpointCluster)
            .count();

        let raw_groups = summarize_groups(&raw.nodes);
        let balance = evaluate_balance(
            &raw.nodes,
            &raw_groups,
            &raw_topology,
            folded_cluster_count,
        );

        let folded_view = build_view_data(folded_nodes, folded_edges, folded_topology);
        let raw_view = build_view_data(raw.nodes, raw.edges, raw_topology);

        Ok(RepoAnalysis {
            repo_name: raw.repo_name,
            root_path: raw.root_path,
            languages: raw.languages,
            crate_names: raw.crate_names,
            balance,
            folded: folded_view,
            raw: raw_view,
        })
    }
}

fn build_view_data(
    nodes: Vec<GraphNode>,
    edges: Vec<DependencyEdge>,
    topology: TopologySummary,
) -> ShapeViewData {
    let groups = summarize_groups(&nodes);
    let city = compute_city_layout(&nodes, &groups);
    let planar = compute_planar_layout(&nodes, &edges, &groups);
    let planar_polyhedron = compute_planar_polyhedron_layout(&nodes, &edges, &groups);
    ShapeViewData {
        groups,
        nodes,
        edges,
        topology,
        city,
        planar,
        planar_polyhedron,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{NodeKind, NodeMetrics, RawScannedRepo};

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

    #[test]
    fn analyze_use_case_orchestrates_folded_and_raw_layouts() {
        let uc = AnalyzeRepoUseCase::new(Arc::new(StubScanner));
        let res = uc.execute(Path::new("/tmp/stub")).expect("should succeed");
        assert_eq!(res.folded.nodes.len(), 1);
        assert_eq!(res.raw.nodes.len(), 1);
        assert_eq!(res.folded.planar.tiles.len(), 1);
        assert_eq!(res.folded.planar_polyhedron.nodes.len(), 1);
    }
}
