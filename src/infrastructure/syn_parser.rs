use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprForLoop, ExprIf, ExprLoop, ExprMatch, ExprTry, ExprUnsafe, ExprWhile,
    ImplItemFn, Item, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct,
    ItemTrait, ItemType, ItemUse, Meta, TraitItemFn, UseTree, Visibility,
};

#[derive(Debug, Clone, Default)]
pub struct ParsedRustFile {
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
    pub use_paths: Vec<Vec<String>>,
    pub declared_submodules: Vec<String>,
    pub test_only_submodules: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Blank,
    Comment,
    Code,
}

pub fn parse_rust_source(source: &str, is_integration_test_file: bool) -> ParsedRustFile {
    let Ok(ast) = syn::parse_file(source) else {
        return fallback_line_scan(source, is_integration_test_file);
    };

    let source_lines: Vec<&str> = source.lines().collect();
    let line_kinds = classify_line_kinds(&source_lines);

    let mut collector = AstCollector {
        source_lines: &source_lines,
        line_kinds: &line_kinds,
        in_test_scope: is_integration_test_file,
        test_ranges: Vec::new(),
        pub_items: 0,
        private_items: 0,
        fn_count: 0,
        max_fn_lines: 0,
        max_fn_complexity: 0,
        fn_complexity_stack: Vec::new(),
        complexity_score: 0,
        unsafe_count: 0,
        test_fn_count: 0,
        use_paths: Vec::new(),
        declared_submodules: Vec::new(),
        test_only_submodules: Vec::new(),
    };

    collector.visit_file(&ast);

    let (code_lines, comment_lines, test_lines) =
        summarize_line_kinds(&line_kinds, &collector.test_ranges, is_integration_test_file);

    ParsedRustFile {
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
        use_paths: collector.use_paths,
        declared_submodules: collector.declared_submodules,
        test_only_submodules: collector.test_only_submodules,
    }
}

struct AstCollector<'a> {
    source_lines: &'a [&'a str],
    line_kinds: &'a [LineKind],
    in_test_scope: bool,
    test_ranges: Vec<(usize, usize)>,
    pub_items: usize,
    private_items: usize,
    fn_count: usize,
    max_fn_lines: usize,
    max_fn_complexity: usize,
    fn_complexity_stack: Vec<usize>,
    complexity_score: usize,
    unsafe_count: usize,
    test_fn_count: usize,
    use_paths: Vec<Vec<String>>,
    declared_submodules: Vec<String>,
    test_only_submodules: Vec<String>,
}

impl<'a> AstCollector<'a> {
    fn record_visibility(&mut self, vis: &Visibility) {
        if self.in_test_scope {
            return;
        }
        if matches!(vis, Visibility::Public(_)) {
            self.pub_items += 1;
        } else {
            self.private_items += 1;
        }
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
}

impl<'ast> Visit<'ast> for AstCollector<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        match item {
            Item::Struct(ItemStruct { attrs, vis, .. })
            | Item::Enum(ItemEnum { attrs, vis, .. })
            | Item::Trait(ItemTrait { attrs, vis, .. })
            | Item::Type(ItemType { attrs, vis, .. })
            | Item::Const(ItemConst { attrs, vis, .. })
            | Item::Static(ItemStatic { attrs, vis, .. }) => {
                if !has_cfg_test(attrs) {
                    self.record_visibility(vis);
                }
                if let Item::Trait(t) = item {
                    if !self.in_test_scope && t.unsafety.is_some() {
                        self.unsafe_count += 1;
                    }
                }
                visit::visit_item(self, item);
            }
            _ => visit::visit_item(self, item),
        }
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let is_cfg_test = has_cfg_test(&node.attrs);
        if is_cfg_test {
            if let Some((brace, _)) = &node.content {
                let start = first_attr_line(&node.attrs)
                    .unwrap_or_else(|| node.mod_token.span.start().line);
                let end = brace.span.close().end().line;
                self.test_ranges.push((start, end));
            } else {
                let target = extract_path_attr(&node.attrs)
                    .unwrap_or_else(|| node.ident.to_string());
                self.test_only_submodules.push(target);
            }
            let prev = self.in_test_scope;
            self.in_test_scope = true;
            visit::visit_item_mod(self, node);
            self.in_test_scope = prev;
            return;
        }

