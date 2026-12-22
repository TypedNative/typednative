//! Phase 53 I4a: the canonical signature text, the fingerprint and the manifest
//! of a public library (sections 2.16 and 2.17).
//!
//! The text is built from the checked tables only: it holds no `DefId`, path,
//! package instance or build directory, so a producer and a consumer built
//! independently compute the same fingerprint. The backend embeds the very text
//! produced here as the descriptor body, and `tn abi` prints it, so the three
//! can never disagree about identity.

use std::collections::BTreeMap;

use resolve::DefId;

use crate::cx::TyCtx;
use crate::kind::{FnSig, FunctionAbi, TyId, TyKind};
use crate::public_abi::PublicIdentity;
use crate::tables::TypeTables;

/// Version of the descriptor layout and of the canonical text grammar.
pub const DESCRIPTOR_VERSION: u32 = 1;
/// The one data symbol a public library exports (section 2.16 item 1).
pub const DESCRIPTOR_SYMBOL: &str = "tn_public_descriptor_v1";
/// First line of a `.tnabi` file (section 2.17 item 2).
pub const MANIFEST_HEADER: &str = "abi-manifest 1";
/// Magic of the binary descriptor: the bytes `TNPD`.
pub const DESCRIPTOR_MAGIC: u32 = 0x4450_4E54;

/// A public function recorded by the checker.
#[derive(Clone, Debug)]
pub struct PublicMember {
    pub identity: PublicIdentity,
    pub name: String,
}

/// The manifest of one public library.
#[derive(Clone, Debug)]
pub struct Manifest {
    pub family: String,
    pub major: u64,
    /// `<arch> <endianness> <pointer bits>`.
    pub target: String,
    /// The canonical signature text: type definitions then functions, one per
    /// line, in a fixed order.
    pub text: String,
    pub fingerprint: u64,
}

/// Why a compilation has no single manifest.
#[derive(Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// No public function.
    Empty,
    /// More than one (family, major) in one library.
    Mixed(Vec<(String, u64)>),
}

/// FNV-1a, 64 bits, over the bytes of the canonical text (descriptor version 1).
pub fn fingerprint(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// `<arch> little <bits>` for a target triple (`None` is the host default).
pub fn target_text(triple: Option<&str>) -> String {
    let arch = triple
        .and_then(|t| t.split('-').next())
        .unwrap_or("x86_64")
        .to_ascii_lowercase();
    let arch = match arch.as_str() {
        "amd64" => "x86_64".to_string(),
        "arm64" => "aarch64".to_string(),
        _ => arch,
    };
    let bits = crate::check::pointer_bits_of_triple(triple);
    format!("{arch} little {bits}")
}

fn access_word(access: Option<ast::Access>) -> &'static str {
    match access {
        Some(ast::Access::Write) => "write",
        Some(ast::Access::Move) => "move",
        _ => "read",
    }
}

struct Renderer<'a> {
    cx: &'a TyCtx,
    tables: &'a TypeTables,
    name_of: &'a dyn Fn(DefId) -> String,
    /// Type definitions reached so far, by name.
    defs: BTreeMap<String, String>,
}

impl Renderer<'_> {
    fn sig(&mut self, sig: &FnSig, skip: usize) -> String {
        let mut parts = Vec::new();
        for (index, param) in sig.params.iter().enumerate().skip(skip) {
            let access = sig.param_access.get(index).copied();
            let ty = self.ty(*param);
            parts.push(format!("{} {ty}", access_word(access)));
        }
        let ret = self.ty(sig.ret);
        format!("({}) -> {ret}", parts.join(", "))
    }

    fn ty(&mut self, ty: TyId) -> String {
        let ty = self.cx.resolve(ty);
        match self.cx.kind(ty).clone() {
            TyKind::Unit | TyKind::Never => "unit".to_string(),
            TyKind::Slice(elem) => format!("Slice<{}>", self.ty(elem)),
            TyKind::Optional(inner) => format!("{}?", self.ty(inner)),
            TyKind::Result(ok, err) => format!("Result<{}, {}>", self.ty(ok), self.ty(err)),
            TyKind::Func(sig) if sig.abi == FunctionAbi::Public => {
                format!("extern(public) function{}", self.sig(&sig, 0))
            }
            TyKind::Struct(def, _) => {
                let name = (self.name_of)(def);
                if !self.defs.contains_key(&name) {
                    // Reserve the name first so a self-reference terminates.
                    self.defs.insert(name.clone(), String::new());
                    let fields = self
                        .tables
                        .struct_fields
                        .get(&def)
                        .cloned()
                        .unwrap_or_default();
                    let body: Vec<String> = fields
                        .iter()
                        .map(|(field, _, fty)| format!("{}: {}", field, self.ty(*fty)))
                        .collect();
                    self.defs.insert(
                        name.clone(),
                        format!("record {name} {{ {} }}", body.join(", ")),
                    );
                }
                name
            }
            TyKind::Enum(def, _) => {
                let name = (self.name_of)(def);
                if !self.defs.contains_key(&name) {
                    let repr = self
                        .tables
                        .enum_repr
                        .get(&def)
                        .map(|r| self.cx.display(*r))
                        .unwrap_or_else(|| "i32".to_string());
                    let variants = self
                        .tables
                        .enum_variants
                        .get(&def)
                        .cloned()
                        .unwrap_or_default();
                    let body: Vec<String> = variants
                        .iter()
                        .enumerate()
                        .map(|(k, v)| {
                            let value = self
                                .tables
                                .variant_discriminants
                                .get(v)
                                .copied()
                                .unwrap_or(k as i64);
                            format!("{} = {value}", (self.name_of)(*v))
                        })
                        .collect();
                    self.defs.insert(
                        name.clone(),
                        format!("enum {name}: {repr} {{ {} }}", body.join(", ")),
                    );
                }
                name
            }
            TyKind::Interface(def, _) => {
                let name = (self.name_of)(def);
                if !self.defs.contains_key(&name) {
                    self.defs.insert(name.clone(), String::new());
                    let methods = self
                        .tables
                        .interfaces
                        .get(&def)
                        .map(|i| i.methods.clone())
                        .unwrap_or_default();
                    let mut parts = Vec::new();
                    for m in &methods {
                        let rest = self.sig(&m.sig, 1);
                        let recv = access_word(m.recv_access);
                        let rest = rest.replacen('(', &format!("({recv} self, "), 1);
                        let rest = rest.replacen(", )", ")", 1);
                        parts.push(format!("{}{rest}", m.name));
                    }
                    self.defs.insert(
                        name.clone(),
                        format!("interface {name} {{ {} }}", parts.join("; ")),
                    );
                }
                name
            }
            _ => self.cx.display(ty),
        }
    }
}

