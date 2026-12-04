#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn scale(self, factor: f64) -> Self {
        Self::new(self.x * factor, self.y * factor, self.z * factor)
    }

    pub fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

    pub fn horizontal_length(self) -> f64 {
        (self.x * self.x + self.z * self.z).sqrt()
    }

    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len <= 1e-9 {
            Self::ZERO
        } else {
            self.scale(1.0 / len)
        }
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Crate,
    Module,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRole {
    Core,
    Wiring,
    ThinEndpoint,
    FatEndpoint,
    EndpointCluster,
}

impl NodeRole {
    pub fn is_lightweight_endpoint(self) -> bool {
        matches!(self, NodeRole::ThinEndpoint | NodeRole::EndpointCluster)
    }

    pub fn contributes_to_core_mass(self) -> bool {
        matches!(self, NodeRole::Core | NodeRole::FatEndpoint)
    }
}

#[derive(Debug, Clone)]
pub struct ClusteredMember {
    pub id: String,
    pub name: String,
    pub relative_path: String,
    pub code_lines: usize,
    pub max_fn_lines: usize,
    pub test_lines: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    CrateDep,
    ModuleUse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeMode {
    Tower,
    City,
    Polyhedron,
}

#[derive(Debug, Clone, Default)]
pub struct NodeMetrics {
    pub code_lines: usize,
    pub comment_lines: usize,
    pub test_lines: usize,
    pub pub_items: usize,
    pub private_items: usize,
    pub fn_count: usize,
    pub max_fn_lines: usize,
    pub max_fn_complexity: usize,
    pub complexity_score: usize,
    pub unsafe_count: usize,
    pub test_fn_count: usize,
    pub fan_in: usize,
    pub fan_out: usize,
    pub instability: f64,
    pub depth_layer: usize,
    pub in_cycle: bool,
}

impl NodeMetrics {
    pub fn total_items(&self) -> usize {
        self.pub_items + self.private_items
    }

    pub fn test_ratio(&self) -> f64 {
        let denom = self.code_lines + self.test_lines;
        if denom == 0 {
            0.0
        } else {
            self.test_lines as f64 / denom as f64
        }
    }
}

#[derive(Debug, Clone)]
pub struct GraphNode {
    pub id: String,
    pub name: String,
    pub qualified_name: String,
    pub crate_name: String,
    pub group_name: String,
    pub relative_path: String,
    pub kind: NodeKind,
    pub role: NodeRole,
    pub parent_id: Option<String>,
    pub is_entry_or_wiring: bool,
    pub cluster_members: Vec<ClusteredMember>,
    pub metrics: NodeMetrics,
}

#[derive(Debug, Clone)]
pub struct DependencyEdge {
    pub from_id: String,
    pub to_id: String,
    pub weight: usize,
    pub kind: EdgeKind,
    pub is_cycle: bool,
    pub layer_delta: isize,
}

#[derive(Debug, Clone)]
pub struct RawScannedRepo {
    pub repo_name: String,
    pub root_path: String,
    pub languages: Vec<String>,
    pub crate_names: Vec<String>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<DependencyEdge>,
}

#[derive(Debug, Clone)]
pub struct GroupSummary {
    pub name: String,
    pub node_count: usize,
    pub code_lines: usize,
    pub test_lines: usize,
    pub pub_items: usize,
    pub unsafe_count: usize,
    pub cycle_nodes: usize,
}

pub fn summarize_groups(nodes: &[GraphNode]) -> Vec<GroupSummary> {
    let mut names: Vec<String> = Vec::new();
    for node in nodes {
        if !names.contains(&node.group_name) {
            names.push(node.group_name.clone());
        }
    }
    names.sort();

    names
        .into_iter()
        .map(|name| {
            let members: Vec<&GraphNode> = nodes.iter().filter(|n| n.group_name == name).collect();
            GroupSummary {
                name,
                node_count: members.len(),
                code_lines: members.iter().map(|n| n.metrics.code_lines).sum(),
                test_lines: members.iter().map(|n| n.metrics.test_lines).sum(),
                pub_items: members.iter().map(|n| n.metrics.pub_items).sum(),
                unsafe_count: members.iter().map(|n| n.metrics.unsafe_count).sum(),
                cycle_nodes: members.iter().filter(|n| n.metrics.in_cycle).count(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_operations_compute_expected_values() {
        let a = Vec3::new(3.0, 4.0, 0.0);
        let b = Vec3::new(0.0, 0.0, 5.0);
        assert!((a.length() - 5.0).abs() < 1e-9);
        let cross = a.cross(b);
        assert!((cross.x - 20.0).abs() < 1e-9);
        assert!((cross.y - -15.0).abs() < 1e-9);
        assert!(cross.z.abs() < 1e-9);
    }

    #[test]
    fn test_ratio_handles_zero_and_positive_lines() {
        let empty = NodeMetrics::default();
        assert_eq!(empty.test_ratio(), 0.0);

        let tested = NodeMetrics {
            code_lines: 60,
            test_lines: 40,
            ..NodeMetrics::default()
        };
        assert!((tested.test_ratio() - 0.4).abs() < 1e-9);
    }
}
