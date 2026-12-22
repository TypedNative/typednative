//! The per-node type map of the checker (phase 55 §2.1 item 7).
//!
//! A structural `for field` body is checked once per field, and a node's type can
//! differ per field (`v.(f)` on `struct Row { id: i32, name: string }`). The map
//! therefore writes into a **layer** while one iteration is checked and retains
//! that layer under the iteration's path, so [HIR](crate) lowers one expansion
//! per field with that field's types.

use std::collections::HashMap;
use std::ops::Index;

use ast::NodeId;

use crate::TyId;

/// One axis of a field-iteration context.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FieldStep {
    /// One instantiation of a generic function (phase 55 rev 9, P55-11): a
    /// `for field` loop over a type parameter is checked and lowered once per
    /// instantiation, and the position in `CheckResult::instances` is the key.
    Instance(u32),
    /// One iteration of a `for field` loop.
    Field {
        /// The loop's statement node.
        loop_node: NodeId,
        /// The field's position in the domain.
        index: u16,
    },
}

/// One iteration of every `for field` loop, outer loop first: the loop's statement
/// node and the position of the field in its domain, under the instantiation when
/// the loop iterates a type parameter.
///
/// The loop's node is part of the key, not only the position: two *sequential*
/// loops in one function would otherwise both be `[0]`, `[1]`, ... and the second
/// loop's retained layer would overwrite the first's, so the first loop's body
/// would lower against the second's types. A `NodeId` is stable and both the
/// checker and HIR read it from the same statement.
pub type FieldPath = Vec<FieldStep>;

/// Maps AST occurrences to their types.
///
/// `get` and `Index` answer with the layer open at the moment of the read and then
/// with the base map, which is "the value of the iteration being checked" for
/// every reader in `check` (a node is read only after the same iteration wrote
/// it). `values` also walks the retained layers, so the two invariants that sweep
/// the map - no `Infer` escapes, every concrete type reaches the instance records
/// - keep covering the body of a field loop.
#[derive(Debug, Default)]
pub struct TypeMap {
    base: HashMap<NodeId, TyId>,
    /// One open layer per `for field` iteration being checked, innermost last.
    /// A read sees the innermost layer that wrote the node (a body checked inside
    /// two loops keeps both).
    layers: Vec<HashMap<NodeId, TyId>>,
    /// One entry per checked iteration of every `for field` loop. `CheckResult`
    /// exposes it to HIR, which reads a node's type for the path it is lowering.
    retained: HashMap<FieldPath, HashMap<NodeId, TyId>>,
}

impl TypeMap {
    /// Records `node`'s type: in the open field layer, or in the base map.
    pub fn insert(&mut self, node: NodeId, ty: TyId) {
        match self.layers.last_mut() {
            Some(layer) => {
                layer.insert(node, ty);
            }
            None => {
                self.base.insert(node, ty);
            }
        }
    }

    /// The type of `node`: the open layer first, then the base map.
    pub fn get(&self, node: &NodeId) -> Option<&TyId> {
        for layer in self.layers.iter().rev() {
            if let Some(ty) = layer.get(node) {
                return Some(ty);
            }
        }
        self.base.get(node)
    }

    /// Every recorded type: the base, the open layer and every retained layer.
    pub fn values(&self) -> impl Iterator<Item = &TyId> {
        self.base
            .values()
            .chain(self.layers.iter().flat_map(|layer| layer.values()))
            .chain(self.retained.values().flat_map(|layer| layer.values()))
    }

    /// Opens the layer for one field iteration. It starts empty: the iteration
    /// inserts every node it checks again, so a read inside the body never sees a
    /// sibling iteration's type.
    pub fn begin_field(&mut self) {
        self.layers.push(HashMap::new());
    }

    /// Closes the layer of one iteration and retains it under `path`.
    pub fn end_field(&mut self, path: FieldPath) {
        if let Some(layer) = self.layers.pop() {
            self.retained.insert(path, layer);
        }
    }

    /// Applies `canonicalize` to every recorded type, retained layers included:
    /// the sweep in `finish` runs after the layers are closed, so `insert` would
    /// leave a retained layer carrying a stale inference variable.
    pub fn canonicalize_all(&mut self, mut canonicalize: impl FnMut(TyId) -> TyId) {
        for ty in self.base.values_mut() {
            *ty = canonicalize(*ty);
        }
        for layer in &mut self.layers {
            for ty in layer.values_mut() {
                *ty = canonicalize(*ty);
            }
        }
        for layer in self.retained.values_mut() {
            for ty in layer.values_mut() {
                *ty = canonicalize(*ty);
            }
        }
    }

    /// Splits into the base map and the retained per-field maps that
    /// `CheckResult` exposes.
    pub fn into_parts(
        self,
    ) -> (
        HashMap<NodeId, TyId>,
        HashMap<FieldPath, HashMap<NodeId, TyId>>,
    ) {
        (self.base, self.retained)
    }

    /// Reconstructs the map from a completed check's base and retained layers
    /// (Phase 56 rev 70: an unchanged module's recorded types are reused).
    pub fn from_parts(
        base: HashMap<NodeId, TyId>,
        retained: HashMap<FieldPath, HashMap<NodeId, TyId>>,
    ) -> TypeMap {
        TypeMap {
            base,
            layers: Vec::new(),
            retained,
        }
    }
}

impl Index<&NodeId> for TypeMap {
    type Output = TyId;

    fn index(&self, node: &NodeId) -> &TyId {
        self.get(node)
            .expect("type map: this node was never checked")
    }
}
