//! Emit the production runtime for standalone Phase 63 drop instrumentation.
fn main() {
    print!("{}", codegen_llvm::runtime_source_variant(false, false));
}
