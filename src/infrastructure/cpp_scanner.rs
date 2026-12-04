use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use ignore::WalkBuilder;

use crate::application::ports::{AppError, RepoScannerPort, ScanOptions};
use crate::domain::repo_graph::{
    DependencyEdge, EdgeKind, GraphNode, NodeKind, NodeMetrics, NodeRole, RawScannedRepo,
};
use crate::infrastructure::cpp_parser::{parse_cpp_source, CppInclude, ParsedCppFile};
use crate::infrastructure::cpp_project::{
    discover_cpp_packages_with_excludes, is_ignored_cpp_dir_name, DiscoveredCppPackage,
};
use crate::infrastructure::exclude_matcher::ExcludeMatcher;

pub struct CppRepoScanner;

impl CppRepoScanner {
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
            .unwrap_or("cpp_repo")
            .to_string();

        let packages = discover_cpp_packages_with_excludes(&repo_root, &repo_name, excludes);
        let (mut units, external_tests) = scan_all_packages(&repo_root, &packages, excludes);
        if units.is_empty() {
            return Ok(None);
        }

        disambiguate_unit_ids(&mut units);

        let active_pkg_names = collect_active_package_names(&units);
        let multi_pkg = active_pkg_names.len() > 1;
        let node_index_by_id: HashMap<String, usize> = units
            .iter()
            .enumerate()
            .map(|(idx, u)| (u.node_id.clone(), idx))
            .collect();

        let include_index = CppIncludeIndex::build(&repo_root, &packages, &units);
        let mut nodes = build_cpp_graph_nodes(&units, multi_pkg, &node_index_by_id);
        credit_cpp_external_tests(
            &external_tests,
            &units,
            &include_index,
            &node_index_by_id,
            &mut nodes,
        );
        let edges = build_cpp_dependency_edges(&units, &packages, &include_index, &node_index_by_id);

        Ok(Some(RawScannedRepo {
            repo_name,
            root_path: repo_root.display().to_string(),
            languages: vec!["cpp".to_string()],
            crate_names: active_pkg_names,
            nodes,
            edges,
        }))
    }
}

impl Default for CppRepoScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl RepoScannerPort for CppRepoScanner {
    fn scan_repo(&self, path: &Path) -> Result<RawScannedRepo, AppError> {
        self.scan_repo_optional(path)?
            .ok_or_else(|| AppError::EmptyRepo(format!("{} (lang=C++)", path.display())))
    }

    fn scan_repo_with_options(
        &self,
        path: &Path,
        options: &ScanOptions,
    ) -> Result<RawScannedRepo, AppError> {
        let excludes = ExcludeMatcher::new(&options.excludes);
        self.scan_repo_optional_with_excludes(path, &excludes)?
            .ok_or_else(|| AppError::EmptyRepo(format!("{} (lang=C++)", path.display())))
    }
}

#[derive(Debug, Clone)]
struct ScannedCppUnit {
    node_id: String,
    file_name: String,
    stem: String,
    pkg_name: String,
    pkg_ident: String,
    module_segments: Vec<String>,
    top_module: String,
    relative_path: String,
    abs_path: PathBuf,
    canon_path: PathBuf,
    is_entry_or_wiring: bool,
    parsed: ParsedCppFile,
}

