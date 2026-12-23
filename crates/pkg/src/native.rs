//! Phase 49A §5 — the `NativeAbiKey` physical ABI projection.
//!
//! Full `CompilationInstanceId` equality is too strict for binary
//! compatibility (spec §5.2), so `extern(native)` artifacts carry the
//! ABI-relevant projection
//!
//! ```text
//! NativeAbiKey = { TargetAbi, NativeAbiEpoch, DataLayoutClass, ABI-relevant features }
//! ```
//!
//! in their artifact metadata. It is validated at link/compatibility time,
//! **before execution** (spec §5.3): a referenced artifact with no key
//! metadata is **E4913** and a key whose ABI-relevant fields differ from the
//! consumer's is **E4914** (spec §5.4). Both are hard rejections; there is no
//! "assume compatible" fallback, and `CompilationInstanceId` equality is never
//! substituted for the key (P49-10d).
//!
//! This module owns only the key and the field comparison. The Phase 44
//! artifact carrier is [`crate::PackageGraph`]'s sibling `build::buildgraph`
//! layer; the pre-execution check is orchestrated by `build::native` and the
//! driver. `TargetAbi`/`DataLayoutClass` here mirror `ty::abi::TargetProfile`
//! (the type layer cannot depend on this crate) — the two lists must stay in
//! step.

use diag::Diagnostic;

/// The v1 `NativeAbiEpoch` (spec §5.1). It increments when any ABI-visible
/// behavior changes; v1 has exactly one epoch.
pub const NATIVE_ABI_EPOCH_V1: u32 = 1;

/// The selected target ABI profile (spec §3.8/§5.2). v1 supports the four
/// x86-64 profiles.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TargetAbi {
    WindowsMsvc,
    /// Windows GNU has LLP64 widths and a distinct ABI identity.
    WindowsGnu,
    LinuxGnu,
    LinuxMusl,
}

impl TargetAbi {
    /// `x86_64-pc-windows-msvc` (LLP64).
    pub const WINDOWS_TRIPLE: &'static str = "x86_64-pc-windows-msvc";
    /// `x86_64-unknown-linux-gnu` (LP64).
    pub const LINUX_TRIPLE: &'static str = "x86_64-unknown-linux-gnu";
    pub const MUSL_TRIPLE: &'static str = "x86_64-unknown-linux-musl";

    /// The profile's canonical `--target-triple` spelling.
    pub fn triple(self) -> &'static str {
        match self {
            TargetAbi::WindowsGnu => "x86_64-w64-windows-gnu",
            TargetAbi::WindowsMsvc => Self::WINDOWS_TRIPLE,
            TargetAbi::LinuxGnu => Self::LINUX_TRIPLE,
            TargetAbi::LinuxMusl => Self::MUSL_TRIPLE,
        }
    }

    /// The target's `DataLayoutClass` (spec §3.8): LLP64 for both Windows ABIs,
    /// LP64 for Linux GNU and musl. Both use 8-byte pointer alignment.
    pub fn data_layout(self) -> DataLayoutClass {
        match self {
            TargetAbi::WindowsMsvc | TargetAbi::WindowsGnu => DataLayoutClass::Llp64,
            TargetAbi::LinuxGnu | TargetAbi::LinuxMusl => DataLayoutClass::Lp64,
        }
    }

    /// Resolves a `--target-triple` value to a v1 profile. An absent/empty
    /// triple means the host default.
    pub fn of_triple(triple: Option<&str>) -> Option<TargetAbi> {
        match triple {
            Some(
                "x86_64-w64-windows-gnu" | "x86_64-pc-windows-gnu" | "x86_64-unknown-windows-gnu",
            ) => Some(TargetAbi::WindowsGnu),
            Some(Self::WINDOWS_TRIPLE) => Some(TargetAbi::WindowsMsvc),
            Some(Self::LINUX_TRIPLE) => Some(TargetAbi::LinuxGnu),
            Some(Self::MUSL_TRIPLE | "x86_64-pc-linux-musl") => Some(TargetAbi::LinuxMusl),
            Some("") | None => Self::host(),
            Some(_) => None,
        }
    }

    /// The v1 profile of the host this compiler binary was built for, if any.
    pub fn host() -> Option<TargetAbi> {
        if cfg!(all(
            target_arch = "x86_64",
            target_os = "windows",
            target_env = "gnu"
        )) {
            Some(TargetAbi::WindowsGnu)
        } else if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
            Some(TargetAbi::WindowsMsvc)
        } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
            if cfg!(target_env = "musl") {
                Some(TargetAbi::LinuxMusl)
            } else {
                Some(TargetAbi::LinuxGnu)
            }
        } else {
            None
        }
    }
}

