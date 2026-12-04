use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use cargo_metadata::MetadataCommand;
use ignore::WalkBuilder;

use crate::application::ports::{AppError, RepoScannerPort, ScanOptions};
use crate::domain::repo_graph::{
    DependencyEdge, EdgeKind, GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo,
};
use crate::infrastructure::exclude_matcher::ExcludeMatcher;
use crate::infrastructure::syn_parser::{parse_rust_source, ParsedRustFile};

pub struct CargoRepoScanner;

impl CargoRepoScanner {
    pub fn new() -> Self {
        Self
    }

    pub fn scan_repo_optional(&self, path: &Path) -> Result<Option<RawScannedRepo>, AppError> {
        self.scan_repo_optional_with_excludes(path, &ExcludeMatcher::default())
    }

    pub fn scan_repo_optional_with_excludes(
        &self,
        path: &Path,
        excludes: &ExcludeMatcher,
    ) -> Result<Option<RawScannedRepo>, AppError> {
        let repo_root = resolve_repo_root(path)?;
        let repo_name = repo_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("rust_repo")
            .to_string();

        let crates = discover_crates(&repo_root, &repo_name);
        let crate_ident_set: HashSet<String> = crates.iter().map(|c| c.ident.clone()).collect();
        let (units, external_tests) = scan_all_crates(&repo_root, &crates, excludes);
        if units.is_empty() {
            return Ok(None);
        }

        let node_index_by_id: HashMap<String, usize> = units
            .iter()
            .enumerate()
            .map(|(idx, u)| (u.node_id.clone(), idx))
            .collect();

        let mut nodes = build_graph_nodes(&units, crates.len() > 1, &node_index_by_id);
        credit_external_tests(
            &external_tests,
            &crate_ident_set,
            &node_index_by_id,
            &mut nodes,
        );
        let edges = build_dependency_edges(&units, &crates, &crate_ident_set, &node_index_by_id);

        Ok(Some(RawScannedRepo {
            repo_name,
            root_path: repo_root.display().to_string(),
            languages: vec!["rust".to_string()],
            crate_names: crates.into_iter().map(|c| c.name).collect(),
            nodes,
            edges,
        }))
    }
}

impl Default for CargoRepoScanner {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
struct DiscoveredCrate {
    name: String,
    ident: String,
    root_dir: PathBuf,
    dep_idents: Vec<String>,
}

#[derive(Debug, Clone)]
struct ScannedFileUnit {
    node_id: String,
    short_name: String,
    crate_name: String,
    crate_ident: String,
    module_segments: Vec<String>,
    top_module: String,
    relative_path: String,
    is_entry_or_wiring: bool,
    parsed: ParsedRustFile,
}

#[derive(Debug, Clone)]
struct ExternalTestUnit {
    crate_ident: String,
    owner_node_id: Option<String>,
    parent_module_prefix: Option<String>,
    parsed: ParsedRustFile,
}

impl RepoScannerPort for CargoRepoScanner {
    fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
        self.scan_repo_optional(path)?
            .ok_or_else(|| AppError::EmptyRepo(format!("{} (lang=Rust)", path.display())))
    }

    fn scan_repo_with_options(
        &self,
        path: &Path,
        options: &ScanOptions,
    ) -> Result<RawScannedRepo, AppError> {
        let excludes = ExcludeMatcher::new(&options.excludes);
        self.scan_repo_optional_with_excludes(path, &excludes)?
            .ok_or_else(|| AppError::EmptyRepo(format!("{} (lang=Rust)", path.display())))
    }
}

fn resolve_repo_root(path: &Path) -> Result<PathBuf, AppError> {
    let canonical = fs::canonicalize(path)
        .map_err(|e| AppError::InvalidPath(format!("{} ({e})", path.display())))?;
    if canonical.is_file() {
        canonical
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| AppError::InvalidPath(canonical.display().to_string()))
    } else {
        Ok(canonical)
    }
}

fn scan_all_crates(
    repo_root: &Path,
    crates: &[DiscoveredCrate],
    excludes: &ExcludeMatcher,
) -> (Vec<ScannedFileUnit>, Vec<ExternalTestUnit>) {
    let mut units = Vec::new();
    let mut external_tests = Vec::new();

    for krate in crates {
        scan_single_crate(
            repo_root,
            krate,
            crates,
            excludes,
            &mut units,
            &mut external_tests,
        );
    }

    (units, external_tests)
}

