use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;

use crate::domain::repo_graph::{DependencyEdge, GraphNode, GroupSummary, NodeRole};

#[derive(Debug, Clone)]
pub struct PlanarSector {
    pub group_name: String,
    pub start_angle: f64,
    pub end_angle: f64,
    pub code_lines: usize,
    pub share: f64,
}

#[derive(Debug, Clone)]
pub struct PlanarRing {
    pub layer: usize,
    pub inner_radius: f64,
    pub outer_radius: f64,
}

#[derive(Debug, Clone)]
pub struct PlanarTile {
    pub node_id: String,
    pub group_name: String,
    pub layer: usize,
    pub start_angle: f64,
    pub end_angle: f64,
    pub inner_radius: f64,
    pub outer_radius: f64,
    pub center_x: f64,
    pub center_y: f64,
    pub mass: f64,
}

#[derive(Debug, Clone)]
pub struct PlanarChord {
    pub from_group: String,
    pub to_group: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub edge_count: usize,
    pub is_mutual: bool,
}

#[derive(Debug, Clone)]
pub struct PlanarLayout {
    pub inner_core_radius: f64,
    pub outer_radius: f64,
    pub sectors: Vec<PlanarSector>,
    pub rings: Vec<PlanarRing>,
    pub tiles: Vec<PlanarTile>,
    pub group_chords: Vec<PlanarChord>,
    pub center_of_mass: [f64; 2],
    pub eccentricity: f64,
}

pub fn compute_planar_layout(
    nodes: &[GraphNode],
    edges: &[DependencyEdge],
    groups: &[GroupSummary],
) -> PlanarLayout {
    let inner_core_radius = 112.0;
    let outer_radius = 420.0;
    if nodes.is_empty() {
        return PlanarLayout {
            inner_core_radius,
            outer_radius,
            sectors: Vec::new(),
            rings: Vec::new(),
            tiles: Vec::new(),
            group_chords: Vec::new(),
            center_of_mass: [0.0, 0.0],
            eccentricity: 0.0,
        };
    }

    let sectors = build_planar_sectors(nodes, groups);
    let max_layer = nodes.iter().map(|n| n.metrics.depth_layer).max().unwrap_or(0);
    let rings = build_planar_rings(max_layer, inner_core_radius + 14.0, outer_radius);
    let tiles = place_planar_tiles(nodes, &sectors, &rings);
    let (center_of_mass, eccentricity) = compute_planar_com(&tiles);
    let group_chords = build_group_chords(nodes, edges, &sectors, inner_core_radius - 3.0);

    PlanarLayout {
        inner_core_radius,
        outer_radius,
        sectors,
        rings,
        tiles,
        group_chords,
        center_of_mass,
        eccentricity,
    }
}

fn build_planar_sectors(nodes: &[GraphNode], groups: &[GroupSummary]) -> Vec<PlanarSector> {
    let active: Vec<&GroupSummary> = groups.iter().filter(|g| g.node_count > 0).collect();
    if active.is_empty() {
        return Vec::new();
    }

    let total_loc: usize = active.iter().map(|g| g.code_lines).sum::<usize>().max(1);
    let mut raw_weights: Vec<f64> = Vec::with_capacity(active.len());
    for g in &active {
        let core_loc: usize = nodes
            .iter()
            .filter(|n| n.group_name == g.name && n.role.contributes_to_core_mass())
            .map(|n| n.metrics.code_lines)
            .sum();
        let eff_loc = if core_loc > 0 { core_loc } else { g.code_lines };
        raw_weights.push((eff_loc.max(8) as f64).powf(0.58));
    }

    let min_span = ((2.0 * PI) / (active.len() as f64) * 0.28).min(0.10);
    let weight_sum: f64 = raw_weights.iter().sum::<f64>().max(1e-6);
    let spans_raw: Vec<f64> = raw_weights
        .iter()
        .map(|&w| ((w / weight_sum) * 2.0 * PI).max(min_span))
        .collect();
    let span_total: f64 = spans_raw.iter().sum::<f64>().max(1e-6);

    let mut sectors = Vec::with_capacity(active.len());
    let mut cursor = -PI * 0.5;
    for (idx, g) in active.iter().enumerate() {
        let span = spans_raw[idx] / span_total * (2.0 * PI);
        let gap = if active.len() > 1 {
            (0.016f64).min(span * 0.14)
        } else {
            0.0
        };
        sectors.push(PlanarSector {
            group_name: g.name.clone(),
            start_angle: cursor + gap * 0.5,
            end_angle: cursor + span - gap * 0.5,
            code_lines: g.code_lines,
            share: g.code_lines as f64 / total_loc as f64,
        });
        cursor += span;
    }
    sectors
}

