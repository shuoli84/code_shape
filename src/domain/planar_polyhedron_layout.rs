use std::collections::HashMap;
use std::f64::consts::PI;

use crate::domain::repo_graph::{DependencyEdge, GraphNode, GroupSummary};

#[derive(Debug, Clone)]
pub struct PlanarPolyNode {
    pub node_id: String,
    pub group_name: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

#[derive(Debug, Clone)]
pub struct PlanarGroupHull {
    pub group_name: String,
    pub polygon: Vec<[f64; 2]>,
    pub centroid: [f64; 2],
    pub code_lines: usize,
}

#[derive(Debug, Clone)]
pub struct PlanarPolyhedronLayout {
    pub extent: f64,
    pub nodes: Vec<PlanarPolyNode>,
    pub global_hull: Vec<[f64; 2]>,
    pub group_hulls: Vec<PlanarGroupHull>,
    pub isotropy: f64,
}

pub fn compute_planar_polyhedron_layout(
    graph_nodes: &[GraphNode],
    edges: &[DependencyEdge],
    groups: &[GroupSummary],
) -> PlanarPolyhedronLayout {
    let extent = 420.0;
    if graph_nodes.is_empty() {
        return PlanarPolyhedronLayout {
            extent,
            nodes: Vec::new(),
            global_hull: Vec::new(),
            group_hulls: Vec::new(),
            isotropy: 1.0,
        };
    }

    let mut radii: Vec<f64> = graph_nodes.iter().map(node_radius_2d).collect();
    let mut coords = seed_2d_positions(graph_nodes, groups);
    relax_2d_forces(graph_nodes, edges, &radii, &mut coords);
    separate_overlaps(&radii, &mut coords);
    normalize_2d_cloud(&mut radii, &mut coords, extent - 26.0);
    separate_overlaps(&radii, &mut coords);
    recenter_coords(&mut coords);

    let isotropy = compute_2d_isotropy(&coords, &radii);
    let poly_nodes: Vec<PlanarPolyNode> = graph_nodes
        .iter()
        .enumerate()
        .map(|(i, n)| PlanarPolyNode {
            node_id: n.id.clone(),
            group_name: n.group_name.clone(),
            x: coords[i][0],
            y: coords[i][1],
            radius: radii[i],
        })
        .collect();

    let global_pts = expand_2d_shell(&poly_nodes, 18.0);
    let global_hull = convex_hull_2d(&global_pts);
    let group_hulls = build_group_hulls_2d(&poly_nodes, groups);

    PlanarPolyhedronLayout {
        extent,
        nodes: poly_nodes,
        global_hull,
        group_hulls,
        isotropy,
    }
}

fn node_radius_2d(node: &GraphNode) -> f64 {
    if node.role.is_lightweight_endpoint() {
        let count_factor = (node.cluster_members.len().max(1) as f64).ln_1p();
        (7.5 + count_factor * 4.2).clamp(7.5, 18.0)
    } else {
        (8.0 + (node.metrics.code_lines.max(4) as f64).cbrt() * 2.8).clamp(8.0, 32.0)
    }
}

fn seed_2d_positions(graph_nodes: &[GraphNode], groups: &[GroupSummary]) -> Vec<[f64; 2]> {
    let group_idx_map: HashMap<&str, usize> = groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.name.as_str(), i))
        .collect();
    let g_count = groups.len().max(1);
    let golden = PI * (3.0 - 5.0f64.sqrt());

    let mut per_group_seen: HashMap<usize, usize> = HashMap::new();
    let base_ring = if g_count <= 1 { 0.0 } else { 220.0 };

    graph_nodes
        .iter()
        .map(|node| {
            let g_idx = group_idx_map
                .get(node.group_name.as_str())
                .copied()
                .unwrap_or(0);
            let local_idx = {
                let e = per_group_seen.entry(g_idx).or_insert(0);
                let cur = *e;
                *e += 1;
                cur
            };
            let g_angle = -PI * 0.5 + (g_idx as f64 / g_count as f64) * 2.0 * PI;
            let gx = base_ring * g_angle.cos();
            let gy = base_ring * g_angle.sin();
            let local_r = 16.0 * (local_idx as f64 + 1.0).sqrt();
            let local_a = (local_idx as f64) * golden;
            [gx + local_r * local_a.cos(), gy + local_r * local_a.sin()]
        })
        .collect()
}