        self.record_visibility(&node.vis);
        if node.content.is_none() {
            self.declared_submodules.push(node.ident.to_string());
        }
        visit::visit_item_mod(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let is_test = self.in_test_scope || has_cfg_test(&node.attrs) || has_test_attr(&node.attrs);
        let start = first_attr_line(&node.attrs)
            .unwrap_or_else(|| node.sig.fn_token.span.start().line);
        let end = node.block.brace_token.span.close().end().line;

        if is_test {
            if has_test_attr(&node.attrs) {
                self.test_fn_count += 1;
            }
            if !self.in_test_scope {
                self.test_ranges.push((start, end));
            }
            let prev = self.in_test_scope;
            self.in_test_scope = true;
            visit::visit_item_fn(self, node);
            self.in_test_scope = prev;
            return;
        }

        self.record_visibility(&node.vis);
        self.fn_count += 1;
        let fn_lines = count_effective_body_lines(self.source_lines, self.line_kinds, &node.block);
        self.max_fn_lines = self.max_fn_lines.max(fn_lines);
        if node.sig.unsafety.is_some() {
            self.unsafe_count += 1;
        }
        self.fn_complexity_stack.push(0);
        visit::visit_item_fn(self, node);
        if let Some(fn_cx) = self.fn_complexity_stack.pop() {
            self.max_fn_complexity = self.max_fn_complexity.max(fn_cx);
        }
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if has_cfg_test(&node.attrs) {
            let start = first_attr_line(&node.attrs)
                .unwrap_or_else(|| node.impl_token.span.start().line);
            let end = node.brace_token.span.close().end().line;
            self.test_ranges.push((start, end));
            let prev = self.in_test_scope;
            self.in_test_scope = true;
            visit::visit_item_impl(self, node);
            self.in_test_scope = prev;
            return;
        }
        if !self.in_test_scope && node.unsafety.is_some() {
            self.unsafe_count += 1;
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        let is_test = self.in_test_scope || has_cfg_test(&node.attrs) || has_test_attr(&node.attrs);
        let start = first_attr_line(&node.attrs)
            .unwrap_or_else(|| node.sig.fn_token.span.start().line);
        let end = node.block.brace_token.span.close().end().line;

        if is_test {
            if has_test_attr(&node.attrs) {
                self.test_fn_count += 1;
            }
            if !self.in_test_scope {
                self.test_ranges.push((start, end));
            }
            let prev = self.in_test_scope;
            self.in_test_scope = true;
            visit::visit_impl_item_fn(self, node);
            self.in_test_scope = prev;
            return;
        }

        self.record_visibility(&node.vis);
        self.fn_count += 1;
        let fn_lines = count_effective_body_lines(self.source_lines, self.line_kinds, &node.block);
        self.max_fn_lines = self.max_fn_lines.max(fn_lines);
        if node.sig.unsafety.is_some() {
            self.unsafe_count += 1;
        }
        self.fn_complexity_stack.push(0);
        visit::visit_impl_item_fn(self, node);
        if let Some(fn_cx) = self.fn_complexity_stack.pop() {
            self.max_fn_complexity = self.max_fn_complexity.max(fn_cx);
        }
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if self.in_test_scope {
            visit::visit_trait_item_fn(self, node);
            return;
        }

        if node.sig.unsafety.is_some() {
            self.unsafe_count += 1;
        }

        if let Some(block) = &node.default {
            self.fn_count += 1;
            let fn_lines = count_effective_body_lines(self.source_lines, self.line_kinds, block);
            self.max_fn_lines = self.max_fn_lines.max(fn_lines);
            self.fn_complexity_stack.push(0);
            visit::visit_trait_item_fn(self, node);
            if let Some(fn_cx) = self.fn_complexity_stack.pop() {
                self.max_fn_complexity = self.max_fn_complexity.max(fn_cx);
            }
        } else {
            visit::visit_trait_item_fn(self, node);
        }
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        // Record use paths both in production and in integration tests (caller separates test files)
        if !self.in_test_scope || self.fn_count == 0 {
            let mut prefix = Vec::new();
            flatten_use_tree(&node.tree, &mut prefix, &mut self.use_paths);
        }
        visit::visit_item_use(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        self.record_branch_complexity(1);
        visit::visit_expr_if(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        self.record_branch_complexity(node.arms.len().max(1));
        visit::visit_expr_match(self, node);
    }

    fn visit_expr_loop(&mut self, node: &'ast ExprLoop) {
        self.record_branch_complexity(1);
        visit::visit_expr_loop(self, node);
    }

    fn visit_expr_for_loop(&mut self, node: &'ast ExprForLoop) {
        self.record_branch_complexity(1);
        visit::visit_expr_for_loop(self, node);
    }

    fn visit_expr_while(&mut self, node: &'ast ExprWhile) {
        self.record_branch_complexity(1);
        visit::visit_expr_while(self, node);
    }

    fn visit_expr_try(&mut self, node: &'ast ExprTry) {
        self.record_branch_complexity(1);
        visit::visit_expr_try(self, node);
    }

    fn visit_expr_unsafe(&mut self, node: &'ast ExprUnsafe) {
        if !self.in_test_scope {
            self.unsafe_count += 1;
        }
        visit::visit_expr_unsafe(self, node);
    }
}

fn first_attr_line(attrs: &[Attribute]) -> Option<usize> {
    attrs.first().map(|a| a.pound_token.span.start().line)
}

fn extract_path_attr(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if !attr.path().is_ident("path") {
            continue;
        }
        if let Meta::NameValue(nv) = &attr.meta {
            if let syn::Expr::Lit(expr_lit) = &nv.value {
                if let syn::Lit::Str(lit_str) = &expr_lit.lit {
                    return Some(lit_str.value());
                }
            }
        }
    }
    None
}

fn has_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident("cfg") {
            return false;
        }
        match &attr.meta {
            Meta::List(list) => list
                .tokens
                .to_string()
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|tok| tok == "test"),
            _ => false,
        }
    })
}