fn build_planar_rings(max_layer: usize, start_r: f64, end_r: f64) -> Vec<PlanarRing> {
    let count = max_layer + 1;
    let total_r = (end_r - start_r).max(20.0);
    let band = total_r / (count as f64);
    let gap = (2.8f64).min(band * 0.14);

    (0..count)
        .map(|layer| {
            let inner = start_r + layer as f64 * band + gap * 0.5;
            let outer = start_r + (layer + 1) as f64 * band - gap * 0.5;
            PlanarRing {
                layer,
                inner_radius: inner,
                outer_radius: outer.max(inner + 2.0),
            }
        })
        .collect()
}

fn place_planar_tiles(
    nodes: &[GraphNode],
    sectors: &[PlanarSector],
    rings: &[PlanarRing],
) -> Vec<PlanarTile> {
    let sector_map: HashMap<&str, usize> = sectors
        .iter()
        .enumerate()
        .map(|(i, s)| (s.group_name.as_str(), i))
        .collect();

    let max_core_loc = nodes
        .iter()
        .filter(|n| n.role.contributes_to_core_mass())
        .map(|n| n.metrics.code_lines)
        .max()
        .unwrap_or(1)
        .max(1) as f64;

    let mut buckets: HashMap<(usize, usize), Vec<&GraphNode>> = HashMap::new();
    for node in nodes {
        let Some(&s_idx) = sector_map.get(node.group_name.as_str()) else {
            continue;
        };
        buckets
            .entry((s_idx, node.metrics.depth_layer))
            .or_default()
            .push(node);
    }

    let mut tiles = Vec::with_capacity(nodes.len());
    for ((s_idx, layer), mut cell) in buckets {
        let Some(sector) = sectors.get(s_idx) else {
            continue;
        };
        let Some(ring) = rings.get(layer) else {
            continue;
        };
        cell.sort_by(|a, b| {
            b.metrics
                .code_lines
                .cmp(&a.metrics.code_lines)
                .then_with(|| a.id.cmp(&b.id))
        });
        place_cell_tiles(&cell, sector, ring, max_core_loc, &mut tiles);
    }

    tiles.sort_by(|a, b| a.node_id.cmp(&b.node_id));
    tiles
}