/// The target data-layout class governing ABI-relevant layout/alignment
/// (spec §3.8/§5.2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DataLayoutClass {
    /// 32-bit `long`; 64-bit pointer (`x86_64-pc-windows-msvc`).
    Llp64,
    /// 64-bit `long`; 64-bit pointer (`x86_64-unknown-linux-gnu`).
    Lp64,
}

impl DataLayoutClass {
    pub fn as_str(self) -> &'static str {
        match self {
            DataLayoutClass::Llp64 => "llp64",
            DataLayoutClass::Lp64 => "lp64",
        }
    }
}

/// The ABI-relevant projection carried in `extern(native)` artifact metadata
/// (spec §5.2). Field order matches the specification.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NativeAbiKey {
    /// The selected target ABI profile.
    pub target_abi: TargetAbi,
    /// The `NativeAbiEpoch` (spec §5.1).
    pub epoch: u32,
    /// The target data-layout class.
    pub data_layout: DataLayoutClass,
    /// ABI-relevant target/configuration features, normalized to a sorted,
    /// duplicate-free `+name`/`-name` list so flag order cannot perturb the
    /// key (spec §5.2).
    ///
    /// SPEC-GAP: phase-49 §5.2 — the current projection copies the full
    /// codegen-relevant `--target-features` list, so a codegen-only feature
    /// (for example `+avx2`) is treated as ABI-significant and can raise a
    /// false **E4914**. Narrowing this to the target features that can change
    /// ABI-visible behavior requires a per-target ABI-relevance table, which
    /// v1 does not yet fix; the over-approximation is recorded rather than
    /// left silent.
    pub features: Vec<String>,
}

impl NativeAbiKey {
    /// Builds a key with an explicit epoch. `features` is normalized.
    pub fn new(target_abi: TargetAbi, epoch: u32, features: &[(String, bool)]) -> NativeAbiKey {
        let mut normalized: Vec<String> = features
            .iter()
            .map(|(name, enabled)| format!("{}{}", if *enabled { '+' } else { '-' }, name))
            .collect();
        normalized.sort();
        normalized.dedup();
        NativeAbiKey {
            target_abi,
            epoch,
            data_layout: target_abi.data_layout(),
            features: normalized,
        }
    }

    /// The v1 key for a target ABI.
    pub fn v1(target_abi: TargetAbi, features: &[(String, bool)]) -> NativeAbiKey {
        NativeAbiKey::new(target_abi, NATIVE_ABI_EPOCH_V1, features)
    }

    /// The v1 key for a `--target-triple` value; `None` when the target is
    /// outside the two supported profiles (the boundary is then **E4909**,
    /// reported by the type layer).
    ///
    /// SPEC-GAP: phase-49 §5.2 — `features` is taken verbatim from the codegen
    /// configuration rather than filtered to the ABI-relevant subset; see the
    /// [`NativeAbiKey::features`] note. `cpu` is deliberately excluded (a
    /// microarchitecture choice is not ABI-visible on the v1 profiles).
    pub fn for_target(triple: Option<&str>, features: &[(String, bool)]) -> Option<NativeAbiKey> {
        TargetAbi::of_triple(triple).map(|abi| NativeAbiKey::v1(abi, features))
    }

    /// A stable, human-readable rendering for diagnostics and artifact dumps.
    pub fn summary(&self) -> String {
        let features = if self.features.is_empty() {
            "-".to_string()
        } else {
            self.features.join(",")
        };
        format!(
            "target-abi={} epoch={} data-layout={} features={features}",
            self.target_abi.triple(),
            self.epoch,
            self.data_layout.as_str(),
        )
    }
}

/// One mismatching ABI-relevant field (spec §5.4: E4914 reports the fields).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FieldMismatch {
    /// The field name (`target_abi`, `epoch`, `data_layout`, `features`).
    pub field: &'static str,
    /// The consumer's expected value.
    pub expected: String,
    /// The provider's recorded value.
    pub actual: String,
}