#[derive(Debug, Clone)]
struct ExternalCppTestUnit {
    pkg_ident: String,
    abs_path: PathBuf,
    file_stem: String,
    parent_module_prefix: Option<String>,
    parsed: ParsedCppFile,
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

fn scan_all_packages(
    repo_root: &Path,
    packages: &[DiscoveredCppPackage],
    excludes: &ExcludeMatcher,
) -> (Vec<ScannedCppUnit>, Vec<ExternalCppTestUnit>) {
    let mut units = Vec::new();
    let mut external_tests = Vec::new();

    for pkg in packages {
        scan_single_package(
            repo_root,
            pkg,
            packages,
            excludes,
            &mut units,
            &mut external_tests,
        );
    }
    (units, external_tests)
}

fn scan_single_package(
    repo_root: &Path,
    pkg: &DiscoveredCppPackage,
    all_packages: &[DiscoveredCppPackage],
    excludes: &ExcludeMatcher,
    units: &mut Vec<ScannedCppUnit>,
    external_tests: &mut Vec<ExternalCppTestUnit>,
) {
    let files = collect_cpp_files(repo_root, &pkg.root_dir, all_packages, excludes);
    for file_path in files {
        let Ok(rel_to_pkg) = file_path.strip_prefix(&pkg.root_dir) else {
            continue;
        };
        let is_header = is_cpp_header_path(&file_path);
        let Ok(source) = fs::read_to_string(&file_path) else {
            continue;
        };

        if is_cpp_test_path(rel_to_pkg) {
            let file_stem = file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            external_tests.push(ExternalCppTestUnit {
                pkg_ident: pkg.ident.clone(),
                abs_path: file_path.clone(),
                file_stem,
                parent_module_prefix: derive_cpp_test_parent_prefix(&pkg.ident, rel_to_pkg),
                parsed: parse_cpp_source(&source, is_header, true),
            });
            continue;
        }

        let parsed = parse_cpp_source(&source, is_header, false);
        let unit = build_cpp_file_unit(repo_root, pkg, &file_path, rel_to_pkg, parsed);
        units.push(unit);
    }
}

fn collect_cpp_files(
    repo_root: &Path,
    pkg_root: &Path,
    all_packages: &[DiscoveredCppPackage],
    excludes: &ExcludeMatcher,
) -> Vec<PathBuf> {
    let nested_roots: Vec<PathBuf> = all_packages
        .iter()
        .filter(|p| p.root_dir != pkg_root && p.root_dir.starts_with(pkg_root))
        .map(|p| p.root_dir.clone())
        .collect();
    let root_owned = repo_root.to_path_buf();
    let excludes_owned = excludes.clone();

    let mut files = Vec::new();
    for entry in WalkBuilder::new(pkg_root)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(move |e| {
            if e.depth() == 0 {
                return true;
            }
            if excludes_owned.is_excluded(&root_owned, e.path()) {
                return false;
            }
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let name = e.file_name().to_string_lossy();
                return !is_ignored_cpp_dir_name(&name);
            }
            true
        })
        .build()
        .flatten()
    {
        let p = entry.path();
        if !p.is_file() || !is_cpp_file_path(p) {
            continue;
        }
        if nested_roots.iter().any(|nr| p.starts_with(nr)) {
            continue;
        }
        files.push(p.to_path_buf());
    }
    files.sort();
    files
}

fn is_cpp_header_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("h" | "hpp" | "hh" | "hxx" | "h++" | "inl" | "tpp")
    )
}

fn is_cpp_source_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("c" | "cc" | "cpp" | "cxx" | "c++" | "cu" | "cuh")
    )
}

fn is_cpp_file_path(path: &Path) -> bool {
    is_cpp_header_path(path) || is_cpp_source_path(path)
}

fn is_cpp_test_path(rel_to_pkg: &Path) -> bool {
    let parts: Vec<String> = rel_to_pkg
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
        .collect();
    if parts.is_empty() {
        return false;
    }

    for dir in &parts[..parts.len().saturating_sub(1)] {
        let lower = dir.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "test"
                | "tests"
                | "unittest"
                | "unittests"
                | "unit_tests"
                | "testing"
                | "gtest"
                | "catch2"
                | "test_support"
                | "mocks"
        ) {
            return true;
        }
    }

    let file_name = &parts[parts.len() - 1];
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let lower_stem = stem.to_ascii_lowercase();
    lower_stem.starts_with("test_")
        || lower_stem.starts_with("tests_")
        || lower_stem.ends_with("_test")
        || lower_stem.ends_with("_tests")
        || lower_stem.ends_with("_unittest")
        || lower_stem.ends_with("_unittests")
        || lower_stem.ends_with("_spec")
        || (stem.len() > 4 && stem.ends_with("Test"))
        || (stem.len() > 5 && stem.ends_with("Tests"))
}