fn has_test_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .map(|seg| {
                let s = seg.ident.to_string();
                s == "test" || s.ends_with("_test")
            })
            .unwrap_or(false)
    })
}

fn flatten_use_tree(tree: &UseTree, prefix: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match tree {
        UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            flatten_use_tree(&p.tree, prefix, out);
            prefix.pop();
        }
        UseTree::Name(n) => {
            let mut full = prefix.clone();
            if n.ident != "self" {
                full.push(n.ident.to_string());
            }
            if !full.is_empty() {
                out.push(full);
            }
        }
        UseTree::Rename(r) => {
            let mut full = prefix.clone();
            if r.ident != "self" {
                full.push(r.ident.to_string());
            }
            if !full.is_empty() {
                out.push(full);
            }
        }
        UseTree::Glob(_) => {
            if !prefix.is_empty() {
                out.push(prefix.clone());
            }
        }
        UseTree::Group(g) => {
            for item in &g.items {
                flatten_use_tree(item, prefix, out);
            }
        }
    }
}

fn count_effective_body_lines(
    source_lines: &[&str],
    line_kinds: &[LineKind],
    block: &syn::Block,
) -> usize {
    let open = block.brace_token.span.open().end();
    let close = block.brace_token.span.close().start();
    if open.line == 0 || close.line == 0 || open.line > close.line {
        return 0;
    }

    if open.line == close.line {
        let Some(&line) = source_lines.get(open.line - 1) else {
            return 0;
        };
        let inside: String = line
            .chars()
            .skip(open.column)
            .take(close.column.saturating_sub(open.column))
            .collect();
        return usize::from(has_effective_code_fragment(&inside));
    }

    let mut count = 0usize;
    if let Some(&first_line) = source_lines.get(open.line - 1) {
        let after_open: String = first_line.chars().skip(open.column).collect();
        if has_effective_code_fragment(&after_open) {
            count += 1;
        }
    }

    let mid_start = open.line + 1;
    let mid_end = close.line.saturating_sub(1);
    if mid_start <= mid_end {
        for line_no in mid_start..=mid_end {
            if line_kinds.get(line_no - 1) == Some(&LineKind::Code) {
                count += 1;
            }
        }
    }

    if let Some(&last_line) = source_lines.get(close.line - 1) {
        let before_close: String = last_line.chars().take(close.column).collect();
        if has_effective_code_fragment(&before_close) {
            count += 1;
        }
    }

    count
}

fn has_effective_code_fragment(fragment: &str) -> bool {
    let trimmed = fragment.trim();
    !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with("/*")
}

fn classify_line_kinds(source_lines: &[&str]) -> Vec<LineKind> {
    let mut kinds = Vec::with_capacity(source_lines.len());
    let mut in_block_comment = false;

    for raw_line in source_lines {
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

        kinds.push(LineKind::Code);
    }

    kinds
}

