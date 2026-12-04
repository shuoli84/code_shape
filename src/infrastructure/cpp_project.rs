use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

use crate::infrastructure::exclude_matcher::ExcludeMatcher;

#[derive(Debug, Clone)]
pub struct DiscoveredCppPackage {
    pub name: String,
    pub ident: String,
    pub root_dir: PathBuf,
    pub include_dirs: Vec<PathBuf>,
    pub dep_idents: Vec<String>,
}

const IGNORED_CPP_DIRS: &[&str] = &[
    "build",
    "out",
    "dist",
    "target",
    "third_party",
    "3rdparty",
    "external",
    "extern",
    "vendor",
    "deps",
    "submodules",
    "node_modules",
    "examples",
    "example",
    "samples",
    "sample",
    "benchmarks",
    "bench",
    "benches",
    "docs",
    "doc",
    "web",
];

const TEST_MANIFEST_DIRS: &[&str] = &[
    "test",
    "tests",
    "unittest",
    "unittests",
    "unit_tests",
    "testing",
    "gtest",
    "catch2",
    "test_support",
    "mocks",
];

pub fn is_ignored_cpp_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IGNORED_CPP_DIRS.contains(&lower.as_str())
        || lower.starts_with("cmake-build")
        || lower.starts_with("build-")
        || lower.starts_with("build_")
}

fn is_test_manifest_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    TEST_MANIFEST_DIRS.contains(&lower.as_str())
}

pub fn sanitize_cpp_ident(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "cpp_repo".to_string()
    } else {
        out
    }
}

pub fn discover_cpp_packages(repo_root: &Path, fallback_name: &str) -> Vec<DiscoveredCppPackage> {
    discover_cpp_packages_with_excludes(repo_root, fallback_name, &ExcludeMatcher::default())
}

pub fn discover_cpp_packages_with_excludes(
    repo_root: &Path,
    fallback_name: &str,
    excludes: &ExcludeMatcher,
) -> Vec<DiscoveredCppPackage> {
    let (package_xmls, cmake_files) = collect_build_manifests(repo_root, excludes);
    let mut packages_by_dir: BTreeMap<PathBuf, DiscoveredCppPackage> = BTreeMap::new();
    let mut non_pkg_includes: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    let mut has_root_cmake = false;

    for xml_path in package_xmls {
        if let Some(pkg) = parse_package_xml(&xml_path) {
            packages_by_dir.insert(pkg.root_dir.clone(), pkg);
        }
    }

    for cmake_path in cmake_files {
        let Some(dir) = cmake_path.parent() else {
            continue;
        };
        let canon_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if canon_dir == repo_root {
            has_root_cmake = true;
        }
        let Ok(content) = fs::read_to_string(&cmake_path) else {
            continue;
        };
        let parsed = parse_cmake_manifest(&content, &canon_dir, repo_root);

        if let Some(existing) = packages_by_dir.get_mut(&canon_dir) {
            extend_unique_paths(&mut existing.include_dirs, parsed.include_dirs);
            continue;
        }

        if let Some(project_name) = parsed.project_name {
            let pkg = DiscoveredCppPackage {
                ident: sanitize_cpp_ident(&project_name),
                name: project_name,
                root_dir: canon_dir.clone(),
                include_dirs: parsed.include_dirs,
                dep_idents: Vec::new(),
            };
            packages_by_dir.insert(canon_dir, pkg);
        } else if !parsed.include_dirs.is_empty() {
            non_pkg_includes.push((canon_dir, parsed.include_dirs));
        }
    }

    // Ensure repo_root is always covered when there is a root CMakeLists.txt (e.g. `project(${PROJECT})`)
    // or when no sub-packages were discovered. Nested sub-packages remain isolated via `nested_roots`.
    if packages_by_dir.is_empty()
        || (has_root_cmake && !packages_by_dir.contains_key(repo_root))
    {
        packages_by_dir
            .entry(repo_root.to_path_buf())
            .or_insert_with(|| DiscoveredCppPackage {
                name: fallback_name.to_string(),
                ident: sanitize_cpp_ident(fallback_name),
                root_dir: repo_root.to_path_buf(),
                include_dirs: Vec::new(),
                dep_idents: Vec::new(),
            });
    }

    // Attach include_dirs from sub-CMakeLists.txt to their nearest enclosing package
    let pkg_roots: Vec<PathBuf> = packages_by_dir.keys().cloned().collect();
    for (cmake_dir, inc_dirs) in non_pkg_includes {
        if let Some(owner_root) = pkg_roots
            .iter()
            .filter(|r| cmake_dir.starts_with(r))
            .max_by_key(|r| r.components().count())
        {
            if let Some(owner) = packages_by_dir.get_mut(owner_root) {
                extend_unique_paths(&mut owner.include_dirs, inc_dirs);
            }
        }
    }

    let mut packages: Vec<DiscoveredCppPackage> = packages_by_dir.into_values().collect();
    for pkg in &mut packages {
        append_default_include_dirs(pkg);
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.root_dir.cmp(&b.root_dir)));
    packages
}

