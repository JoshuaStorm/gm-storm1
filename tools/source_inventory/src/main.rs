//! Inventory source variants, including ARM-only code, without expanding macros.
use serde_json::{json, Value};
use syn::{
    spanned::Spanned,
    visit::{self, Visit},
    Attribute, Meta, Signature,
};

#[derive(Default)]
struct Inventory {
    owner: String,
    records: Vec<Value>,
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg")
                && a.parse_args::<Meta>()
                    .is_ok_and(|m| m.path().is_ident("test")))
    })
}

impl Inventory {
    fn function(&mut self, sig: &Signature, block: &syn::Block, attrs: &[Attribute]) {
        if test_only(attrs) {
            return;
        }
        let outer = std::mem::replace(&mut self.owner, sig.ident.to_string());
        self.records.push(
            json!({"kind":"fn","name":self.owner,"line":sig.span().start().line,
            "end":block.span().end().line,"unsafe":sig.unsafety.is_some()}),
        );
        self.visit_block(block);
        self.owner = outer;
    }
}

impl<'ast> Visit<'ast> for Inventory {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !test_only(&node.attrs) {
            visit::visit_item_mod(self, node)
        }
    }
    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if !test_only(&node.attrs) {
            visit::visit_item_impl(self, node)
        }
    }
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.function(&node.sig, &node.block, &node.attrs);
    }
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.function(&node.sig, &node.block, &node.attrs);
    }
    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(block) = &node.default {
            self.function(&node.sig, block, &node.attrs)
        }
    }
    fn visit_expr_unsafe(&mut self, node: &'ast syn::ExprUnsafe) {
        self.records
            .push(json!({"kind":"unsafe","name":self.owner,"line":node.span().start().line}));
        visit::visit_expr_unsafe(self, node);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let name = node.path.segments.last().unwrap().ident.to_string();
        if matches!(name.as_str(), "asm" | "global_asm" | "naked_asm") {
            self.records.push(
                json!({"kind":"asm","name":self.owner,"line":node.span().start().line,
                "tokens":node.tokens.to_string()}),
            );
        }
    }
}

fn inventory(src: &str) -> Vec<Value> {
    let file = syn::parse_file(src).expect("parse Rust inventory input");
    let mut result = Inventory::default();
    if !test_only(&file.attrs) {
        result.visit_file(&file)
    }
    result.records
}

fn main() {
    for file in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&file).unwrap();
        println!("{}", json!({"file":file,"records":inventory(&src)}));
    }
}

#[test]
fn resumes_after_test_items_and_ignores_comments() {
    let rows = inventory(
        r#"
        #[cfg(test)] const FIXTURE: u32 = 1;
        #[cfg(test)] mod tests { fn hidden(){asm!("hidden");} }
        // asm!("ignored");
        #[cfg(target_arch = "arm")]
        pub unsafe fn real() { core::arch::asm!("usat"); }
        impl Example { #[cfg(test)] fn helper(){} fn work(){unsafe {}} }
    "#,
    );
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1]["name"], "real");
    assert_eq!(rows[1]["line"], 6);
    assert_eq!(rows[3]["name"], "work");
}
