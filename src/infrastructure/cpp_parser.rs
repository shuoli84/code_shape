use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CppInclude {
    pub path: String,
    pub is_system: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedCppFile {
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
    pub includes: Vec<CppInclude>,
    pub has_main_fn: bool,
    pub is_header: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Blank,
    Comment,
    Code,
}

const TEST_MACRO_NAMES: &[&str] = &[
    "TEST",
    "TEST_F",
    "TEST_P",
    "TYPED_TEST",
    "TYPED_TEST_P",
    "TEST_CASE",
    "TEMPLATE_TEST_CASE",
    "SCENARIO",
    "BOOST_AUTO_TEST_CASE",
    "BOOST_FIXTURE_TEST_CASE",
    "DOCTEST_TEST_CASE",
    "CHECK_TEST",
];

const UNSAFE_C_ALLOC_FNS: &[&str] = &["malloc", "calloc", "realloc", "free"];
const UNSAFE_CAST_FNS: &[&str] = &["reinterpret_cast", "const_cast"];

pub fn parse_cpp_source(source: &str, is_header: bool, is_test_file: bool) -> ParsedCppFile {
    let source_lines: Vec<&str> = source.lines().collect();
    let line_kinds = classify_cpp_line_kinds(&source_lines);

    let Some(tree) = parse_cpp_tree(source) else {
        return fallback_cpp_scan(source, &line_kinds, is_header, is_test_file);
    };

    let mut collector = CppAstCollector {
        source: source.as_bytes(),
        source_lines: &source_lines,
        line_kinds: &line_kinds,
        is_header,
        in_test_scope: is_test_file,
        in_private_namespace: false,
        class_visibility_stack: Vec::new(),
        fn_complexity_stack: Vec::new(),
        test_ranges: Vec::new(),
        pub_items: 0,
        private_items: 0,
        fn_count: 0,
        max_fn_lines: 0,
        max_fn_complexity: 0,
        complexity_score: 0,
        unsafe_count: 0,
        test_fn_count: 0,
        includes: Vec::new(),
        has_main_fn: false,
    };

    collector.visit(tree.root_node());

    let (code_lines, comment_lines, test_lines) =
        summarize_line_kinds(&line_kinds, &collector.test_ranges, is_test_file);

    ParsedCppFile {
        code_lines,
        comment_lines,
        test_lines,
        pub_items: collector.pub_items,
        private_items: collector.private_items,
        fn_count: collector.fn_count,
        max_fn_lines: collector.max_fn_lines,
        max_fn_complexity: collector.max_fn_complexity,
        complexity_score: collector.complexity_score,
        unsafe_count: collector.unsafe_count,
        test_fn_count: collector.test_fn_count,
        includes: collector.includes,
        has_main_fn: collector.has_main_fn,
        is_header,
    }
}

fn parse_cpp_tree(source: &str) -> Option<tree_sitter::Tree> {
    let mut parser = Parser::new();
    let language = tree_sitter_cpp::LANGUAGE.into();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

struct CppAstCollector<'a> {
    source: &'a [u8],
    source_lines: &'a [&'a str],
    line_kinds: &'a [LineKind],
    is_header: bool,
    in_test_scope: bool,
    in_private_namespace: bool,
    class_visibility_stack: Vec<bool>, // true = public, false = private/protected
    fn_complexity_stack: Vec<usize>,
    test_ranges: Vec<(usize, usize)>,
    pub_items: usize,
    private_items: usize,
    fn_count: usize,
    max_fn_lines: usize,
    max_fn_complexity: usize,
    complexity_score: usize,
    unsafe_count: usize,
    test_fn_count: usize,
    includes: Vec<CppInclude>,
    has_main_fn: bool,
}