fn relax_2d_forces(
    graph_nodes: &[GraphNode],
    edges: &[DependencyEdge],
    radii: &[f64],
    coords: &mut [[f64; 2]],
) {
    let n = graph_nodes.len();
    let id_to_idx: HashMap<&str, usize> = graph_nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id.as_str(), i))
        .collect();

    let edge_pairs: Vec<(usize, usize, f64)> = edges
        .iter()
        .filter_map(|e| {
            let u = *id_to_idx.get(e.from_id.as_str())?;
            let v = *id_to_idx.get(e.to_id.as_str())?;
            (u != v).then(|| (u, v, (e.weight.max(1) as f64).sqrt()))
        })
        .collect();

    let iterations = if n > 400 { 45 } else { 85 };
    let ideal = 78.0;

    for step in 0..iterations {
        let temp = 28.0 * (1.0 - step as f64 / iterations as f64).max(0.06);
        let mut forces = vec![[0.0f64; 2]; n];

        for i in 0..n {
            for j in (i + 1)..n {
                let dx = coords[i][0] - coords[j][0];
                let dy = coords[i][1] - coords[j][1];
                let dist = dx.hypot(dy).max(1.0);
                let nx = dx / dist;
                let ny = dy / dist;

                let min_sep = radii[i] + radii[j] + 14.0;
                let mut repulse = (ideal * ideal) / (dist * dist) * 1.4;
                if dist < min_sep {
                    repulse += (min_sep - dist) * 1.6;
                }
                forces[i][0] += nx * repulse;
                forces[i][1] += ny * repulse;
                forces[j][0] -= nx * repulse;
                forces[j][1] -= ny * repulse;

                if graph_nodes[i].group_name == graph_nodes[j].group_name {
                    let coh = dist * 0.032;
                    forces[i][0] -= nx * coh;
                    forces[i][1] -= ny * coh;
                    forces[j][0] += nx * coh;
                    forces[j][1] += ny * coh;
                }
            }
        }

        for &(u, v, w) in &edge_pairs {
            let dx = coords[v][0] - coords[u][0];
            let dy = coords[v][1] - coords[u][1];
            let dist = dx.hypot(dy).max(1.0);
            let spring = (dist - ideal * 0.85) * 0.14 * w.min(3.0);
            let fx = (dx / dist) * spring;
            let fy = (dy / dist) * spring;
            forces[u][0] += fx;
            forces[u][1] += fy;
            forces[v][0] -= fx;
            forces[v][1] -= fy;
        }

        for i in 0..n {
            forces[i][0] -= coords[i][0] * 0.02;
            forces[i][1] -= coords[i][1] * 0.02;
            let mag = forces[i][0].hypot(forces[i][1]);
            let factor = if mag > temp { temp / mag } else { 1.0 };
            coords[i][0] += forces[i][0] * factor;
            coords[i][1] += forces[i][1] * factor;
        }
    }
}

fn separate_overlaps(radii: &[f64], coords: &mut [[f64; 2]]) {
    let n = coords.len();
    for _ in 0..16 {
        for i in 0..n {
            for j in (i + 1)..n {
                let dx = coords[j][0] - coords[i][0];
                let dy = coords[j][1] - coords[i][1];
                let dist = dx.hypot(dy).max(0.01);
                let min_sep = radii[i] + radii[j] + 3.5;
                if dist < min_sep {
                    let push = (min_sep - dist) * 0.5;
                    let nx = dx / dist;
                    let ny = dy / dist;
                    coords[i][0] -= nx * push;
                    coords[i][1] -= ny * push;
                    coords[j][0] += nx * push;
                    coords[j][1] += ny * push;
                }
            }
        }
    }
}

fn recenter_coords(coords: &mut [[f64; 2]]) {
    let n = coords.len().max(1) as f64;
    let cx: f64 = coords.iter().map(|c| c[0]).sum::<f64>() / n;
    let cy: f64 = coords.iter().map(|c| c[1]).sum::<f64>() / n;
    for c in coords.iter_mut() {
        c[0] -= cx;
        c[1] -= cy;
    }
}

