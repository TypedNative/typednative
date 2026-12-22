//! Phase 49A §5.3/§5.4 — the pre-execution `NativeAbiKey` compatibility check.
//!
//! Every `extern(native)` provider and consumer records its
//! [`pkg::native::NativeAbiKey`] in artifact metadata (spec §5.3). Before any
//! artifact is executed, the consumer's key is compared against each
//! **referenced** provider artifact's recorded key (§5.4, the consumer/provider
//! pair):
//!
//! - no recorded key => **E4913** (absent metadata, hard rejection);
//! - a key whose ABI-relevant fields differ => **E4914** (mismatch, naming the
//!   fields).
//!
//! The check never substitutes full `CompilationInstanceId` equality and never
//! assumes compatibility (P49-10d). It is orchestrated by the driver before the
//! link/run step; the `build` crate owns the artifact-side logic (ENG layering
//! rule 5).

use diag::Diagnostic;
use pkg::native::{check_compatibility, NativeAbiKey};

use crate::buildgraph::BuildGraph;

/// `extern(native)` artifact metadata absent (spec §5.4).
pub const NATIVE_ABI_ABSENT: &str = "E4913";
/// `extern(native)` `NativeAbiKey` mismatch (spec §5.4).
pub const NATIVE_ABI_MISMATCH: &str = "E4914";

/// Checks `consumer` against the artifacts `graph` marks as **referenced**
/// `extern(native)` providers ([`BuildGraph::native_provider_ids`]).
///
/// Only referenced providers are visited (spec §5.4 names the consumer/provider
/// pair), so an unrelated keyless artifact is never reported as E4913. A
/// referenced provider that records no key is **E4913**; one whose key differs
/// from the consumer's is **E4914**. A matching provider contributes nothing.
/// Diagnostics are artifact-scoped (metadata is span-less).
pub fn check_links(graph: &BuildGraph, consumer: &NativeAbiKey) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for id in graph.native_provider_ids() {
        let Some(artifact) = graph.artifact(id) else {
            continue;
        };
        match check_compatibility(consumer, artifact.native_abi.as_ref()) {
            Ok(()) => {}
            Err(mismatch) => {
                diagnostics.push(mismatch.diagnostic(format!("artifact {}", artifact.id.0)))
            }
        }
    }
    diagnostics
}