impl<'a> CppAstCollector<'a> {
    fn text(&self, node: Node<'_>) -> &'a str {
        node.utf8_text(self.source).unwrap_or("")
    }

    fn record_item_visibility(&mut self, is_public: bool) {
        if self.in_test_scope {
            return;
        }
        if is_public && !self.in_private_namespace {
            self.pub_items += 1;
        } else {
            self.private_items += 1;
        }
    }

    fn current_member_is_public(&self) -> Option<bool> {
        self.class_visibility_stack.last().copied()
    }

    fn record_branch_complexity(&mut self, weight: usize) {
        if self.in_test_scope {
            return;
        }
        self.complexity_score += weight;
        if let Some(current_fn_cx) = self.fn_complexity_stack.last_mut() {
            *current_fn_cx += weight;
        }
    }

    fn visit(&mut self, node: Node<'_>) {
        match node.kind() {
            "preproc_include" => {
                self.record_include(node);
                return;
            }
            "namespace_definition" => {
                self.visit_namespace(node);
                return;
            }
            "class_specifier" => {
                self.visit_class_or_struct(node, false);
                return;
            }
            "struct_specifier" => {
                self.visit_class_or_struct(node, true);
                return;
            }
            "enum_specifier" | "type_definition" | "alias_declaration" => {
                let is_pub = self.current_member_is_public().unwrap_or(self.is_header);
                self.record_item_visibility(is_pub);
                self.visit_children(node);
                return;
            }
            "function_definition" => {
                self.visit_function_definition(node);
                return;
            }
            "declaration" => {
                self.visit_declaration(node);
                return;
            }
            "field_declaration" => {
                self.visit_field_declaration(node);
                return;
            }
            "access_specifier" => {
                self.update_access_specifier(node);
                return;
            }
            "if_statement" | "for_statement" | "for_range_loop" | "while_statement"
            | "do_statement" | "catch_clause" | "conditional_expression" => {
                self.record_branch_complexity(1);
            }
            "switch_statement" => {
                let cases = count_direct_switch_cases(node);
                self.record_branch_complexity(cases.max(1));
            }
            "new_expression" | "delete_expression" | "gnu_asm_expression" | "ms_asm_block"
            | "asm_statement" => {
                if !self.in_test_scope {
                    self.unsafe_count += 1;
                }
            }
            "call_expression" => {
                self.check_call_expression(node);
            }
            _ => {}
        }

        self.visit_children(node);
    }

    fn visit_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.visit(child);
        }
    }

    fn record_include(&mut self, node: Node<'_>) {
        let Some(path_node) = node.child_by_field_name("path") else {
            return;
        };
        let raw = self.text(path_node).trim();
        if let Some(stripped) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            if !stripped.is_empty() {
                self.includes.push(CppInclude {
                    path: stripped.to_string(),
                    is_system: false,
                });
            }
        } else if let Some(stripped) = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
            if !stripped.is_empty() {
                self.includes.push(CppInclude {
                    path: stripped.to_string(),
                    is_system: true,
                });
            }
        }
    }

    fn visit_namespace(&mut self, node: Node<'_>) {
        let name = node
            .child_by_field_name("name")
            .map(|n| self.text(n).trim())
            .unwrap_or("");
        let is_private_ns = name.is_empty()
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "detail" | "details" | "internal" | "internals" | "impl"
            );
        let prev = self.in_private_namespace;
        self.in_private_namespace = prev || is_private_ns;
        self.visit_children(node);
        self.in_private_namespace = prev;
    }

    fn visit_class_or_struct(&mut self, node: Node<'_>, default_public: bool) {
        let has_body = node.child_by_field_name("body").is_some();
        if has_body {
            let outer_pub = self.current_member_is_public().unwrap_or(self.is_header);
            self.record_item_visibility(outer_pub);
        }
        self.class_visibility_stack.push(default_public);
        self.visit_children(node);
        self.class_visibility_stack.pop();
    }

    fn update_access_specifier(&mut self, node: Node<'_>) {
        let text = self.text(node).trim();
        if let Some(slot) = self.class_visibility_stack.last_mut() {
            *slot = text.starts_with("public");
        }
    }

    fn visit_function_definition(&mut self, node: Node<'_>) {
        let fn_name = extract_function_name(node, self.source);
        let is_test_macro = fn_name
            .as_deref()
            .map(|name| TEST_MACRO_NAMES.contains(&name))
            .unwrap_or(false);

        if self.in_test_scope || is_test_macro {
            if is_test_macro {
                self.test_fn_count += 1;
            }
            if !self.in_test_scope {
                let start = node.start_position().row + 1;
                let end = node.end_position().row + 1;
                self.test_ranges.push((start, end));
            }
            let prev = self.in_test_scope;
            self.in_test_scope = true;
            self.visit_children(node);
            self.in_test_scope = prev;
            return;
        }

        if fn_name.as_deref() == Some("main") && self.class_visibility_stack.is_empty() {
            self.has_main_fn = true;
        }

        let is_static = has_static_storage_specifier(node, self.source);
        let is_pub = match self.current_member_is_public() {
            Some(member_pub) => member_pub,
            None => !is_static,
        };
        self.record_item_visibility(is_pub);
        self.fn_count += 1;

        if let Some(body) = node.child_by_field_name("body") {
            let fn_lines =
                count_effective_body_lines(self.source_lines, self.line_kinds, body);
            self.max_fn_lines = self.max_fn_lines.max(fn_lines);
        }

        self.fn_complexity_stack.push(0);
        self.visit_children(node);
        if let Some(fn_cx) = self.fn_complexity_stack.pop() {
            self.max_fn_complexity = self.max_fn_complexity.max(fn_cx);
        }
    }

    fn visit_declaration(&mut self, node: Node<'_>) {
        // Only count top-level/namespace function declarations (prototypes in headers)
        if self.is_header && self.class_visibility_stack.is_empty() && has_function_declarator(node)
        {
            let is_static = has_static_storage_specifier(node, self.source);
            self.record_item_visibility(!is_static);
        }
        self.visit_children(node);
    }

    fn visit_field_declaration(&mut self, node: Node<'_>) {
        if has_function_declarator(node) {
            if let Some(member_pub) = self.current_member_is_public() {
                self.record_item_visibility(member_pub);
            }
        }
        self.visit_children(node);
    }

    fn check_call_expression(&mut self, node: Node<'_>) {
        let Some(callee) = node.child_by_field_name("function") else {
            return;
        };
        let callee_text = self.text(callee).trim();

        // Catch test macros parsed as call expressions (e.g. inside test files)
        if self.in_test_scope && TEST_MACRO_NAMES.contains(&callee_text) {
            self.test_fn_count += 1;
            return;
        }
        if self.in_test_scope {
            return;
        }

        if is_unsafe_cast_callee(callee, self.source) || is_unsafe_c_alloc_callee(callee, self.source)
        {
            self.unsafe_count += 1;
        }
    }
}