fn scan_single_crate(
    repo_root: &Path,
    krate: &DiscoveredCrate,
    all_crates: &[DiscoveredCrate],
    excludes: &ExcludeMatcher,
    units: &mut Vec<ScannedFileUnit>,
    external_tests: &mut Vec<ExternalTestUnit>,
) {
    let rs_files = collect_rs_files(repo_root, &krate.root_dir, all_crates, excludes);
    let has_lib = rs_files
        .iter()
        .any(|p| p.strip_prefix(&krate.root_dir).ok() == Some(Path::new("src/lib.rs")));

    let mut path_based_tests: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut prod_candidates: Vec<(PathBuf, PathBuf, ScannedFileUnit)> = Vec::new();
    let mut cfg_test_owners: HashMap<PathBuf, String> = HashMap::new();

    for file_path in rs_files {
        let Ok(rel_to_crate) = file_path.strip_prefix(&krate.root_dir) else {
            continue;
        };
        if is_test_path(rel_to_crate) {
            path_based_tests.push((file_path.clone(), rel_to_crate.to_path_buf()));
            continue;
        }
        let Ok(source) = fs::read_to_string(&file_path) else {
            continue;
        };
        let parsed = parse_rust_source(&source, false);
        let unit = build_file_unit(repo_root, krate, &file_path, rel_to_crate, has_lib, parsed);

        for sub_ref in &unit.parsed.test_only_submodules {
            for target_path in resolve_cfg_test_file_candidates(&file_path, sub_ref) {
                cfg_test_owners.insert(target_path, unit.node_id.clone());
            }
        }
        let rel_owned = rel_to_crate.to_path_buf();
        prod_candidates.push((file_path, rel_owned, unit));
    }

    // Separate production files vs files referenced exclusively via `#[cfg(test)] mod`
    for (file_path, rel_to_crate, unit) in prod_candidates {
        let canon = fs::canonicalize(&file_path).unwrap_or(file_path.clone());
        if let Some(owner_id) = cfg_test_owners.get(&canon).or_else(|| cfg_test_owners.get(&file_path)) {
            if let Ok(source) = fs::read_to_string(&file_path) {
                external_tests.push(ExternalTestUnit {
                    crate_ident: krate.ident.clone(),
                    owner_node_id: Some(owner_id.clone()),
                    parent_module_prefix: derive_parent_module_prefix(&krate.ident, &rel_to_crate),
                    parsed: parse_rust_source(&source, true),
                });
            }
        } else {
            units.push(unit);
        }
    }

    for (file_path, rel_to_crate) in path_based_tests {
        let Ok(source) = fs::read_to_string(&file_path) else {
            continue;
        };
        let canon = fs::canonicalize(&file_path).unwrap_or(file_path.clone());
        let owner_node_id = cfg_test_owners
            .get(&canon)
            .or_else(|| cfg_test_owners.get(&file_path))
            .cloned();
        external_tests.push(ExternalTestUnit {
            crate_ident: krate.ident.clone(),
            owner_node_id,
            parent_module_prefix: derive_parent_module_prefix(&krate.ident, &rel_to_crate),
            parsed: parse_rust_source(&source, true),
        });
    }
}

fn is_test_path(rel_to_crate: &Path) -> bool {
    let parts: Vec<String> = rel_to_crate
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(|s| s.to_ascii_lowercase()))
        .collect();
    if parts.first().map(String::as_str) == Some("tests") {
        return true;
    }
    for part in &parts {
        let stem = part.trim_end_matches(".rs");
        if matches!(stem, "tests" | "test_support")
            || stem.ends_with("_tests")
            || stem.ends_with("_test")
        {
            return true;
        }
    }
    false
}

fn resolve_cfg_test_file_candidates(declaring_file: &Path, sub_ref: &str) -> Vec<PathBuf> {
    let Some(parent_dir) = declaring_file.parent() else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    if sub_ref.ends_with(".rs") || sub_ref.contains('/') {
        let p = parent_dir.join(sub_ref);
        candidates.push(fs::canonicalize(&p).unwrap_or(p));
    } else {
        let file_stem = declaring_file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let bases = if matches!(file_stem, "mod" | "lib" | "main") {
            vec![parent_dir.to_path_buf()]
        } else {
            vec![parent_dir.join(file_stem), parent_dir.to_path_buf()]
        };
        for base in bases {
            for rel in [format!("{sub_ref}.rs"), format!("{sub_ref}/mod.rs")] {
                let p = base.join(rel);
                candidates.push(fs::canonicalize(&p).unwrap_or(p));
            }
        }
    }
    candidates
}