/// The canonical lines a host needs from a library to call `member` through the public
/// function type `func` (section 2.26): the definitions of the types the signature
/// reaches, in the sorted order of the library text, then the `fn` line. `None` when
/// `func` is not a public function type.
pub fn required_text(
    cx: &TyCtx,
    tables: &TypeTables,
    name_of: &dyn Fn(DefId) -> String,
    func: TyId,
    member: &str,
) -> Option<String> {
    let func = cx.resolve(func);
    let TyKind::Func(sig) = cx.kind(func).clone() else {
        return None;
    };
    if sig.abi != FunctionAbi::Public {
        return None;
    }
    let mut renderer = Renderer {
        cx,
        tables,
        name_of,
        defs: BTreeMap::new(),
    };
    let rendered = renderer.sig(&sig, 0);
    let mut text = String::new();
    for definition in renderer.defs.values() {
        text.push_str(definition);
        text.push('\n');
    }
    text.push_str(&format!("fn {member}{rendered}\n"));
    Some(text)
}

/// Builds the manifest of every public member recorded in `tables`.
///
/// `name_of` spells a declaration by its simple source name.
pub fn build_manifest(
    cx: &TyCtx,
    tables: &TypeTables,
    name_of: &dyn Fn(DefId) -> String,
    triple: Option<&str>,
) -> Result<Manifest, ManifestError> {
    let mut identities: Vec<(String, u64)> = tables
        .public_members
        .values()
        .map(|m| (m.identity.family.clone(), m.identity.major))
        .collect();
    identities.sort();
    identities.dedup();
    let (family, major) = match identities.as_slice() {
        [] => return Err(ManifestError::Empty),
        [one] => one.clone(),
        _ => return Err(ManifestError::Mixed(identities)),
    };
    let mut renderer = Renderer {
        cx,
        tables,
        name_of,
        defs: BTreeMap::new(),
    };
    let mut functions: Vec<String> = Vec::new();
    for (def, member) in &tables.public_members {
        let Some(sig) = tables.fn_sigs.get(def) else {
            continue;
        };
        let rendered = renderer.sig(sig, 0);
        functions.push(format!("fn {}{rendered}", member.name));
    }
    functions.sort();
    let mut text = String::new();
    for definition in renderer.defs.values() {
        text.push_str(definition);
        text.push('\n');
    }
    for line in &functions {
        text.push_str(line);
        text.push('\n');
    }
    let fingerprint = fingerprint(&text);
    Ok(Manifest {
        family,
        major,
        target: target_text(triple),
        text,
        fingerprint,
    })
}

impl Manifest {
    /// The `.tnabi` text (section 2.17 item 2).
    pub fn render(&self) -> String {
        format!(
            "{MANIFEST_HEADER}\ndescriptor {DESCRIPTOR_VERSION}\nfamily {}\nmajor {}\ntarget {}\nfingerprint {:016x}\n---\n{}",
            self.family, self.major, self.target, self.fingerprint, self.text
        )
    }