fn collect_build_manifests(
    repo_root: &Path,
    excludes: &ExcludeMatcher,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut package_xmls = Vec::new();
    let mut cmake_files = Vec::new();
    let root_owned = repo_root.to_path_buf();
    let excludes_owned = excludes.clone();

    for entry in WalkBuilder::new(repo_root)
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
                return !is_ignored_cpp_dir_name(&name) && !is_test_manifest_dir_name(&name);
            }
            true
        })
        .build()
        .flatten()
    {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        match p.file_name().and_then(|s| s.to_str()) {
            Some("package.xml") => package_xmls.push(p.to_path_buf()),
            Some("CMakeLists.txt") => cmake_files.push(p.to_path_buf()),
            _ => {}
        }
    }

    package_xmls.sort();
    cmake_files.sort();
    (package_xmls, cmake_files)
}

fn parse_package_xml(xml_path: &Path) -> Option<DiscoveredCppPackage> {
    let content = fs::read_to_string(xml_path).ok()?;
    let name = extract_xml_tag_values(&content, "name").into_iter().next()?;
    let dir = xml_path.parent()?;
    let root_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());

    let mut deps = HashSet::new();
    for tag in ["depend", "build_depend", "exec_depend", "build_export_depend"] {
        for dep in extract_xml_tag_values(&content, tag) {
            deps.insert(sanitize_cpp_ident(&dep));
        }
    }
    let mut dep_idents: Vec<String> = deps.into_iter().collect();
    dep_idents.sort();

    Some(DiscoveredCppPackage {
        ident: sanitize_cpp_ident(&name),
        name,
        root_dir,
        include_dirs: Vec::new(),
        dep_idents,
    })
}

fn extract_xml_tag_values(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut values = Vec::new();
    let mut rest = xml;
    while let Some(start_idx) = rest.find(&open) {
        let after_open = &rest[start_idx + open.len()..];
        let Some(end_idx) = after_open.find(&close) else {
            break;
        };
        let val = after_open[..end_idx].trim();
        if !val.is_empty() {
            values.push(val.to_string());
        }
        rest = &after_open[end_idx + close.len()..];
    }
    values
}

struct ParsedCmakeManifest {
    project_name: Option<String>,
    include_dirs: Vec<PathBuf>,
}

fn parse_cmake_manifest(
    content: &str,
    cmake_dir: &Path,
    repo_root: &Path,
) -> ParsedCmakeManifest {
    let stripped = strip_cmake_comments(content);
    let project_name = extract_cmake_project_name(&stripped);
    let include_dirs = extract_cmake_include_dirs(&stripped, cmake_dir, repo_root);
    ParsedCmakeManifest {
        project_name,
        include_dirs,
    }
}

