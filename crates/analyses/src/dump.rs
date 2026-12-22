//! A23-04 (phase-23 §8, P23.8.u2): a deterministic dump of the **effect summaries** the
//! alias analysis computes — the interprocedural `reads`/`modifies`/`escapes`/`fresh`/
//! `storage`/`opaque`/cancellation facts every access, storage and parallel decision
//! consumes. Pinning them makes a change in what the analysis infers reviewable instead
//! of only visible through a downstream verdict.

use crate::alias::{EffectMap, FnEffects, ParamPlace, StorageEffect, StorageEffectKind};
use mir::ReadTarget;
use resolve::DefTable;

/// Renders the whole effect map: one block per owner (sorted by name then `DefId`) and
/// per lifted closure (sorted by id).
pub fn effects(effects: &EffectMap, defs: &DefTable) -> String {
    let mut owners: Vec<(String, resolve::DefId)> = effects
        .map
        .keys()
        .map(|def| (defs.get(*def).name.to_string(), *def))
        .collect();
    owners.sort();

    let mut out = String::new();
    for (name, def) in owners {
        out.push_str(&format!("fn {name} #{}\n", def.0));
        render_summary(&mut out, &effects.map[&def], defs, "  ");
    }
    for (id, summary) in &effects.closures {
        out.push_str(&format!("closure #{id}\n"));
        render_summary(&mut out, summary, defs, "  ");
    }
    out
}

fn render_summary(out: &mut String, summary: &FnEffects, defs: &DefTable, indent: &str) {
    if !summary.reads.is_empty() {
        out.push_str(&format!(
            "{indent}reads {}\n",
            join(summary.reads.iter().map(|place| place_text(place, defs)))
        ));
    }
    if !summary.modifies.is_empty() {
        out.push_str(&format!(
            "{indent}modifies {}\n",
            join(summary.modifies.iter().map(|place| place_text(place, defs)))
        ));
    }
    if !summary.escapes.is_empty() {
        out.push_str(&format!(
            "{indent}escapes {}\n",
            join(summary.escapes.iter().map(|param| format!("p{param}")))
        ));
    }
    if !summary.fresh.is_empty() {
        out.push_str(&format!(
            "{indent}fresh {}\n",
            join(summary.fresh.iter().map(|local| format!("%{local}")))
        ));
    }
    if !summary.storage.is_empty() {
        out.push_str(&format!(
            "{indent}storage {}\n",
            join(
                summary
                    .storage
                    .iter()
                    .map(|effect| storage_text(effect, defs))
            )
        ));
    }
    let opaque = &summary.opaque;
    if opaque.any() {
        let mut parts = Vec::new();
        if opaque.memory {
            parts.push("memory".to_string());
        }
        if opaque.io {
            parts.push("io".to_string());
        }
        if opaque.global {
            parts.push("global".to_string());
        }
        out.push_str(&format!("{indent}opaque {}\n", parts.join(", ")));
    }
    if summary.cancellation_observable {
        out.push_str(&format!("{indent}cancellation\n"));
    }
}

/// `p<index>` for the whole parameter, `p<index>.<field>.<field>` for a path.
fn place_text(place: &ParamPlace, defs: &DefTable) -> String {
    let mut text = format!("p{}", place.param);
    for field in &place.path {
        text.push('.');
        text.push_str(defs.get(*field).name.as_ref());
    }
    text
}

fn storage_text(effect: &StorageEffect, defs: &DefTable) -> String {
    let kind = match effect.kind {
        StorageEffectKind::Read => "read",
        StorageEffectKind::Write => "write",
        StorageEffectKind::Move => "move",
    };
    let target = match effect.target {
        ReadTarget::Local(local) => format!("%{local}"),
        ReadTarget::Global(def) => defs.get(def).name.to_string(),
        ReadTarget::Static(def) => defs.get(def).name.to_string(),
    };
    format!("{kind} {target}")
}

fn join(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(", ")
}