fn is_unsafe_cast_callee(callee: Node<'_>, source: &[u8]) -> bool {
    if callee.kind() != "template_function" {
        return false;
    }
    callee
        .child_by_field_name("name")
        .and_then(|n| n.utf8_text(source).ok())
        .map(|name| UNSAFE_CAST_FNS.contains(&name.trim()))
        .unwrap_or(false)
}

fn is_unsafe_c_alloc_callee(callee: Node<'_>, source: &[u8]) -> bool {
    match callee.kind() {
        "identifier" => callee
            .utf8_text(source)
            .ok()
            .map(|name| UNSAFE_C_ALLOC_FNS.contains(&name.trim()))
            .unwrap_or(false),
        "qualified_identifier" => {
            let scope = callee
                .child_by_field_name("scope")
                .and_then(|n| n.utf8_text(source).ok())
                .map(str::trim)
                .unwrap_or("");
            let name = callee
                .child_by_field_name("name")
                .and_then(|n| n.utf8_text(source).ok())
                .map(str::trim)
                .unwrap_or("");
            (scope.is_empty() || scope == "std") && UNSAFE_C_ALLOC_FNS.contains(&name)
        }
        // Member calls like `obj.free()` or `alloc->malloc()` are `field_expression` and excluded.
        _ => false,
    }
}

fn count_direct_switch_cases(switch_node: Node<'_>) -> usize {
    let Some(body) = switch_node.child_by_field_name("body") else {
        return 0;
    };
    let mut count = 0usize;
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if child.kind() == "case_statement" {
            count += 1;
        }
    }
    count
}

fn has_static_storage_specifier(node: Node<'_>, source: &[u8]) -> bool {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "storage_class_specifier"
            && child.utf8_text(source).ok().map(str::trim) == Some("static")
        {
            return true;
        }
    }
    false
}

fn has_function_declarator(node: Node<'_>) -> bool {
    let Some(mut decl) = node.child_by_field_name("declarator") else {
        return false;
    };
    loop {
        if decl.kind() == "function_declarator" {
            return true;
        }
        match decl.child_by_field_name("declarator") {
            Some(inner) => decl = inner,
            None => return false,
        }
    }
}

fn extract_function_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    let mut decl = node.child_by_field_name("declarator")?;
    loop {
        match decl.kind() {
            "identifier" | "field_identifier" | "destructor_name" | "operator_name" => {
                return decl.utf8_text(source).ok().map(|s| s.trim().to_string());
            }
            "qualified_identifier" => {
                if let Some(name) = decl.child_by_field_name("name") {
                    return name.utf8_text(source).ok().map(|s| s.trim().to_string());
                }
                return None;
            }
            "function_declarator"
            | "pointer_declarator"
            | "reference_declarator"
            | "parenthesized_declarator"
            | "attributed_declarator" => {
                decl = decl.child_by_field_name("declarator")?;
            }
            _ => {
                decl = decl.child_by_field_name("declarator")?;
            }
        }
    }
}