fn derive_parent_module_prefix(crate_ident: &str, rel_to_crate: &Path) -> Option<String> {
    let stripped = rel_to_crate.strip_prefix("src").ok()?;
    let mut parts: Vec<String> = stripped
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
        .collect();
    let _file = parts.pop();
    while let Some(last) = parts.last() {
        let lower = last.to_ascii_lowercase();
        if matches!(lower.as_str(), "tests" | "test_support") {
            parts.pop();
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("{crate_ident}::{}", parts.join("::")))
    }
}

fn build_file_unit(
    repo_root: &Path,
    krate: &DiscoveredCrate,
    file_path: &Path,
    rel_to_crate: &Path,
    has_lib: bool,
    parsed: ParsedRustFile,
) -> ScannedFileUnit {
    let (module_segments, short_name, top_module, is_entry) =
        derive_module_identity(rel_to_crate, has_lib);

    let mut full_segments = vec![krate.ident.clone()];
    full_segments.extend(module_segments.iter().cloned());
    let is_wiring = is_entry
        || ((short_name == "mod" || short_name == "lib")
            && parsed.code_lines <= 35
            && parsed.fn_count <= 1);

    let relative_path = file_path
        .strip_prefix(repo_root)
        .unwrap_or(file_path)
        .to_string_lossy()
        .replace('\\', "/");

    ScannedFileUnit {
        node_id: full_segments.join("::"),
        short_name,
        crate_name: krate.name.clone(),
        crate_ident: krate.ident.clone(),
        module_segments,
        top_module,
        relative_path,
        is_entry_or_wiring: is_wiring,
        parsed,
    }
}

fn build_graph_nodes(
    units: &[ScannedFileUnit],
    multi_crate: bool,
    node_index_by_id: &HashMap<String, usize>,
) -> Vec<GraphNode> {
    units
        .iter()
        .map(|u| GraphNode {
            id: u.node_id.clone(),
            name: u.short_name.clone(),
            qualified_name: u.node_id.clone(),
            crate_name: u.crate_name.clone(),
            group_name: if multi_crate {
                u.crate_name.clone()
            } else {
                u.top_module.clone()
            },
            relative_path: u.relative_path.clone(),
            kind: NodeKind::File,
            role: if u.is_entry_or_wiring {
                NodeRole::Wiring
            } else {
                NodeRole::Core
            },
            parent_id: compute_parent_node_id(&u.crate_ident, &u.module_segments, node_index_by_id),
            is_entry_or_wiring: u.is_entry_or_wiring,
            cluster_members: Vec::new(),
            metrics: NodeMetrics {
                code_lines: u.parsed.code_lines,
                comment_lines: u.parsed.comment_lines,
                test_lines: u.parsed.test_lines,
                pub_items: u.parsed.pub_items,
                private_items: u.parsed.private_items,
                fn_count: u.parsed.fn_count,
                max_fn_lines: u.parsed.max_fn_lines,
                max_fn_complexity: u.parsed.max_fn_complexity,
                complexity_score: u.parsed.complexity_score,
                unsafe_count: u.parsed.unsafe_count,
                test_fn_count: u.parsed.test_fn_count,
                ..NodeMetrics::default()
            },
        })
        .collect()
}

fn credit_external_tests(
    external_tests: &[ExternalTestUnit],
    crate_ident_set: &HashSet<String>,
    node_index_by_id: &HashMap<String, usize>,
    nodes: &mut [GraphNode],
) {
    for ext in external_tests {
        let mut targets: Vec<usize> = Vec::new();
        if let Some(owner_id) = &ext.owner_node_id {
            if let Some(&idx) = node_index_by_id.get(owner_id) {
                targets.push(idx);
            }
        }

        if targets.is_empty() {
            for use_path in &ext.parsed.use_paths {
                if let Some(target_id) = resolve_use_target(
                    &ext.crate_ident,
                    &[],
                    use_path,
                    crate_ident_set,
                    node_index_by_id,
                ) {
                    if let Some(&idx) = node_index_by_id.get(&target_id) {
                        if !targets.contains(&idx) {
                            targets.push(idx);
                        }
                    }
                }
            }
        }

        if targets.is_empty() {
            if let Some(prefix) = &ext.parent_module_prefix {
                let scoped_prefix = format!("{prefix}::");
                targets = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.id == *prefix || n.id.starts_with(&scoped_prefix))
                    .map(|(idx, _)| idx)
                    .collect();
            }
        }

        if !targets.is_empty() {
            let count = targets.len();
            let lines_each = ext.parsed.test_lines / count;
            let lines_rem = ext.parsed.test_lines % count;
            let fns_each = ext.parsed.test_fn_count / count;
            let fns_rem = ext.parsed.test_fn_count % count;
            for (pos, idx) in targets.into_iter().enumerate() {
                nodes[idx].metrics.test_lines += lines_each + usize::from(pos < lines_rem);
                nodes[idx].metrics.test_fn_count += fns_each + usize::from(pos < fns_rem);
            }
        }
    }
}