fn build_cpp_file_unit(
    repo_root: &Path,
    pkg: &DiscoveredCppPackage,
    file_path: &Path,
    rel_to_pkg: &Path,
    parsed: ParsedCppFile,
) -> ScannedCppUnit {
    let (module_segments, file_name, stem) = derive_cpp_module_identity(rel_to_pkg, pkg);
    let mut full_segments = vec![pkg.ident.clone()];
    full_segments.extend(module_segments.iter().cloned());
    full_segments.push(file_name.clone());

    let lower_stem = stem.to_ascii_lowercase();
    let is_entry_file = parsed.has_main_fn || matches!(lower_stem.as_str(), "main" | "dllmain");
    let is_umbrella_header = parsed.is_header
        && parsed.fn_count == 0
        && parsed.code_lines <= 35
        && parsed.includes.len() >= 2
        && parsed.pub_items <= 2;
    let is_wiring = (is_entry_file && parsed.code_lines <= 60 && parsed.fn_count <= 2)
        || is_umbrella_header;

    let top_module = if let Some(first) = module_segments.first() {
        first.clone()
    } else if is_entry_file {
        "entry".to_string()
    } else {
        stem.clone()
    };

    let relative_path = file_path
        .strip_prefix(repo_root)
        .unwrap_or(file_path)
        .to_string_lossy()
        .replace('\\', "/");
    let canon_path = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());

    ScannedCppUnit {
        node_id: full_segments.join("::"),
        file_name,
        stem,
        pkg_name: pkg.name.clone(),
        pkg_ident: pkg.ident.clone(),
        module_segments,
        top_module,
        relative_path,
        abs_path: file_path.to_path_buf(),
        canon_path,
        is_entry_or_wiring: is_wiring,
        parsed,
    }
}

fn derive_cpp_module_identity(
    rel_to_pkg: &Path,
    pkg: &DiscoveredCppPackage,
) -> (Vec<String>, String, String) {
    let mut parts: Vec<String> = rel_to_pkg
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
        .collect();
    let file_name = parts.pop().unwrap_or_else(|| "unit.cpp".to_string());
    let stem = Path::new(&file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&file_name)
        .to_string();

    if let Some(first) = parts.first().map(String::as_str) {
        if matches!(first, "src" | "inc" | "lib") {
            parts.remove(0);
        } else if first == "include" {
            parts.remove(0);
            if let Some(next) = parts.first() {
                if next == &pkg.name || next == &pkg.ident {
                    parts.remove(0);
                }
            }
        }
    }

    (parts, file_name, stem)
}

fn disambiguate_unit_ids(units: &mut [ScannedCppUnit]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for u in units.iter() {
        *counts.entry(u.node_id.clone()).or_insert(0) += 1;
    }
    for u in units.iter_mut() {
        if counts.get(&u.node_id).copied().unwrap_or(0) > 1 {
            u.node_id = format!("{}::{}", u.pkg_ident, u.relative_path.replace('/', "::"));
        }
    }
}

fn collect_active_package_names(units: &[ScannedCppUnit]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for u in units {
        if !names.contains(&u.pkg_name) {
            names.push(u.pkg_name.clone());
        }
    }
    names.sort();
    names
}