fn place_cell_tiles(
    cell: &[&GraphNode],
    sector: &PlanarSector,
    ring: &PlanarRing,
    max_core_loc: f64,
    out: &mut Vec<PlanarTile>,
) {
    let avail_span = (sector.end_angle - sector.start_angle).max(0.01);
    let sub_tracks = (((cell.len() as f64) * 0.038 / avail_span).ceil() as usize).clamp(1, 4);
    let track_h = (ring.outer_radius - ring.inner_radius) / (sub_tracks as f64);
    let per_track = cell.len().div_ceil(sub_tracks);

    for (track_idx, chunk) in cell.chunks(per_track.max(1)).enumerate() {
        let t_in = ring.inner_radius + track_idx as f64 * track_h + 0.8;
        let t_out = (ring.inner_radius + (track_idx + 1) as f64 * track_h - 0.8).max(t_in + 1.5);
        let weights: Vec<f64> = chunk
            .iter()
            .map(|n| {
                let eff = if n.role.is_lightweight_endpoint() {
                    (n.cluster_members.len().max(1) as f64).ln_1p() * 18.0
                } else {
                    n.metrics.code_lines.max(6) as f64
                };
                eff.powf(0.45)
            })
            .collect();
        let w_sum: f64 = weights.iter().sum::<f64>().max(1e-6);

        let mut cursor = sector.start_angle;
        for (i, node) in chunk.iter().enumerate() {
            let span = (weights[i] / w_sum) * avail_span;
            let pad = if chunk.len() > 1 {
                (0.004f64).min(span * 0.16)
            } else {
                0.0
            };
            let a0 = cursor + pad * 0.5;
            let a1 = (cursor + span - pad * 0.5).max(a0 + 0.002);
            cursor += span;

            let (r0, r1, mass) = compute_tile_radial_span(node, t_in, t_out, max_core_loc);
            let mid_a = (a0 + a1) * 0.5;
            let mid_r = (r0 + r1) * 0.5;

            out.push(PlanarTile {
                node_id: node.id.clone(),
                group_name: node.group_name.clone(),
                layer: ring.layer,
                start_angle: a0,
                end_angle: a1,
                inner_radius: r0,
                outer_radius: r1,
                center_x: mid_r * mid_a.cos(),
                center_y: mid_r * mid_a.sin(),
                mass,
            });
        }
    }
}

fn compute_tile_radial_span(
    node: &GraphNode,
    t_in: f64,
    t_out: f64,
    max_core_loc: f64,
) -> (f64, f64, f64) {
    let h = (t_out - t_in).max(1.5);
    if node.role.is_lightweight_endpoint() || node.role == NodeRole::Wiring {
        let rim = (h * 0.48).max(2.0).min(h);
        return (t_out - rim, t_out, 0.0);
    }

    let ratio = (node.metrics.code_lines.max(1) as f64 / max_core_loc).clamp(0.04, 1.0);
    let fill = (0.56 + ratio.sqrt() * 0.44).clamp(0.56, 1.0);
    let actual_h = (h * fill).max(2.5);
    let mass = (node.metrics.code_lines.max(2) as f64) + (node.metrics.complexity_score as f64) * 1.5;
    (t_in, t_in + actual_h, mass)
}

fn compute_planar_com(tiles: &[PlanarTile]) -> ([f64; 2], f64) {
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sr = 0.0;
    let mut total_mass = 0.0;

    for t in tiles {
        if t.mass > 0.0 {
            sx += t.center_x * t.mass;
            sy += t.center_y * t.mass;
            sr += t.center_x.hypot(t.center_y) * t.mass;
            total_mass += t.mass;
        }
    }

    if total_mass <= 1e-9 && !tiles.is_empty() {
        for t in tiles {
            sx += t.center_x;
            sy += t.center_y;
            sr += t.center_x.hypot(t.center_y);
            total_mass += 1.0;
        }
    }

    if total_mass <= 1e-9 {
        return ([0.0, 0.0], 0.0);
    }
    let cx = sx / total_mass;
    let cy = sy / total_mass;
    let mean_r = (sr / total_mass).max(1.0);
    let eccentricity = (cx.hypot(cy) / mean_r).clamp(0.0, 1.0);
    ([cx, cy], eccentricity)
}

