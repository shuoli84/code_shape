use crate::domain::balance::BalanceReport;
use crate::domain::city_layout::CityLayout;
use crate::domain::planar_layout::PlanarLayout;
use crate::domain::planar_polyhedron_layout::PlanarPolyhedronLayout;
use crate::domain::repo_graph::{DependencyEdge, GraphNode, GroupSummary};
use crate::domain::topology::TopologySummary;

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