fn build_dependency_edges(
    units: &[ScannedFileUnit],
    crates: &[DiscoveredCrate],
    crate_ident_set: &HashSet<String>,
    node_index_by_id: &HashMap<String, usize>,
) -> Vec<DependencyEdge> {
    let mut edge_weights: BTreeMap<(String, String), (usize, EdgeKind)> = BTreeMap::new();
    let mut crate_pair_covered: HashSet<(String, String)> = HashSet::new();

    for unit in units {
        for use_path in &unit.parsed.use_paths {
            let Some(target_id) = resolve_use_target(
                &unit.crate_ident,
                &unit.module_segments,
                use_path,
                crate_ident_set,
                node_index_by_id,
            ) else {
                continue;
            };
            if target_id == unit.node_id {
                continue;
            }
            let target_crate = target_id.split("::").next().unwrap_or("").to_string();
            let kind = if target_crate != unit.crate_ident {
                crate_pair_covered.insert((unit.crate_ident.clone(), target_crate));
                EdgeKind::CrateDep
            } else {
                EdgeKind::ModuleUse
            };
            edge_weights
                .entry((unit.node_id.clone(), target_id))
                .or_insert((0, kind))
                .0 += 1;
        }
    }

    for krate in crates {
        for dep_ident in &krate.dep_idents {
            if crate_ident_set.contains(dep_ident)
                && !crate_pair_covered.contains(&(krate.ident.clone(), dep_ident.clone()))
            {
                let from_root = find_crate_entry_node(&krate.ident, node_index_by_id);
                let to_root = find_crate_entry_node(dep_ident, node_index_by_id);
                if let (Some(f), Some(t)) = (from_root, to_root) {
                    if f != t {
                        edge_weights.entry((f, t)).or_insert((1, EdgeKind::CrateDep));
                    }
                }
            }
        }
    }

    edge_weights
        .into_iter()
        .map(|((from_id, to_id), (weight, kind))| DependencyEdge {
            from_id,
            to_id,
            weight,
            kind,
            is_cycle: false,
            layer_delta: 0,
        })
        .collect()
}

fn discover_crates(repo_root: &Path, fallback_name: &str) -> Vec<DiscoveredCrate> {
    let manifest_path = repo_root.join("Cargo.toml");
    if manifest_path.exists() {
        if let Ok(meta) = MetadataCommand::new()
            .manifest_path(&manifest_path)
            .no_deps()
            .exec()
        {
            let ws_members: HashSet<_> = meta.workspace_members.iter().collect();
            let mut crates: Vec<DiscoveredCrate> = meta
                .packages
                .iter()
                .filter(|pkg| ws_members.contains(&pkg.id))
                .filter_map(|pkg| {
                    let raw_dir = pkg.manifest_path.parent()?.as_std_path();
                    let root_dir =
                        fs::canonicalize(raw_dir).unwrap_or_else(|_| raw_dir.to_path_buf());
                    if !root_dir.starts_with(repo_root) {
                        return None;
                    }
                    let dep_idents = pkg
                        .dependencies
                        .iter()
                        .map(|d| d.rename.as_ref().unwrap_or(&d.name).replace('-', "_"))
                        .collect();
                    Some(DiscoveredCrate {
                        name: pkg.name.clone(),
                        ident: pkg.name.replace('-', "_"),
                        root_dir,
                        dep_idents,
                    })
                })
                .collect();

            crates.sort_by(|a, b| a.name.cmp(&b.name));
            if !crates.is_empty() {
                return crates;
            }
        }
    }

    vec![DiscoveredCrate {
        name: fallback_name.to_string(),
        ident: fallback_name.replace('-', "_"),
        root_dir: repo_root.to_path_buf(),
        dep_idents: Vec::new(),
    }]
}

