use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprForLoop, ExprIf, ExprLoop, ExprMatch, ExprTry, ExprUnsafe, ExprWhile,
    ImplItemFn, Item, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct,
    ItemTrait, ItemType, ItemUse, Meta, UseTree, Visibility,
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
    pub complexity_score: usize,
    pub unsafe_count: usize,
    pub test_fn_count: usize,
    pub use_paths: Vec<Vec<String>>,
    pub declared_submodules: Vec<String>,
    pub test_only_submodules: Vec<String>,
}

pub fn parse_rust_source(source: &str, is_integration_test_file: bool) -> ParsedRustFile {
    let Ok(ast) = syn::parse_file(source) else {
        return fallback_line_scan(source, is_integration_test_file);
    };

    let mut collector = AstCollector {
        in_test_scope: is_integration_test_file,
        test_ranges: Vec::new(),
        pub_items: 0,
        private_items: 0,
        fn_count: 0,
        max_fn_lines: 0,
        complexity_score: 0,
        unsafe_count: 0,
        test_fn_count: 0,
        use_paths: Vec::new(),
        declared_submodules: Vec::new(),
        test_only_submodules: Vec::new(),
    };

    collector.visit_file(&ast);

    let (code_lines, comment_lines, test_lines) =
        classify_lines(source, &collector.test_ranges, is_integration_test_file);

    ParsedRustFile {
        code_lines,
        comment_lines,
        test_lines,
        pub_items: collector.pub_items,
        private_items: collector.private_items,
        fn_count: collector.fn_count,
        max_fn_lines: collector.max_fn_lines,
        complexity_score: collector.complexity_score,
        unsafe_count: collector.unsafe_count,
        test_fn_count: collector.test_fn_count,
        use_paths: collector.use_paths,
        declared_submodules: collector.declared_submodules,
        test_only_submodules: collector.test_only_submodules,
    }
}

struct AstCollector {
    in_test_scope: bool,
    test_ranges: Vec<(usize, usize)>,
    pub_items: usize,
    private_items: usize,
    fn_count: usize,
    max_fn_lines: usize,
    complexity_score: usize,
    unsafe_count: usize,
    test_fn_count: usize,
    use_paths: Vec<Vec<String>>,
    declared_submodules: Vec<String>,
    test_only_submodules: Vec<String>,
}

impl AstCollector {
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
}

impl<'ast> Visit<'ast> for AstCollector {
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
        let fn_lines = end.saturating_sub(start) + 1;
        self.max_fn_lines = self.max_fn_lines.max(fn_lines);
        if node.sig.unsafety.is_some() {
            self.unsafe_count += 1;
        }
        visit::visit_item_fn(self, node);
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
        let fn_lines = end.saturating_sub(start) + 1;
        self.max_fn_lines = self.max_fn_lines.max(fn_lines);
        if node.sig.unsafety.is_some() {
            self.unsafe_count += 1;
        }
        visit::visit_impl_item_fn(self, node);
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
        if !self.in_test_scope {
            self.complexity_score += 1;
        }
        visit::visit_expr_if(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        if !self.in_test_scope {
            self.complexity_score += node.arms.len().max(1);
        }
        visit::visit_expr_match(self, node);
    }

    fn visit_expr_loop(&mut self, node: &'ast ExprLoop) {
        if !self.in_test_scope {
            self.complexity_score += 1;
        }
        visit::visit_expr_loop(self, node);
    }

    fn visit_expr_for_loop(&mut self, node: &'ast ExprForLoop) {
        if !self.in_test_scope {
            self.complexity_score += 1;
        }
        visit::visit_expr_for_loop(self, node);
    }

    fn visit_expr_while(&mut self, node: &'ast ExprWhile) {
        if !self.in_test_scope {
            self.complexity_score += 1;
        }
        visit::visit_expr_while(self, node);
    }

    fn visit_expr_try(&mut self, node: &'ast ExprTry) {
        if !self.in_test_scope {
            self.complexity_score += 1;
        }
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

fn classify_lines(
    source: &str,
    test_ranges: &[(usize, usize)],
    is_integration_test_file: bool,
) -> (usize, usize, usize) {
    let mut code_lines = 0usize;
    let mut comment_lines = 0usize;
    let mut test_lines = 0usize;
    let mut in_block_comment = false;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if in_block_comment {
            comment_lines += 1;
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }

        if trimmed.starts_with("//") {
            comment_lines += 1;
            continue;
        }

        if trimmed.starts_with("/*") {
            comment_lines += 1;
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }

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

    (code_lines, comment_lines, test_lines)
}

fn fallback_line_scan(source: &str, is_integration_test_file: bool) -> ParsedRustFile {
    let (code_lines, comment_lines, test_lines) =
        classify_lines(source, &[], is_integration_test_file);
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
        assert_eq!(parsed.test_fn_count, 1);
        assert_eq!(parsed.unsafe_count, 1);
        assert!(parsed.complexity_score >= 1);
        assert_eq!(parsed.use_paths.len(), 2);
    }
}