fn strip_cmake_comments(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for line in content.lines() {
        let code = match line.find('#') {
            Some(idx) => &line[..idx],
            None => line,
        };
        out.push_str(code);
        out.push('\n');
    }
    out
}

fn extract_cmake_project_name(content: &str) -> Option<String> {
    for args in extract_cmake_command_args(content, "project") {
        if let Some(first) = args.into_iter().next() {
            let trimmed = first.trim_matches('"').trim();
            if !trimmed.is_empty() && !trimmed.contains("${") {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn extract_cmake_include_dirs(
    content: &str,
    cmake_dir: &Path,
    repo_root: &Path,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for cmd in ["include_directories", "target_include_directories"] {
        for args in extract_cmake_command_args(content, cmd) {
            let skip_first = cmd == "target_include_directories";
            for (idx, raw_tok) in args.into_iter().enumerate() {
                if skip_first && idx == 0 {
                    continue;
                }
                let tok = raw_tok.trim_matches('"').trim();
                if tok.is_empty()
                    || matches!(
                        tok,
                        "PUBLIC"
                            | "PRIVATE"
                            | "INTERFACE"
                            | "SYSTEM"
                            | "BEFORE"
                            | "AFTER"
                    )
                {
                    continue;
                }
                if let Some(resolved) = resolve_cmake_dir_token(tok, cmake_dir, repo_root) {
                    if resolved.is_dir() && !dirs.contains(&resolved) {
                        dirs.push(resolved);
                    }
                }
            }
        }
    }
    dirs
}

fn resolve_cmake_dir_token(tok: &str, cmake_dir: &Path, repo_root: &Path) -> Option<PathBuf> {
    // Handle common generator expression `$<BUILD_INTERFACE:...>`
    let cleaned = if let Some(inner) = tok
        .strip_prefix("$<BUILD_INTERFACE:")
        .and_then(|s| s.strip_suffix('>'))
    {
        inner
    } else if tok.contains("$<") {
        return None;
    } else {
        tok
    };

    let candidate = if let Some(rest) = cleaned.strip_prefix("${CMAKE_CURRENT_SOURCE_DIR}") {
        cmake_dir.join(rest.trim_start_matches('/'))
    } else if let Some(rest) = cleaned.strip_prefix("${PROJECT_SOURCE_DIR}") {
        cmake_dir.join(rest.trim_start_matches('/'))
    } else if let Some(rest) = cleaned.strip_prefix("${CMAKE_SOURCE_DIR}") {
        repo_root.join(rest.trim_start_matches('/'))
    } else if cleaned.contains("${") {
        return None;
    } else {
        let p = Path::new(cleaned);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            cmake_dir.join(p)
        }
    };

    Some(fs::canonicalize(&candidate).unwrap_or(candidate))
}

fn extract_cmake_command_args(content: &str, command: &str) -> Vec<Vec<String>> {
    let lower = content.to_ascii_lowercase();
    let needle = command.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut results = Vec::new();
    let mut pos = 0usize;

    while let Some(rel_idx) = lower[pos..].find(&needle) {
        let start = pos + rel_idx;
        let prev_ok = start == 0 || {
            let b = bytes[start - 1];
            !b.is_ascii_alphanumeric() && b != b'_'
        };
        let after_cmd = start + needle.len();
        if !prev_ok {
            pos = after_cmd;
            continue;
        }

        let rest = &content[after_cmd..];
        let ws_len = rest.len() - rest.trim_start().len();
        let after_ws = &rest[ws_len..];
        if !after_ws.starts_with('(') {
            pos = after_cmd;
            continue;
        }

        if let Some((arg_body, consumed)) = extract_balanced_parens(after_ws) {
            let tokens: Vec<String> = arg_body
                .split_whitespace()
                .map(str::to_string)
                .collect();
            results.push(tokens);
            pos = after_cmd + ws_len + consumed;
        } else {
            break;
        }
    }
    results
}

fn extract_balanced_parens(s: &str) -> Option<(&str, usize)> {
    let mut depth = 0usize;
    let mut start = None;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => {
                if depth == 0 {
                    start = Some(idx + 1);
                }
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return start.map(|st| (&s[st..idx], idx + 1));
                }
            }
            _ => {}
        }
    }
    None
}

