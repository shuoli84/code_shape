use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct ExcludeMatcher {
    patterns: Vec<CompiledPattern>,
}

#[derive(Debug, Clone)]
enum CompiledPattern {
    Segment(String),
    Prefix(String),
    GlobFileOrSegment(String),
    GlobPath(String),
}

impl ExcludeMatcher {
    pub fn new(raw_patterns: &[String]) -> Self {
        let mut patterns = Vec::new();
        for raw in raw_patterns {
            let norm = normalize_pattern(raw);
            if norm.is_empty() {
                continue;
            }
            let has_glob = norm.contains('*') || norm.contains('?');
            let has_slash = norm.contains('/');
            let compiled = match (has_glob, has_slash) {
                (false, false) => CompiledPattern::Segment(norm),
                (false, true) => CompiledPattern::Prefix(norm),
                (true, false) => CompiledPattern::GlobFileOrSegment(norm),
                (true, true) => CompiledPattern::GlobPath(norm),
            };
            patterns.push(compiled);
        }
        Self { patterns }
    }

    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    pub fn is_excluded_rel(&self, rel_path: &Path) -> bool {
        if self.patterns.is_empty() {
            return false;
        }
        let rel = normalize_rel_path(rel_path);
        if rel.is_empty() {
            return false;
        }
        self.patterns.iter().any(|p| p.matches(&rel))
    }

    pub fn is_excluded(&self, repo_root: &Path, abs_path: &Path) -> bool {
        if self.patterns.is_empty() {
            return false;
        }
        let Ok(rel) = abs_path.strip_prefix(repo_root) else {
            return false;
        };
        self.is_excluded_rel(rel)
    }
}

impl CompiledPattern {
    fn matches(&self, rel: &str) -> bool {
        match self {
            CompiledPattern::Segment(seg) => rel.split('/').any(|part| part == seg),
            CompiledPattern::Prefix(prefix) => {
                rel == prefix || rel.starts_with(&format!("{prefix}/"))
            }
            CompiledPattern::GlobFileOrSegment(pat) => {
                rel.split('/').any(|part| glob_match_segment(pat, part))
            }
            CompiledPattern::GlobPath(pat) => {
                if glob_match_path(pat, rel) {
                    return true;
                }
                // Also match any ancestor directory prefix so `--exclude src/include/rapid*`
                // excludes all files inside `src/include/rapidjson/`.
                let mut cur = rel;
                while let Some((parent, _)) = cur.rsplit_once('/') {
                    if glob_match_path(pat, parent) {
                        return true;
                    }
                    cur = parent;
                }
                false
            }
        }
    }
}

fn normalize_pattern(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    while let Some(rest) = s.strip_prefix('/') {
        s = rest.to_string();
    }
    while let Some(rest) = s.strip_suffix('/') {
        s = rest.to_string();
    }
    s
}

fn normalize_rel_path(rel: &Path) -> String {
    let raw = rel.to_string_lossy().replace('\\', "/");
    raw.trim_start_matches("./")
        .trim_start_matches('/')
        .trim_end_matches('/')
        .to_string()
}

fn glob_match_path(pattern: &str, text: &str) -> bool {
    let pat_segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let txt_segs: Vec<&str> = text.split('/').filter(|s| !s.is_empty()).collect();
    match_segments(&pat_segs, &txt_segs)
}

fn match_segments(pat: &[&str], txt: &[&str]) -> bool {
    let (m, n) = (pat.len(), txt.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;

    for i in 1..=m {
        if pat[i - 1] == "**" {
            dp[i][0] = dp[i - 1][0];
            for j in 1..=n {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            }
        } else {
            for j in 1..=n {
                if dp[i - 1][j - 1] && glob_match_segment(pat[i - 1], txt[j - 1]) {
                    dp[i][j] = true;
                }
            }
        }
    }
    dp[m][n]
}

fn glob_match_segment(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (m, n) = (p.len(), t.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;

    for i in 1..=m {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
            for j in 1..=n {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            }
        } else {
            for j in 1..=n {
                if dp[i - 1][j - 1] && (p[i - 1] == '?' || p[i - 1] == t[j - 1]) {
                    dp[i][j] = true;
                }
            }
        }
    }
    dp[m][n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_prefix_segment_and_glob_patterns() {
        let matcher = ExcludeMatcher::new(&[
            "src/include/rapidjson/".to_string(),
            "tomlplusplus".to_string(),
            "*.pb.cc".to_string(),
            "src/gen/**/auto_*.hpp".to_string(),
            "src/include/third_*".to_string(),
        ]);

        assert!(matcher.is_excluded_rel(Path::new("src/include/rapidjson")));
        assert!(matcher.is_excluded_rel(Path::new("src/include/rapidjson/schema.h")));
        assert!(matcher.is_excluded_rel(Path::new("src/include/tomlplusplus/toml.hpp")));
        assert!(matcher.is_excluded_rel(Path::new("src/proto/msg.pb.cc")));
        assert!(matcher.is_excluded_rel(Path::new("src/gen/v1/sub/auto_types.hpp")));
        assert!(matcher.is_excluded_rel(Path::new("src/include/third_party_lib/foo.h")));

        assert!(!matcher.is_excluded_rel(Path::new("src/modules/mpc/quad_srb_cmpc.cpp")));
        assert!(!matcher.is_excluded_rel(Path::new("src/include/my_rapidjson_wrapper.hpp")));
        assert!(!matcher.is_excluded_rel(Path::new("src/proto/msg.cpp")));
    }
}