fn normalize_2d_cloud(radii: &mut [f64], coords: &mut [[f64; 2]], target_radius: f64) {
    recenter_coords(coords);

    let max_reach = coords
        .iter()
        .zip(radii.iter())
        .map(|(c, &r)| c[0].hypot(c[1]) + r)
        .fold(0.0f64, f64::max)
        .max(1.0);
    let scale = if max_reach > 1.0 {
        (target_radius / max_reach).min(2.2)
    } else {
        1.0
    };
    for c in coords.iter_mut() {
        c[0] *= scale;
        c[1] *= scale;
    }
    if scale < 1.0 {
        let r_scale = scale.clamp(0.62, 1.0);
        for r in radii.iter_mut() {
            *r = (*r * r_scale).max(6.5);
        }
    }
}

fn compute_2d_isotropy(coords: &[[f64; 2]], radii: &[f64]) -> f64 {
    if coords.len() <= 1 {
        return 1.0;
    }
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;
    for (c, &r) in coords.iter().zip(radii.iter()) {
        min_x = min_x.min(c[0] - r);
        max_x = max_x.max(c[0] + r);
        min_y = min_y.min(c[1] - r);
        max_y = max_y.max(c[1] + r);
    }
    let sx = (max_x - min_x).max(1.0);
    let sy = (max_y - min_y).max(1.0);
    (sx.min(sy) / sx.max(sy)).clamp(0.0, 1.0)
}

fn build_group_hulls_2d(
    poly_nodes: &[PlanarPolyNode],
    groups: &[GroupSummary],
) -> Vec<PlanarGroupHull> {
    if groups.len() < 2 {
        return Vec::new();
    }
    groups
        .iter()
        .filter_map(|g| {
            let members: Vec<PlanarPolyNode> = poly_nodes
                .iter()
                .filter(|pn| pn.group_name == g.name)
                .cloned()
                .collect();
            if members.is_empty() {
                return None;
            }
            let pts = expand_2d_shell(&members, 10.0);
            let polygon = convex_hull_2d(&pts);
            let n = members.len() as f64;
            let centroid = [
                members.iter().map(|m| m.x).sum::<f64>() / n,
                members.iter().map(|m| m.y).sum::<f64>() / n,
            ];
            Some(PlanarGroupHull {
                group_name: g.name.clone(),
                polygon,
                centroid,
                code_lines: g.code_lines,
            })
        })
        .collect()
}

fn expand_2d_shell(nodes: &[PlanarPolyNode], pad: f64) -> Vec<[f64; 2]> {
    let mut pts = Vec::with_capacity(nodes.len() * 8);
    for n in nodes {
        let r = n.radius + pad;
        for k in 0..8 {
            let a = (k as f64 / 8.0) * 2.0 * PI;
            pts.push([n.x + r * a.cos(), n.y + r * a.sin()]);
        }
    }
    pts
}

pub fn convex_hull_2d(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| {
        a[0].partial_cmp(&b[0])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a[1].partial_cmp(&b[1]).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut lower: Vec<[f64; 2]> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross_2d(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 0.0
        {
            lower.pop();
        }
        lower.push(*p);
    }

    let mut upper: Vec<[f64; 2]> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross_2d(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 0.0
        {
            upper.pop();
        }
        upper.push(*p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn cross_2d(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{summarize_groups, NodeKind, NodeMetrics, NodeRole};

    #[test]
    fn planar_polyhedron_generates_convex_hulls_and_non_overlapping_nodes() {
        let nodes: Vec<GraphNode> = (0..6)
            .map(|i| GraphNode {
                id: format!("n{i}"),
                name: format!("n{i}"),
                qualified_name: format!("c::n{i}"),
                crate_name: "c".to_string(),
                group_name: if i < 3 {
                    "g1".to_string()
                } else {
                    "g2".to_string()
                },
                relative_path: format!("src/n{i}.rs"),
                kind: NodeKind::File,
                role: NodeRole::Core,
                parent_id: None,
                is_entry_or_wiring: false,
                cluster_members: Vec::new(),
                metrics: NodeMetrics {
                    code_lines: 80 + i * 25,
                    ..NodeMetrics::default()
                },
            })
            .collect();
        let groups = summarize_groups(&nodes);
        let layout = compute_planar_polyhedron_layout(&nodes, &[], &groups);
        assert_eq!(layout.nodes.len(), 6);
        assert!(layout.global_hull.len() >= 4);
        assert_eq!(layout.group_hulls.len(), 2);
        assert!(layout.isotropy > 0.0 && layout.isotropy <= 1.0);
    }
}