fn build_cpp_graph_nodes(
    units: &[ScannedCppUnit],
    multi_pkg: bool,
    node_index_by_id: &HashMap<String, usize>,
) -> Vec<GraphNode> {
    units
        .iter()
        .map(|u| GraphNode {
            id: u.node_id.clone(),
            name: u.file_name.clone(),
            qualified_name: u.node_id.clone(),
            crate_name: u.pkg_name.clone(),
            group_name: if multi_pkg {
                u.pkg_name.clone()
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
            parent_id: find_cpp_parent_id(u, node_index_by_id),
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

fn find_cpp_parent_id(
    unit: &ScannedCppUnit,
    known: &HashMap<String, usize>,
) -> Option<String> {
    if !unit.parsed.is_header {
        for ext in ["hpp", "h", "hh", "hxx"] {
            let mut segs = vec![unit.pkg_ident.clone()];
            segs.extend(unit.module_segments.iter().cloned());
            segs.push(format!("{}.{ext}", unit.stem));
            let cand = segs.join("::");
            if cand != unit.node_id && known.contains_key(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
struct IncludeCandidate {
    node_id: String,
    pkg_ident: String,
    relative_path: String,
}

struct CppIncludeIndex {
    repo_root: PathBuf,
    pkg_include_dirs: HashMap<String, Vec<PathBuf>>,
    all_include_dirs: Vec<PathBuf>,
    by_canon: HashMap<PathBuf, String>,
    by_suffix: HashMap<String, Vec<IncludeCandidate>>,
}

impl CppIncludeIndex {
    fn build(
        repo_root: &Path,
        packages: &[DiscoveredCppPackage],
        units: &[ScannedCppUnit],
    ) -> Self {
        let mut pkg_include_dirs: HashMap<String, Vec<PathBuf>> = HashMap::new();
        let mut all_include_dirs: Vec<PathBuf> = Vec::new();
        for pkg in packages {
            pkg_include_dirs.insert(pkg.ident.clone(), pkg.include_dirs.clone());
            for dir in &pkg.include_dirs {
                if !all_include_dirs.contains(dir) {
                    all_include_dirs.push(dir.clone());
                }
            }
        }
        if !all_include_dirs.contains(&repo_root.to_path_buf()) {
            all_include_dirs.push(repo_root.to_path_buf());
        }

        let mut by_canon = HashMap::new();
        let mut by_suffix: HashMap<String, Vec<IncludeCandidate>> = HashMap::new();

        for u in units {
            by_canon.insert(u.canon_path.clone(), u.node_id.clone());
            by_canon.insert(normalize_lexical_path(&u.abs_path), u.node_id.clone());

            let parts: Vec<&str> = u.relative_path.split('/').collect();
            for start in 0..parts.len() {
                let suffix = parts[start..].join("/");
                by_suffix.entry(suffix).or_default().push(IncludeCandidate {
                    node_id: u.node_id.clone(),
                    pkg_ident: u.pkg_ident.clone(),
                    relative_path: u.relative_path.clone(),
                });
            }
        }

        Self {
            repo_root: repo_root.to_path_buf(),
            pkg_include_dirs,
            all_include_dirs,
            by_canon,
            by_suffix,
        }
    }

    fn resolve(
        &self,
        from_abs_path: &Path,
        from_pkg_ident: &str,
        inc: &CppInclude,
    ) -> Option<String> {
        let normalized_inc = inc.path.replace('\\', "/");

        if !inc.is_system {
            if let Some(parent) = from_abs_path.parent() {
                if let Some(id) = self.lookup_path(&parent.join(&normalized_inc)) {
                    return Some(id);
                }
            }
        }

        if let Some(dirs) = self.pkg_include_dirs.get(from_pkg_ident) {
            for dir in dirs {
                if let Some(id) = self.lookup_path(&dir.join(&normalized_inc)) {
                    return Some(id);
                }
            }
        }

        for dir in &self.all_include_dirs {
            if let Some(id) = self.lookup_path(&dir.join(&normalized_inc)) {
                return Some(id);
            }
        }

        self.lookup_by_suffix(&normalized_inc, from_abs_path, from_pkg_ident)
    }

    fn lookup_path(&self, candidate: &Path) -> Option<String> {
        let lex = normalize_lexical_path(candidate);
        if let Some(id) = self.by_canon.get(&lex) {
            return Some(id.clone());
        }
        if candidate.exists() {
            if let Ok(canon) = fs::canonicalize(candidate) {
                if let Some(id) = self.by_canon.get(&canon) {
                    return Some(id.clone());
                }
            }
        }
        None
    }

    fn lookup_by_suffix(
        &self,
        normalized_inc: &str,
        from_abs_path: &Path,
        from_pkg_ident: &str,
    ) -> Option<String> {
        let cleaned = normalized_inc.trim_start_matches("./");
        let candidates = self.by_suffix.get(cleaned)?;
        if candidates.len() == 1 {
            return Some(candidates[0].node_id.clone());
        }

        let same_pkg: Vec<&IncludeCandidate> = candidates
            .iter()
            .filter(|c| c.pkg_ident == from_pkg_ident)
            .collect();
        if same_pkg.len() == 1 {
            return Some(same_pkg[0].node_id.clone());
        }

        let from_rel = from_abs_path
            .strip_prefix(&self.repo_root)
            .unwrap_or(from_abs_path)
            .to_string_lossy()
            .replace('\\', "/");
        let pool: Vec<&IncludeCandidate> = if same_pkg.is_empty() {
            candidates.iter().collect()
        } else {
            same_pkg
        };
        pick_unique_closest_candidate(&from_rel, &pool)
    }
}

fn pick_unique_closest_candidate(
    from_rel: &str,
    pool: &[&IncludeCandidate],
) -> Option<String> {
    let mut best_score = 0usize;
    let mut best: Option<&IncludeCandidate> = None;
    let mut tied = false;

    for cand in pool {
        let score = shared_dir_prefix_len(from_rel, &cand.relative_path);
        if score > best_score {
            best_score = score;
            best = Some(*cand);
            tied = false;
        } else if score == best_score && score > 0 {
            tied = true;
        }
    }

    if !tied && best_score > 0 {
        best.map(|c| c.node_id.clone())
    } else {
        None
    }
}

fn shared_dir_prefix_len(a: &str, b: &str) -> usize {
    let a_dirs: Vec<&str> = a.rsplit_once('/').map(|(d, _)| d.split('/').collect()).unwrap_or_default();
    let b_dirs: Vec<&str> = b.rsplit_once('/').map(|(d, _)| d.split('/').collect()).unwrap_or_default();
    a_dirs
        .iter()
        .zip(b_dirs.iter())
        .take_while(|(x, y)| x == y)
        .count()
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn build_cpp_dependency_edges(
    units: &[ScannedCppUnit],
    packages: &[DiscoveredCppPackage],
    include_index: &CppIncludeIndex,
    node_index_by_id: &HashMap<String, usize>,
) -> Vec<DependencyEdge> {
    let pkg_ident_set: HashSet<String> = units.iter().map(|u| u.pkg_ident.clone()).collect();
    let mut edge_weights: BTreeMap<(String, String), (usize, EdgeKind)> = BTreeMap::new();
    let mut pkg_pair_covered: HashSet<(String, String)> = HashSet::new();

    for unit in units {
        for inc in &unit.parsed.includes {
            let Some(target_id) = include_index.resolve(&unit.abs_path, &unit.pkg_ident, inc)
            else {
                continue;
            };
            if target_id == unit.node_id {
                continue;
            }
            let target_pkg = target_id.split("::").next().unwrap_or("").to_string();
            let kind = if target_pkg != unit.pkg_ident {
                pkg_pair_covered.insert((unit.pkg_ident.clone(), target_pkg));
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

    for pkg in packages {
        if !pkg_ident_set.contains(&pkg.ident) {
            continue;
        }
        for dep_ident in &pkg.dep_idents {
            if pkg_ident_set.contains(dep_ident)
                && !pkg_pair_covered.contains(&(pkg.ident.clone(), dep_ident.clone()))
            {
                let from_root = find_pkg_entry_node(&pkg.ident, node_index_by_id);
                let to_root = find_pkg_entry_node(dep_ident, node_index_by_id);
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

fn find_pkg_entry_node(pkg_ident: &str, known: &HashMap<String, usize>) -> Option<String> {
    let prefix = format!("{pkg_ident}::");
    known
        .keys()
        .filter(|k| k.starts_with(&prefix))
        .min()
        .cloned()
}

fn credit_cpp_external_tests(
    external_tests: &[ExternalCppTestUnit],
    units: &[ScannedCppUnit],
    include_index: &CppIncludeIndex,
    node_index_by_id: &HashMap<String, usize>,
    nodes: &mut [GraphNode],
) {
    for ext in external_tests {
        let mut targets: Vec<usize> = Vec::new();

        // Priority 1: direct `#include` targets + same-stem paired implementation/header files
        for inc in &ext.parsed.includes {
            if let Some(target_id) = include_index.resolve(&ext.abs_path, &ext.pkg_ident, inc) {
                if let Some(&idx) = node_index_by_id.get(&target_id) {
                    push_unique(&mut targets, idx);
                    let target_unit = &units[idx];
                    for (peer_idx, peer) in units.iter().enumerate() {
                        if peer_idx != idx
                            && peer.pkg_ident == target_unit.pkg_ident
                            && peer.stem.eq_ignore_ascii_case(&target_unit.stem)
                            && (peer.module_segments == target_unit.module_segments
                                || peer.top_module == target_unit.top_module)
                        {
                            push_unique(&mut targets, peer_idx);
                        }
                    }
                }
            }
        }

        // Priority 2: strip test prefix/suffix from filename and match same-package stem
        if targets.is_empty() {
            if let Some(base_stem) = strip_test_stem(&ext.file_stem) {
                for (idx, u) in units.iter().enumerate() {
                    if u.pkg_ident == ext.pkg_ident && u.stem.eq_ignore_ascii_case(&base_stem) {
                        push_unique(&mut targets, idx);
                    }
                }
            }
        }

        // Priority 3: parent module prefix (only when test lives under a concrete submodule)
        if targets.is_empty() {
            if let Some(prefix) = &ext.parent_module_prefix {
                let scoped = format!("{prefix}::");
                targets = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.id == *prefix || n.id.starts_with(&scoped))
                    .map(|(idx, _)| idx)
                    .collect();
            }
        }

        // Do not broadcast unmatched test files across the entire package;
        // distribute matched test lines conservatively so total_test_lines never inflates.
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

fn push_unique(vec: &mut Vec<usize>, val: usize) {
    if !vec.contains(&val) {
        vec.push(val);
    }
}

fn strip_test_stem(file_stem: &str) -> Option<String> {
    let lower = file_stem.to_ascii_lowercase();
    for suffix in ["_unittests", "_unittest", "_tests", "_test", "_spec"] {
        if let Some(s) = lower.strip_suffix(suffix) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    for prefix in ["tests_", "test_"] {
        if let Some(s) = lower.strip_prefix(prefix) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    if file_stem.len() > 5 && file_stem.ends_with("Tests") {
        return Some(file_stem[..file_stem.len() - 5].to_ascii_lowercase());
    }
    if file_stem.len() > 4 && file_stem.ends_with("Test") {
        return Some(file_stem[..file_stem.len() - 4].to_ascii_lowercase());
    }
    None
}

fn derive_cpp_test_parent_prefix(pkg_ident: &str, rel_to_pkg: &Path) -> Option<String> {
    let mut parts: Vec<String> = rel_to_pkg
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
        .collect();
    let _file = parts.pop();
    if let Some(first) = parts.first().map(String::as_str) {
        if matches!(first, "src" | "include" | "inc") {
            parts.remove(0);
        }
    }
    while let Some(last) = parts.last() {
        let lower = last.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "test" | "tests" | "unittest" | "unittests" | "unit_tests" | "test_support"
        ) {
            parts.pop();
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("{pkg_ident}::{}", parts.join("::")))
    }
}