    /// The binary descriptor the backend embeds (section 2.16 item 1): a fixed
    /// little-endian header followed by the family and the canonical text.
    ///
    /// ```text
    /// 0   u32 magic "TNPD"        4   u32 descriptor version
    /// 8   u32 total size          12  u32 member count
    /// 16  u64 major               24  u64 fingerprint
    /// 32  u32 pointer bits        36  u32 family length
    /// 40  u32 target length       44  u32 text length
    /// 48  family, target, text (UTF-8, no terminators)
    /// ```
    pub fn descriptor_bytes(&self) -> Vec<u8> {
        let members = self.text.lines().filter(|l| l.starts_with("fn ")).count() as u32;
        let bits: u32 = self
            .target
            .rsplit(' ')
            .next()
            .and_then(|b| b.parse().ok())
            .unwrap_or(64);
        let body_len = self.family.len() + self.target.len() + self.text.len();
        let total = 48 + body_len as u32;
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(&DESCRIPTOR_MAGIC.to_le_bytes());
        out.extend_from_slice(&DESCRIPTOR_VERSION.to_le_bytes());
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&members.to_le_bytes());
        out.extend_from_slice(&self.major.to_le_bytes());
        out.extend_from_slice(&self.fingerprint.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(&(self.family.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.target.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.text.len() as u32).to_le_bytes());
        out.extend_from_slice(self.family.as_bytes());
        out.extend_from_slice(self.target.as_bytes());
        out.extend_from_slice(self.text.as_bytes());
        out
    }
}

/// The verdict of `tn abi diff` (section 2.17 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Identical,
    MajorChanged,
    Breaking,
}

/// A parsed `.tnabi` file.
#[derive(Clone, Debug)]
pub struct ParsedManifest {
    pub family: String,
    pub major: u64,
    pub target: String,
    pub fingerprint: u64,
    pub text: String,
}

/// Parses a `.tnabi` file; `None` when it is malformed.
pub fn parse_manifest(source: &str) -> Option<ParsedManifest> {
    let mut lines = source.lines();
    if lines.next()? != MANIFEST_HEADER {
        return None;
    }
    let mut family = None;
    let mut major = None;
    let mut target = None;
    let mut fp = None;
    let mut version = None;
    for line in lines.by_ref() {
        if line == "---" {
            break;
        }
        let (key, value) = line.split_once(' ')?;
        match key {
            "descriptor" => version = value.parse::<u32>().ok(),
            "family" => family = Some(value.to_string()),
            "major" => major = value.parse::<u64>().ok(),
            "target" => target = Some(value.to_string()),
            "fingerprint" => fp = u64::from_str_radix(value, 16).ok(),
            _ => return None,
        }
    }
    let _ = version?;
    let mut text = String::new();
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    let parsed = ParsedManifest {
        family: family?,
        major: major?,
        target: target?,
        fingerprint: fp?,
        text,
    };
    // A manifest whose fingerprint does not match its text is corrupt.
    (fingerprint(&parsed.text) == parsed.fingerprint).then_some(parsed)
}

/// Classifies two manifests (section 2.17 item 3). `None` when the families or
/// the targets differ, which is not comparable.
pub fn diff(old: &ParsedManifest, new: &ParsedManifest) -> Option<(Verdict, Vec<String>)> {
    if old.family != new.family || old.target != new.target {
        return None;
    }
    if old.text == new.text && old.major == new.major {
        return Some((Verdict::Identical, Vec::new()));
    }
    if old.major != new.major {
        return Some((Verdict::MajorChanged, Vec::new()));
    }
    let old_lines: std::collections::BTreeSet<&str> = old.text.lines().collect();
    let new_lines: std::collections::BTreeSet<&str> = new.text.lines().collect();
    let mut reasons = Vec::new();
    for line in old_lines.difference(&new_lines) {
        reasons.push(format!("- {line}"));
    }
    for line in new_lines.difference(&old_lines) {
        reasons.push(format!("+ {line}"));
    }
    Some((Verdict::Breaking, reasons))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fingerprint_is_fnv1a_64() {
        assert_eq!(fingerprint(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fingerprint("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn a_manifest_round_trips_and_a_tampered_one_is_rejected() {
        let text = "fn add(read i32, read i32) -> i32\n".to_string();
        let m = Manifest {
            family: "demo.math".into(),
            major: 1,
            target: "x86_64 little 64".into(),
            fingerprint: fingerprint(&text),
            text,
        };
        let rendered = m.render();
        let parsed = parse_manifest(&rendered).expect("parses");
        assert_eq!(parsed.fingerprint, m.fingerprint);
        assert!(parse_manifest(&rendered.replace("i32, read", "i64, read")).is_none());
        let bytes = m.descriptor_bytes();
        assert_eq!(&bytes[0..4], b"TNPD");
        assert_eq!(
            u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
            bytes.len()
        );
    }

    #[test]
    fn diff_classifies_identical_major_and_breaking() {
        let mk = |major: u64, text: &str| ParsedManifest {
            family: "f".into(),
            major,
            target: "t".into(),
            fingerprint: 0,
            text: text.to_string(),
        };
        let a = mk(1, "fn a() -> i32\n");
        assert_eq!(diff(&a, &a).unwrap().0, Verdict::Identical);
        assert_eq!(
            diff(&a, &mk(2, "fn b() -> i32\n")).unwrap().0,
            Verdict::MajorChanged
        );
        let (verdict, reasons) = diff(&a, &mk(1, "fn b() -> i32\n")).unwrap();
        assert_eq!(verdict, Verdict::Breaking);
        assert_eq!(reasons, vec!["- fn a() -> i32", "+ fn b() -> i32"]);
    }
}