fn count_effective_body_lines(
    source_lines: &[&str],
    line_kinds: &[LineKind],
    body: Node<'_>,
) -> usize {
    let start = body.start_position();
    let end = body.end_position();
    let start_line = start.row + 1;
    let end_line = end.row + 1;
    if start_line > end_line {
        return 0;
    }

    if start_line == end_line {
        let Some(&line) = source_lines.get(start.row) else {
            return 0;
        };
        let slice = slice_bytes_safe(
            line,
            start.column.saturating_add(1),
            end.column.saturating_sub(1),
        );
        return usize::from(has_effective_code_fragment(slice));
    }

    let mut count = 0usize;
    if let Some(&first_line) = source_lines.get(start.row) {
        let after_open =
            slice_bytes_safe(first_line, start.column.saturating_add(1), first_line.len());
        if has_effective_code_fragment(after_open) {
            count += 1;
        }
    }

    let mid_start = start_line + 1;
    let mid_end = end_line.saturating_sub(1);
    if mid_start <= mid_end {
        for line_no in mid_start..=mid_end {
            if line_kinds.get(line_no - 1) == Some(&LineKind::Code) {
                count += 1;
            }
        }
    }

    if let Some(&last_line) = source_lines.get(end.row) {
        let before_close = slice_bytes_safe(last_line, 0, end.column.saturating_sub(1));
        if has_effective_code_fragment(before_close) {
            count += 1;
        }
    }

    count
}

fn slice_bytes_safe(s: &str, start: usize, end: usize) -> &str {
    let bytes_len = s.len();
    let mut lo = start.min(bytes_len);
    let mut hi = end.min(bytes_len);
    while lo < bytes_len && !s.is_char_boundary(lo) {
        lo += 1;
    }
    while hi > lo && !s.is_char_boundary(hi) {
        hi -= 1;
    }
    if lo >= hi {
        ""
    } else {
        &s[lo..hi]
    }
}

fn has_effective_code_fragment(fragment: &str) -> bool {
    let trimmed = fragment.trim();
    !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with("/*")
}

fn classify_cpp_line_kinds(source_lines: &[&str]) -> Vec<LineKind> {
    let mut kinds = Vec::with_capacity(source_lines.len());
    let mut in_block_comment = false;
    let mut raw_string_end: Option<String> = None;

    for raw_line in source_lines {
        if let Some(end_marker) = raw_string_end.clone() {
            kinds.push(LineKind::Code);
            if raw_line.contains(&end_marker) {
                raw_string_end = None;
            }
            continue;
        }

        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            kinds.push(LineKind::Blank);
            continue;
        }

        if in_block_comment {
            kinds.push(LineKind::Comment);
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }

        if trimmed.starts_with("//") {
            kinds.push(LineKind::Comment);
            continue;
        }

        if trimmed.starts_with("/*") {
            kinds.push(LineKind::Comment);
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }

        if let Some(end_marker) = detect_unclosed_raw_string(raw_line) {
            raw_string_end = Some(end_marker);
        }
        kinds.push(LineKind::Code);
    }

    kinds
}