fn collect_rs_files(
    repo_root: &Path,
    crate_root: &Path,
    all_crates: &[DiscoveredCrate],
    excludes: &ExcludeMatcher,
) -> Vec<PathBuf> {
    let nested_roots: Vec<PathBuf> = all_crates
        .iter()
        .filter(|c| c.root_dir != crate_root && c.root_dir.starts_with(crate_root))
        .map(|c| c.root_dir.clone())
        .collect();
    let root_owned = repo_root.to_path_buf();
    let excludes_owned = excludes.clone();

    let mut files = Vec::new();
    for entry in WalkBuilder::new(crate_root)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(move |e| {
            if e.depth() == 0 {
                return true;
            }
            !excludes_owned.is_excluded(&root_owned, e.path())
        })
        .build()
        .flatten()
    {
        let p = entry.path();
        if !p.is_file() || p.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        if nested_roots.iter().any(|nr| p.starts_with(nr)) {
            continue;
        }
        let Ok(rel) = p.strip_prefix(crate_root) else {
            continue;
        };
        let first_dir = rel
            .components()
            .next()
            .and_then(|c| c.as_os_str().to_str())
            .unwrap_or("");
        if matches!(
            first_dir,
            "target" | "examples" | "benches" | "node_modules" | "web"
        ) {
            continue;
        }
        if rel == Path::new("build.rs") {
            continue;
        }
        files.push(p.to_path_buf());
    }
    files.sort();
    files
}

fn derive_module_identity(
    rel_to_crate: &Path,
    has_lib: bool,
) -> (Vec<String>, String, String, bool) {
    let stripped = rel_to_crate.strip_prefix("src").unwrap_or(rel_to_crate);
    let mut parts: Vec<String> = stripped
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
        .collect();

    let file_name = parts.pop().unwrap_or_else(|| "lib.rs".to_string());
    let stem = file_name.trim_end_matches(".rs").to_string();

    if parts.is_empty() && stem == "lib" {
        return (Vec::new(), "lib".to_string(), "entry".to_string(), true);
    }
    if parts.is_empty() && stem == "main" {
        let segs = if has_lib {
            vec!["main".to_string()]
        } else {
            Vec::new()
        };
        return (segs, "main".to_string(), "entry".to_string(), true);
    }

    if stem != "mod" {
        parts.push(stem.clone());
    }
    let short_name = if stem == "mod" {
        parts.last().cloned().unwrap_or_else(|| "mod".to_string())
    } else {
        stem
    };
    let top_module = parts.first().cloned().unwrap_or_else(|| "entry".to_string());
    (parts, short_name, top_module, false)
}

fn compute_parent_node_id(
    crate_ident: &str,
    module_segments: &[String],
    known: &HashMap<String, usize>,
) -> Option<String> {
    if module_segments.is_empty() {
        return None;
    }
    for len in (0..module_segments.len()).rev() {
        let candidate = if len == 0 {
            crate_ident.to_string()
        } else {
            format!("{crate_ident}::{}", module_segments[..len].join("::"))
        };
        if known.contains_key(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn resolve_use_target(
    current_crate: &str,
    current_segments: &[String],
    use_path: &[String],
    workspace_crates: &HashSet<String>,
    known_nodes: &HashMap<String, usize>,
) -> Option<String> {
    if use_path.is_empty() {
        return None;
    }

    let resolved_segments: Vec<String> = match use_path[0].as_str() {
        "crate" => {
            let mut v = vec![current_crate.to_string()];
            v.extend_from_slice(&use_path[1..]);
            v
        }
        "self" => {
            let mut v = vec![current_crate.to_string()];
            v.extend_from_slice(current_segments);
            v.extend_from_slice(&use_path[1..]);
            v
        }
        "super" => {
            let mut scope: Vec<String> = current_segments.to_vec();
            let mut idx = 0usize;
            while idx < use_path.len() && use_path[idx] == "super" {
                scope.pop();
                idx += 1;
            }
            let mut v = vec![current_crate.to_string()];
            v.extend(scope);
            v.extend_from_slice(&use_path[idx..]);
            v
        }
        first if workspace_crates.contains(first) => use_path.to_vec(),
        _ => return None,
    };

    for len in (1..=resolved_segments.len()).rev() {
        let candidate = resolved_segments[..len].join("::");
        if known_nodes.contains_key(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn find_crate_entry_node(
    crate_ident: &str,
    known_nodes: &HashMap<String, usize>,
) -> Option<String> {
    if known_nodes.contains_key(crate_ident) {
        return Some(crate_ident.to_string());
    }
    let main_id = format!("{crate_ident}::main");
    if known_nodes.contains_key(&main_id) {
        return Some(main_id);
    }
    let prefix = format!("{crate_ident}::");
    known_nodes
        .keys()
        .filter(|k| k.starts_with(&prefix))
        .min()
        .cloned()
}