fn build_group_chords(
    nodes: &[GraphNode],
    edges: &[DependencyEdge],
    sectors: &[PlanarSector],
    anchor_r: f64,
) -> Vec<PlanarChord> {
    let node_map: HashMap<&str, &GraphNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let anchor_map: HashMap<&str, (f64, f64)> = sectors
        .iter()
        .map(|s| {
            let mid = (s.start_angle + s.end_angle) * 0.5;
            (s.group_name.as_str(), (anchor_r * mid.cos(), anchor_r * mid.sin()))
        })
        .collect();

    let mut directed: BTreeMap<(String, String), usize> = BTreeMap::new();
    for edge in edges {
        let (Some(u), Some(v)) = (
            node_map.get(edge.from_id.as_str()),
            node_map.get(edge.to_id.as_str()),
        ) else {
            continue;
        };
        if u.group_name == v.group_name || u.role == NodeRole::Wiring || v.role == NodeRole::Wiring {
            continue;
        }
        *directed
            .entry((u.group_name.clone(), v.group_name.clone()))
            .or_insert(0) += edge.weight.max(1);
    }

    let mut chords: Vec<PlanarChord> = Vec::new();
    let mut visited_mutual = std::collections::HashSet::new();

    for ((from_g, to_g), &cnt) in &directed {
        let rev = directed
            .get(&(to_g.clone(), from_g.clone()))
            .copied()
            .unwrap_or(0);
        let is_mutual = cnt >= 3 && rev >= 3;
        if is_mutual {
            let pair_key = if from_g < to_g {
                (from_g.clone(), to_g.clone())
            } else {
                (to_g.clone(), from_g.clone())
            };
            if !visited_mutual.insert(pair_key) {
                continue;
            }
        }
        let (Some(&(x1, y1)), Some(&(x2, y2))) =
            (anchor_map.get(from_g.as_str()), anchor_map.get(to_g.as_str()))
        else {
            continue;
        };
        chords.push(PlanarChord {
            from_group: from_g.clone(),
            to_group: to_g.clone(),
            x1,
            y1,
            x2,
            y2,
            edge_count: if is_mutual { cnt + rev } else { cnt },
            is_mutual,
        });
    }

    chords.sort_by(|a, b| {
        b.is_mutual
            .cmp(&a.is_mutual)
            .then_with(|| b.edge_count.cmp(&a.edge_count))
            .then_with(|| a.from_group.cmp(&b.from_group))
    });
    if chords.len() > 48 {
        chords.truncate(48);
    }
    chords
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_graph::{summarize_groups, NodeKind, NodeMetrics};

    fn make_node(id: &str, group: &str, loc: usize, layer: usize, role: NodeRole) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            name: id.to_string(),
            qualified_name: id.to_string(),
            crate_name: group.to_string(),
            group_name: group.to_string(),
            relative_path: format!("src/{group}/{id}.rs"),
            kind: NodeKind::File,
            role,
            parent_id: None,
            is_entry_or_wiring: role == NodeRole::Wiring,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: loc,
                depth_layer: layer,
                ..NodeMetrics::default()
            },
        }
    }

    #[test]
    fn symmetric_groups_produce_near_zero_planar_eccentricity() {
        let nodes = vec![
            make_node("a", "g1", 120, 0, NodeRole::Core),
            make_node("b", "g2", 120, 0, NodeRole::Core),
            make_node("c", "g3", 120, 0, NodeRole::Core),
            make_node("d", "g4", 120, 0, NodeRole::Core),
        ];
        let groups = summarize_groups(&nodes);
        let planar = compute_planar_layout(&nodes, &[], &groups);
        assert_eq!(planar.sectors.len(), 4);
        assert_eq!(planar.tiles.len(), 4);
        assert!(planar.eccentricity < 0.02);
    }

    #[test]
    fn skewed_group_shifts_planar_center_of_mass_and_keeps_tiles_in_bounds() {
        let mut nodes = vec![
            make_node("god", "g1", 2200, 0, NodeRole::Core),
            make_node("b", "g2", 40, 1, NodeRole::Core),
            make_node("c", "g3", 40, 1, NodeRole::Core),
            make_node("d", "g4", 40, 1, NodeRole::Core),
        ];
        for i in 0..18 {
            nodes.push(make_node(
                &format!("ep_{i}"),
                "g2",
                25,
                2,
                NodeRole::ThinEndpoint,
            ));
        }
        let groups = summarize_groups(&nodes);
        let planar = compute_planar_layout(&nodes, &[], &groups);
        assert!(planar.eccentricity > 0.65);
        for t in &planar.tiles {
            assert!(t.inner_radius >= planar.inner_core_radius);
            assert!(t.outer_radius <= planar.outer_radius + 0.01);
            assert!(t.end_angle > t.start_angle);
        }
    }
}