fn detect_unclosed_raw_string(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b'R' && bytes[i + 1] == b'"' {
            let rest = &line[i + 2..];
            if let Some(paren_idx) = rest.find('(') {
                let delim = &rest[..paren_idx];
                if delim.len() <= 16
                    && delim
                        .chars()
                        .all(|c| !c.is_whitespace() && c != '(' && c != ')' && c != '\\')
                {
                    let end_marker = format!("){delim}\"");
                    let after_open = &rest[paren_idx + 1..];
                    if !after_open.contains(&end_marker) {
                        return Some(end_marker);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn summarize_line_kinds(
    line_kinds: &[LineKind],
    test_ranges: &[(usize, usize)],
    is_test_file: bool,
) -> (usize, usize, usize) {
    let mut code_lines = 0usize;
    let mut comment_lines = 0usize;
    let mut test_lines = 0usize;

    for (idx, kind) in line_kinds.iter().enumerate() {
        let line_no = idx + 1;
        match kind {
            LineKind::Blank => {}
            LineKind::Comment => comment_lines += 1,
            LineKind::Code => {
                let in_test = is_test_file
                    || test_ranges
                        .iter()
                        .any(|&(start, end)| line_no >= start && line_no <= end);
                if in_test {
                    test_lines += 1;
                } else {
                    code_lines += 1;
                }
            }
        }
    }

    (code_lines, comment_lines, test_lines)
}

fn fallback_cpp_scan(
    source: &str,
    line_kinds: &[LineKind],
    is_header: bool,
    is_test_file: bool,
) -> ParsedCppFile {
    let (code_lines, comment_lines, test_lines) =
        summarize_line_kinds(line_kinds, &[], is_test_file);
    let mut includes = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("#include") {
            let rest = rest.trim();
            if let Some(s) = rest.strip_prefix('"').and_then(|x| x.split('"').next()) {
                if !s.is_empty() {
                    includes.push(CppInclude {
                        path: s.to_string(),
                        is_system: false,
                    });
                }
            } else if let Some(s) = rest.strip_prefix('<').and_then(|x| x.split('>').next()) {
                if !s.is_empty() {
                    includes.push(CppInclude {
                        path: s.to_string(),
                        is_system: true,
                    });
                }
            }
        }
    }
    ParsedCppFile {
        code_lines,
        comment_lines,
        test_lines,
        includes,
        is_header,
        ..ParsedCppFile::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cpp_includes_functions_complexity_and_inline_tests() {
        let src = r#"
// Header comment
#include "engine/math.hpp"
#include <vector>

namespace core {

class Engine {
public:
    int compute(int x) {
        // leading comment inside body

        int acc = 0;
        for (int i = 0; i < x; ++i) {
            if (i % 2 == 0) {
                switch (i % 3) {
                    case 0: acc += 1; break;
                    case 1: acc += 2; break;
                    default: acc += 3; break;
                }
            }
        }
        return acc > 0 ? acc : 0;
    }

private:
    int helper(int v) { return v + 1; }
};

} // namespace core

TEST(EngineTest, ComputesPositive) {
    core::Engine e;
    int r = e.compute(4);
    (void)r;
}
"#;
        let parsed = parse_cpp_source(src, false, false);
        assert_eq!(parsed.includes.len(), 2);
        assert_eq!(
            parsed.includes[0],
            CppInclude {
                path: "engine/math.hpp".to_string(),
                is_system: false
            }
        );
        assert_eq!(
            parsed.includes[1],
            CppInclude {
                path: "vector".to_string(),
                is_system: true
            }
        );
        assert_eq!(parsed.fn_count, 2);
        // compute: for(1) + if(1) + switch(3 cases) + ternary(1) = 6
        assert_eq!(parsed.max_fn_complexity, 6);
        assert_eq!(parsed.complexity_score, 6);
        assert_eq!(parsed.max_fn_lines, 11);
        assert_eq!(parsed.test_fn_count, 1);
        assert!(parsed.test_lines >= 4);
        assert_eq!(parsed.unsafe_count, 0);
    }

    #[test]
    fn detects_broad_cpp_unsafe_operations_without_false_positives() {
        let src = r#"
#include <cstdlib>
#include <memory>

struct SafeAllocator {
    void free() {}
    void* malloc(size_t) { return nullptr; }
};

void safe_code() {
    // reinterpret_cast, const_cast, malloc, free, new, delete, asm in comments must be ignored
    const char* doc = "reinterpret_cast<int*>(x); new int; malloc(10); free(p);";
    auto ptr = std::make_unique<int>(42);
    auto shared = std::make_shared<int>(7);
    SafeAllocator alloc;
    alloc.free();
    alloc.malloc(8);
    (void)doc;
    (void)ptr;
    (void)shared;
}

void unsafe_code(const void* raw) {
    int* p1 = reinterpret_cast<int*>(const_cast<void*>(raw));
    int* p2 = new int[4];
    delete[] p2;
    void* buf = std::malloc(64);
    free(buf);
    asm volatile("nop");
    (void)p1;
}
"#;
        let parsed = parse_cpp_source(src, false, false);
        // reinterpret_cast(1) + const_cast(1) + new[](1) + delete[](1) + std::malloc(1) + free(1) + asm(1) = 7
        assert_eq!(parsed.unsafe_count, 7);
    }

    #[test]
    fn handles_raw_string_literals_and_main_detection() {
        let src = r##"
int main() {
    const char* s = R"(
// not a comment
/* also not a comment */
)";
    return s != nullptr ? 0 : 1;
}
"##;
        let parsed = parse_cpp_source(src, false, false);
        assert!(parsed.has_main_fn);
        assert_eq!(parsed.comment_lines, 0);
        assert_eq!(parsed.fn_count, 1);
        assert_eq!(parsed.complexity_score, 1);
    }
}