/// A failed `NativeAbiKey` check (spec §5.4).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NativeAbiMismatch {
    /// The referenced artifact carries no key metadata (**E4913**).
    Absent,
    /// The key's ABI-relevant fields differ (**E4914**).
    Fields(Vec<FieldMismatch>),
}

impl NativeAbiMismatch {
    /// The primary diagnostic code: **E4913** absent, **E4914** mismatch.
    pub fn code(&self) -> &'static str {
        match self {
            NativeAbiMismatch::Absent => "E4913",
            NativeAbiMismatch::Fields(_) => "E4914",
        }
    }

    /// A one-line description naming the offending condition and, for E4914,
    /// every mismatching ABI-relevant field.
    pub fn message(&self) -> String {
        match self {
            NativeAbiMismatch::Absent => {
                "the referenced `extern(native)` artifact carries no `NativeAbiKey` \
                 metadata; compatibility cannot be assumed (Phase 49 §5.4)"
                    .to_string()
            }
            NativeAbiMismatch::Fields(fields) => {
                let detail = fields
                    .iter()
                    .map(|f| {
                        format!(
                            "{} (consumer {}, provider {})",
                            f.field, f.expected, f.actual
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "the referenced `extern(native)` artifact's `NativeAbiKey` does not \
                     match the consumer's: {detail} (Phase 49 §5.4)"
                )
            }
        }
    }

    /// Builds the hard-rejection diagnostic. `subject` names the artifact pair
    /// (for example `artifact 0`); artifact metadata is span-less.
    pub fn diagnostic(&self, subject: impl std::fmt::Display) -> Diagnostic {
        Diagnostic::error(self.code(), format!("{subject}: {}", self.message()))
    }
}

/// Compares a consumer key against a provider's recorded metadata.
///
/// `None` is the absent case (**E4913**); otherwise every ABI-relevant field
/// must match (**E4914**), not just the epoch (spec §5.5 counterexample 3).
pub fn check_compatibility(
    consumer: &NativeAbiKey,
    provider: Option<&NativeAbiKey>,
) -> Result<(), NativeAbiMismatch> {
    let Some(provider) = provider else {
        return Err(NativeAbiMismatch::Absent);
    };
    let mut fields = Vec::new();
    if consumer.target_abi != provider.target_abi {
        fields.push(FieldMismatch {
            field: "target_abi",
            expected: consumer.target_abi.triple().to_string(),
            actual: provider.target_abi.triple().to_string(),
        });
    }
    if consumer.epoch != provider.epoch {
        fields.push(FieldMismatch {
            field: "epoch",
            expected: consumer.epoch.to_string(),
            actual: provider.epoch.to_string(),
        });
    }
    if consumer.data_layout != provider.data_layout {
        fields.push(FieldMismatch {
            field: "data_layout",
            expected: consumer.data_layout.as_str().to_string(),
            actual: provider.data_layout.as_str().to_string(),
        });
    }
    if consumer.features != provider.features {
        fields.push(FieldMismatch {
            field: "features",
            expected: features_label(&consumer.features),
            actual: features_label(&provider.features),
        });
    }
    if fields.is_empty() {
        Ok(())
    } else {
        Err(NativeAbiMismatch::Fields(fields))
    }
}

fn features_label(features: &[String]) -> String {
    if features.is_empty() {
        "-".to_string()
    } else {
        features.join(",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows() -> NativeAbiKey {
        NativeAbiKey::v1(TargetAbi::WindowsMsvc, &[])
    }

    #[test]
    fn musl_is_lp64_but_incompatible_with_glibc() {
        let musl = NativeAbiKey::v1(TargetAbi::LinuxMusl, &[]);
        let gnu = NativeAbiKey::v1(TargetAbi::LinuxGnu, &[]);
        assert_eq!(musl.data_layout, DataLayoutClass::Lp64);
        assert_eq!(TargetAbi::LinuxMusl.triple(), "x86_64-unknown-linux-musl");
        for vendor in ["pc", "unknown"] {
            let triple = format!("x86_64-{vendor}-linux-musl");
            assert_eq!(
                NativeAbiKey::for_target(Some(&triple), &[]).as_ref(),
                Some(&musl)
            );
        }
        for (a, b) in [(&gnu, &musl), (&musl, &gnu)] {
            assert_eq!(check_compatibility(a, Some(b)).unwrap_err().code(), "E4914");
        }
    }

    #[test]
    fn for_target_accepts_windows_and_linux() {
        assert_eq!(
            NativeAbiKey::for_target(Some(TargetAbi::WINDOWS_TRIPLE), &[]),
            Some(windows())
        );
        let linux = NativeAbiKey::for_target(Some(TargetAbi::LINUX_TRIPLE), &[]);
        assert!(linux.is_some());
        assert_eq!(linux.unwrap().data_layout, DataLayoutClass::Lp64);
    }

    #[test]
    fn for_target_rejects_other_targets() {
        assert!(NativeAbiKey::for_target(Some("aarch64-unknown-linux-gnu"), &[]).is_none());
        assert!(NativeAbiKey::for_target(Some("x86_64-apple-darwin"), &[]).is_none());
    }

    #[test]
    fn windows_gnu_is_llp64_but_not_msvc() {
        let gnu = NativeAbiKey::v1(TargetAbi::WindowsGnu, &[]);
        assert_eq!(gnu.data_layout, DataLayoutClass::Llp64);
        for vendor in ["pc", "unknown", "w64"] {
            let triple = format!("x86_64-{vendor}-windows-gnu");
            assert_eq!(
                NativeAbiKey::for_target(Some(&triple), &[]).as_ref(),
                Some(&gnu)
            );
        }
        assert_eq!(
            check_compatibility(&gnu, Some(&windows()))
                .unwrap_err()
                .code(),
            "E4914"
        );
        assert_eq!(
            check_compatibility(&windows(), Some(&gnu))
                .unwrap_err()
                .code(),
            "E4914"
        );
    }

    #[test]
    fn matching_key_is_accepted() {
        assert_eq!(check_compatibility(&windows(), Some(&windows())), Ok(()));
    }

    #[test]
    fn absent_metadata_is_e4913() {
        let error = check_compatibility(&windows(), None).unwrap_err();
        assert_eq!(error.code(), "E4913");
        assert!(matches!(error, NativeAbiMismatch::Absent));
    }

    #[test]
    fn epoch_mismatch_is_e4914_naming_epoch() {
        let provider = NativeAbiKey::new(TargetAbi::WindowsMsvc, NATIVE_ABI_EPOCH_V1 + 1, &[]);
        let error = check_compatibility(&windows(), Some(&provider)).unwrap_err();
        assert_eq!(error.code(), "E4914");
        match error {
            NativeAbiMismatch::Fields(fields) => {
                assert_eq!(fields.len(), 1);
                assert_eq!(fields[0].field, "epoch");
            }
            other => panic!("expected field mismatch, got {other:?}"),
        }
    }

    #[test]
    fn target_and_layout_mismatch_are_reported() {
        let consumer = windows();
        // A provider for another target also differs in data layout.
        let provider = NativeAbiKey::v1(TargetAbi::LinuxGnu, &[]);
        let error = check_compatibility(&consumer, Some(&provider)).unwrap_err();
        match error {
            NativeAbiMismatch::Fields(fields) => {
                let names: Vec<_> = fields.iter().map(|f| f.field).collect();
                assert!(names.contains(&"target_abi"), "{names:?}");
                assert!(names.contains(&"data_layout"), "{names:?}");
            }
            other => panic!("expected field mismatch, got {other:?}"),
        }
    }

    #[test]
    fn feature_set_is_order_insensitive_but_significant() {
        let a = NativeAbiKey::v1(
            TargetAbi::WindowsMsvc,
            &[("avx2".to_string(), true), ("fma".to_string(), false)],
        );
        let reordered = NativeAbiKey::v1(
            TargetAbi::WindowsMsvc,
            &[("fma".to_string(), false), ("avx2".to_string(), true)],
        );
        assert_eq!(a, reordered);
        assert_eq!(check_compatibility(&a, Some(&reordered)), Ok(()));

        let changed = NativeAbiKey::v1(
            TargetAbi::WindowsMsvc,
            &[("avx2".to_string(), false), ("fma".to_string(), false)],
        );
        let error = check_compatibility(&a, Some(&changed)).unwrap_err();
        assert_eq!(error.code(), "E4914");
    }

    #[test]
    fn summary_is_stable() {
        let key = NativeAbiKey::v1(TargetAbi::LinuxGnu, &[("avx2".to_string(), true)]);
        assert_eq!(
            key.summary(),
            "target-abi=x86_64-unknown-linux-gnu epoch=1 data-layout=lp64 features=+avx2"
        );
    }
}