fn summarize_line_kinds(
    line_kinds: &[LineKind],
    test_ranges: &[(usize, usize)],
    is_integration_test_file: bool,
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
                let in_test = is_integration_test_file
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

fn fallback_line_scan(source: &str, is_integration_test_file: bool) -> ParsedRustFile {
    let source_lines: Vec<&str> = source.lines().collect();
    let line_kinds = classify_line_kinds(&source_lines);
    let (code_lines, comment_lines, test_lines) =
        summarize_line_kinds(&line_kinds, &[], is_integration_test_file);
    ParsedRustFile {
        code_lines,
        comment_lines,
        test_lines,
        ..ParsedRustFile::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rust_items_unsafe_uses_and_separates_cfg_test_lines() {
        let src = r#"
// Module header comment
use crate::domain::{balance::BalanceReport, repo_graph::Vec3};

pub struct Engine {
    value: i32,
}

impl Engine {
    pub fn compute(&self, x: i32) -> i32 {
        if x > 0 {
            unsafe { *(&x as *const i32) }
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works() {
        let e = Engine { value: 1 };
        assert_eq!(e.compute(2), 2);
    }
}
"#;
        let parsed = parse_rust_source(src, false);
        assert!(parsed.code_lines >= 10);
        assert!(parsed.test_lines >= 6);
        assert_eq!(parsed.comment_lines, 1);
        assert_eq!(parsed.pub_items, 2); // pub struct Engine + pub fn compute
        assert_eq!(parsed.fn_count, 1);
        assert_eq!(parsed.max_fn_lines, 5);
        assert_eq!(parsed.max_fn_complexity, 1);
        assert_eq!(parsed.test_fn_count, 1);
        assert_eq!(parsed.unsafe_count, 1);
        assert!(parsed.complexity_score >= 1);
        assert_eq!(parsed.use_paths.len(), 2);
    }

    #[test]
    fn fn_lines_counts_only_effective_body_lines_and_tracks_per_fn_complexity() {
        let src = r#"
/// Doc comment line 1
/// Doc comment line 2
/// Doc comment line 3
#[inline]
pub fn well_documented(
    a: i32,
    b: i32,
) -> i32 {
    // leading comment inside body

    /* multi-line
       block comment */
    let sum = a + b;

    if sum > 0 {
        sum
    } else {
        0
    }
}

pub fn branchy(x: i32) -> i32 {
    let mut acc = 0;
    for i in 0..x {
        if i % 2 == 0 {
            acc += match i % 3 {
                0 => 1,
                1 => 2,
                _ => 3,
            };
        }
    }
    acc
}

pub fn one_liner(x: i32) -> i32 { x + 1 }
pub fn empty_fn() {}
"#;
        let parsed = parse_rust_source(src, false);
        // well_documented body effective lines: let sum + if + sum + } else { + 0 + } = 6 lines (doc/attr/sig/comments/blanks excluded)
        // branchy body effective lines: 11 lines
        assert_eq!(parsed.max_fn_lines, 11);
        // branchy complexity: for(1) + if(1) + match(3 arms) = 5; well_documented = 1 -> file total = 6, max_fn = 5
        assert_eq!(parsed.max_fn_complexity, 5);
        assert_eq!(parsed.complexity_score, 6);
    }

    #[test]
    fn trait_default_methods_count_effective_lines_complexity_and_unsafe() {
        let src = r#"
pub trait Processor {
    fn required_only(&self, x: i32) -> i32;
    unsafe fn raw_hook(&self, ptr: *const u8);

    /// Trait default method doc comment (excluded from effective body lines)
    fn process_default(&self, items: &[i32]) -> i32 {
        let mut total = 0;
        for &v in items {
            if v > 0 {
                total += match v % 2 {
                    0 => v,
                    _ => v + 1,
                };
            }
        }
        total
    }
}
"#;
        let parsed = parse_rust_source(src, false);
        assert_eq!(parsed.fn_count, 1); // only default implementation body counts
        assert_eq!(parsed.max_fn_lines, 10);
        assert_eq!(parsed.max_fn_complexity, 4); // for(1) + if(1) + match(2 arms)
        assert_eq!(parsed.complexity_score, 4);
        assert_eq!(parsed.unsafe_count, 1); // unsafe fn raw_hook
    }
}
