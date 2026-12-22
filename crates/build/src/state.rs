use std::collections::HashMap;

use pkg::graph::PackageData;

use crate::actions::{portable, BuildAction};
use crate::buildgraph::ProductKind;

/// The stable identity of an action: its owning package (`name@version`) plus
/// its declared outputs, never the session-local `ActionId` (CR-build-10).
/// Outputs are unique per package (E4423), so this names one action even after
/// `build.tn` grows another target or action and every id shifts.
pub fn action_identity(package: &PackageData, action: &BuildAction) -> String {
    let outputs: Vec<String> = action
        .outputs
        .iter()
        .map(|output| portable(output))
        .collect();
    format!("{}:{}", package.display_name(), outputs.join(","))
}

/// The [`GenerationState`] product dimension. Single source of truth shared by
/// the executor (which records outcomes) and [`crate::roots`] (which reads
/// them), so the encoding can never drift. The product is named by the action
/// that produces it plus its kind (CR-build-10): a product has exactly one
/// producing action, and an action's products share its validity.
pub fn product_state_key(kind: ProductKind, identity: &str) -> String {
    format!("product:{kind:?}:{identity}")
}

/// The [`GenerationState`] action dimension.
pub fn action_state_key(identity: &str) -> String {
    format!("action:{identity}")
}

/// Records which generation outcomes are still current.
///
/// Keys are `(product, action)` pairs: a generated source is valid only while
/// the specific action that produced the specific product still carries the
/// recorded key. Keying by action alone would be coarse — one action's key
/// could validate an unrelated product — so both the persisted and in-memory
/// lookup are product-aware.
///
/// Key formats are owned by the future executor; until then callers use
/// `"product:<id>"` / `"action:<id>"` strings (see `roots::build`).
#[derive(Default, Clone, Debug)]
pub struct GenerationState {
    keys: HashMap<(String, String), String>, // (product, action) -> ActionKey hex when produced
}

impl GenerationState {
    pub fn new() -> GenerationState {
        GenerationState::default()
    }
    pub fn record(&mut self, product: &str, action: &str, key: &str) {
        self.keys
            .insert((product.to_string(), action.to_string()), key.to_string());
    }
    pub fn key_of(&self, product: &str, action: &str) -> Option<&str> {
        self.keys
            .get(&(product.to_string(), action.to_string()))
            .map(String::as_str)
    }
    pub fn is_current(&self, product: &str, action: &str, key: &str) -> bool {
        self.key_of(product, action) == Some(key)
    }

    /// Exports every `(product, action, key)` triple in sorted order, so
    /// on-disk `session.json` snapshots are deterministic for identical
    /// state. Used only for persistence; the in-memory shape is unchanged.
    pub fn entries(&self) -> Vec<(String, String, String)> {
        let mut out: Vec<(String, String, String)> = self
            .keys
            .iter()
            .map(|((product, action), key)| (product.clone(), action.clone(), key.clone()))
            .collect();
        out.sort();
        out
    }

    /// Restores triples previously produced by [`GenerationState::entries`].
    /// Replaces the whole table; unknown shapes never occur because the
    /// loader only passes back triples it parsed from our own snapshot.
    pub fn restore(&mut self, entries: Vec<(String, String, String)>) {
        self.keys = entries
            .into_iter()
            .map(|(product, action, key)| ((product, action), key))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_scoped_to_product_and_action() {
        let mut state = GenerationState::new();
        state.record("product:0", "action:0", "key-a");
        assert!(state.is_current("product:0", "action:0", "key-a"));
        // Same action key must not validate a different product, nor a
        // different action on the same product.
        assert!(!state.is_current("product:1", "action:0", "key-a"));
        assert!(!state.is_current("product:0", "action:1", "key-a"));
        assert_eq!(state.key_of("product:1", "action:0"), None);
        assert_eq!(state.key_of("product:0", "action:0"), Some("key-a"));
    }
}