fn append_default_include_dirs(pkg: &mut DiscoveredCppPackage) {
    let candidates = [
        pkg.root_dir.clone(),
        pkg.root_dir.join("include"),
        pkg.root_dir.join("src"),
        pkg.root_dir.join("inc"),
    ];
    for c in candidates {
        if c.is_dir() {
            let canon = fs::canonicalize(&c).unwrap_or(c);
            if !pkg.include_dirs.contains(&canon) {
                pkg.include_dirs.push(canon);
            }
        }
    }
}

fn extend_unique_paths(target: &mut Vec<PathBuf>, additions: Vec<PathBuf>) {
    for p in additions {
        if !target.contains(&p) {
            target.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_fixture(root: &Path, rel: &str, content: &str) {
        let full = root.join(rel);
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).expect("create parent dirs");
        }
        fs::write(full, content).expect("write fixture");
    }

    #[test]
    fn discovers_cmake_single_project_and_ignores_sub_cmakelists_without_project() {
        let dir = TempDir::new().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canon");
        write_fixture(
            &root,
            "CMakeLists.txt",
            r#"
cmake_minimum_required(VERSION 3.16)
project(robot_core VERSION 1.0)
include_directories(${CMAKE_CURRENT_SOURCE_DIR}/custom_inc)
add_subdirectory(src)
"#,
        );
        write_fixture(&root, "custom_inc/keep.hpp", "#pragma once\n");
        write_fixture(&root, "src/CMakeLists.txt", "add_library(robot_core foo.cpp)\n");

        let pkgs = discover_cpp_packages(&root, "fallback");
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "robot_core");
        let expected_inc = fs::canonicalize(root.join("custom_inc")).unwrap();
        assert!(pkgs[0].include_dirs.contains(&expected_inc));
    }

    #[test]
    fn discovers_ros_package_xml_multi_package_workspace() {
        let dir = TempDir::new().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canon");
        write_fixture(
            &root,
            "pkgs/base_math/package.xml",
            "<package><name>base_math</name></package>",
        );
        write_fixture(
            &root,
            "pkgs/planner/package.xml",
            "<package><name>planner</name><depend>base_math</depend></package>",
        );

        let pkgs = discover_cpp_packages(&root, "ws");
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].name, "base_math");
        assert_eq!(pkgs[1].name, "planner");
        assert_eq!(pkgs[1].dep_idents, vec!["base_math".to_string()]);
    }

    #[test]
    fn falls_back_to_single_package_when_no_build_files_exist() {
        let dir = TempDir::new().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canon");
        write_fixture(&root, "src/main.cpp", "int main() { return 0; }\n");

        let pkgs = discover_cpp_packages(&root, "plain-cpp");
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "plain-cpp");
        assert_eq!(pkgs[0].ident, "plain_cpp");
    }

    #[test]
    fn handles_variable_cmake_project_name_and_ignores_package_xml_under_tests() {
        let dir = TempDir::new().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canon");
        write_fixture(
            &root,
            "CMakeLists.txt",
            r#"
get_filename_component(PROJECT ${CMAKE_SOURCE_DIR} NAME)
project(${PROJECT})
include_directories("src")
include_directories("src/include")
"#,
        );
        write_fixture(&root, "src/include/common.hpp", "#pragma once\n");
        write_fixture(
            &root,
            "src/tests/urdf_fixture/package.xml",
            "<package><name>urdf_fixture</name></package>",
        );

        let pkgs = discover_cpp_packages(&root, "booster_motion");
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "booster_motion");
        assert_eq!(pkgs[0].root_dir, root);
        let expected_inc = fs::canonicalize(root.join("src/include")).unwrap();
        assert!(pkgs[0].include_dirs.contains(&expected_inc));
    }
}
