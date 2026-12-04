use crate::domain::balance::{evaluate_balance, BalanceReport};
use crate::domain::city_layout::{compute_city_layout, CityLayout};
use crate::domain::planar_layout::{compute_planar_layout, PlanarLayout};
use crate::domain::planar_polyhedron_layout::{
    compute_planar_polyhedron_layout, PlanarPolyhedronLayout,
};
use crate::domain::repo_graph::{
    summarize_groups, DependencyEdge, GraphNode, GroupSummary, NodeRole, RawScannedRepo,
};
use crate::domain::role_classifier::{build_folded_graph, classify_node_roles};
use crate::domain::topology::{analyze_topology, TopologySummary};

#[derive(Debug, Clone)]
pub struct ShapeViewData {
    pub groups: Vec<GroupSummary>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<DependencyEdge>,
    pub topology: TopologySummary,
    pub city: CityLayout,
    pub planar: PlanarLayout,
    pub planar_polyhedron: PlanarPolyhedronLayout,
}

impl ShapeViewData {
    pub fn from_graph(
        nodes: Vec<GraphNode>,
        edges: Vec<DependencyEdge>,
        topology: TopologySummary,
    ) -> Self {
        let groups = summarize_groups(&nodes);
        let city = compute_city_layout(&nodes, &groups);
        let planar = compute_planar_layout(&nodes, &edges, &groups);
        let planar_polyhedron = compute_planar_polyhedron_layout(&nodes, &edges, &groups);
        Self {
            groups,
            nodes,
            edges,
            topology,
            city,
            planar,
            planar_polyhedron,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RepoAnalysis {
    pub repo_name: String,
    pub root_path: String,
    pub languages: Vec<String>,
    pub crate_names: Vec<String>,
    pub balance: BalanceReport,
    pub folded: ShapeViewData,
    pub raw: ShapeViewData,
}

impl RepoAnalysis {
    pub fn from_raw(mut raw: RawScannedRepo) -> Self {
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

        let folded = ShapeViewData::from_graph(folded_nodes, folded_edges, folded_topology);
        let raw_view = ShapeViewData::from_graph(raw.nodes, raw.edges, raw_topology);

        Self {
            repo_name: raw.repo_name,
            root_path: raw.root_path,
            languages: raw.languages,
            crate_names: raw.crate_names,
            balance,
            folded,
            raw: raw_view,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{EdgeKind, NodeKind, NodeMetrics};

    fn make_node(id: &str, name: &str, group: &str, path: &str, loc: usize) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            name: name.to_string(),
            qualified_name: id.to_string(),
            crate_name: "demo".to_string(),
            group_name: group.to_string(),
            relative_path: path.to_string(),
            kind: NodeKind::File,
            role: NodeRole::Core,
            parent_id: None,
            is_entry_or_wiring: false,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: loc,
                test_lines: 20,
                pub_items: 2,
                fn_count: 2,
                max_fn_lines: 18,
                ..NodeMetrics::default()
            },
        }
    }

    #[test]
    fn from_raw_computes_topology_roles_balance_and_folded_views() {
        let raw = RawScannedRepo {
            repo_name: "demo".to_string(),
            root_path: "/tmp/demo".to_string(),
            languages: vec!["rust".to_string()],
            crate_names: vec!["demo".to_string()],
            nodes: vec![
                make_node("demo::domain::core", "core", "domain", "src/domain/core.rs", 90),
                make_node("demo::cli::a", "a", "cli", "src/cli/a.rs", 35),
                make_node("demo::cli::b", "b", "cli", "src/cli/b.rs", 40),
            ],
            edges: vec![
                DependencyEdge {
                    from_id: "demo::cli::a".to_string(),
                    to_id: "demo::domain::core".to_string(),
                    weight: 1,
                    kind: EdgeKind::ModuleUse,
                    is_cycle: false,
                    layer_delta: 0,
                },
                DependencyEdge {
                    from_id: "demo::cli::b".to_string(),
                    to_id: "demo::domain::core".to_string(),
                    weight: 1,
                    kind: EdgeKind::ModuleUse,
                    is_cycle: false,
                    layer_delta: 0,
                },
            ],
        };

        let analysis = RepoAnalysis::from_raw(raw);
        assert_eq!(analysis.raw.nodes.len(), 3);
        assert_eq!(analysis.folded.nodes.len(), 2);
        assert_eq!(analysis.balance.thin_endpoint_count, 2);
        assert_eq!(analysis.balance.folded_cluster_count, 1);
        assert_eq!(analysis.folded.planar.tiles.len(), 2);
        assert_eq!(analysis.folded.city.buildings.len(), 2);
        assert_eq!(analysis.folded.planar_polyhedron.nodes.len(), 2);
    }
}
