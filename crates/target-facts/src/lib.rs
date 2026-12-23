//! Phase 33 §13 / Phase 44 §20.6 — the target facts, shared by `build.tn` and the type checker.
//!
//! The evaluator of `build.tn` is not a type checker and reads no file system
//! (§16), so the five facts it may branch on are derived here, from the
//! `--target-triple` text alone. The two v1 profiles (`x86_64-pc-windows-msvc`,
//! `x86_64-unknown-linux-gnu`) are not privileged: a triple the compiler has
//! never seen (a console, a custom OS) still yields facts, which is what makes
//! `if (target.os == "ps5")` expressible without a spec change
//! (design `c-interop-build-design.md` §6.1).
//!
//! The spelling is `target.<fact>` and the set is closed: `os`, `arch`, `abi`,
//! `pointer_bits`, `endian`. A `host.*` namespace is deliberately absent.

/// The facts `build.tn` may branch on, for one configured target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetFacts {
    /// The OS segment of the triple, lower case and without a trailing version number
    /// (`"windows"`, `"linux"`, `"macos"`; `darwin` and `macosx` both give `"macos"`, Phase 33 §13).
    pub os: String,
    /// The architecture segment (`"x86_64"`, `"aarch64"`).
    pub arch: String,
    /// The ABI/environment segment (`"msvc"`, `"gnu"`), or `""` when the
    /// triple does not carry one.
    pub abi: String,
    /// The pointer width in bits.
    pub pointer_bits: u32,
    /// `"little"` or `"big"`.
    pub endian: &'static str,
}

impl TargetFacts {
    /// The facts of a `--target-triple` value; `None`/empty means the host.
    ///
    /// Grammar (Rust's, as the triples this compiler receives are Rust's):
    /// `<arch>-<vendor>-<os>-<env>`, where vendor and env are optional. A
    /// three-segment triple is read as `<arch>-<vendor>-<os>` when the middle
    /// segment is a known vendor name, and as `<arch>-<os>-<env>` otherwise, so
    /// both `aarch64-apple-darwin` and `x86_64-linux-gnu` land where a reader
    /// expects.
    pub fn of_triple(triple: Option<&str>) -> TargetFacts {
        match triple {
            None | Some("") => TargetFacts::host(),
            Some(text) => TargetFacts::from_triple_text(text),
        }
    }

    fn from_triple_text(text: &str) -> TargetFacts {
        let segments: Vec<&str> = text.split('-').filter(|s| !s.is_empty()).collect();
        let arch = segments.first().copied().unwrap_or("").to_string();
        let (os, abi) = match segments.len() {
            0 => (String::new(), String::new()),
            1 => (String::new(), String::new()),
            2 => (segments[1].to_string(), String::new()),
            3 => {
                if is_vendor(segments[1]) {
                    (segments[2].to_string(), String::new())
                } else {
                    (segments[1].to_string(), segments[2].to_string())
                }
            }
            _ => (segments[2].to_string(), segments[3].to_string()),
        };
        let os = normalize_os(&os);
        let pointer_bits = pointer_bits_of_arch(&arch);
        let endian = endian_of_arch(&arch);
        TargetFacts {
            os,
            arch,
            abi,
            pointer_bits,
            endian,
        }
    }

    /// The host this compiler binary was built for.
    pub fn host() -> TargetFacts {
        let arch = if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else if cfg!(target_arch = "x86") {
            "i686"
        } else {
            "unknown"
        };
        let os = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "unknown"
        };
        let abi = if cfg!(target_env = "msvc") {
            "msvc"
        } else if cfg!(target_env = "musl") {
            "musl"
        } else if cfg!(target_env = "gnu") {
            "gnu"
        } else {
            ""
        };
        TargetFacts {
            os: os.to_string(),
            arch: arch.to_string(),
            abi: abi.to_string(),
            pointer_bits: pointer_bits_of_arch(arch),
            endian: endian_of_arch(arch),
        }
    }

    /// The fact named by `field`, when the name is part of the closed set.
    pub fn fact(&self, field: &str) -> Option<FactValue> {
        match field {
            "os" => Some(FactValue::Text(self.os.clone())),
            "arch" => Some(FactValue::Text(self.arch.clone())),
            "abi" => Some(FactValue::Text(self.abi.clone())),
            "pointer_bits" => Some(FactValue::Int(self.pointer_bits as i64)),
            "endian" => Some(FactValue::Text(self.endian.to_string())),
            _ => None,
        }
    }
}

/// The `target.os` spelling of an OS segment: without a trailing version number, and with
/// `darwin`/`macosx` spelled `macos` (Phase 33 §13). A segment the compiler knows with its
/// digits (`solid_asp3`) is kept as it is.
fn normalize_os(segment: &str) -> String {
    let lower = segment.to_ascii_lowercase();
    if KNOWN_OS.contains(&lower.as_str()) {
        return if lower == "darwin" {
            "macos".to_string()
        } else {
            lower
        };
    }
    let stem = lower.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    match stem {
        "darwin" | "macosx" => "macos".to_string(),
        _ => stem.to_string(),
    }
}

/// The OS values the compiler recognizes for `target.os` (design §6.5:
/// comparing a fact with a string outside this list is **W4436**, a warning, so
/// `"ps5"` and future targets keep working). A triple outside the list still
/// works: [`TargetFacts::recognizes`] also accepts the configured target's own
/// value, so `--target-triple=x86_64-unknown-haiku` with `target.os == "haiku"`
/// is silent, while `"windwos"` is reported on every target.
pub const KNOWN_OS: &[&str] = &[
    "android",
    "cuda",
    "darwin",
    "dragonfly",
    "emscripten",
    "freebsd",
    "fuchsia",
    "hermit",
    "horizon",
    "illumos",
    "ios",
    "linux",
    "macos",
    "netbsd",
    "none",
    "nto",
    "openbsd",
    "psx",
    "redox",
    "solaris",
    "solid_asp3",
    "tvos",
    "uefi",
    "unknown",
    "visionos",
    "vita",
    "vxworks",
    "wasi",
    "watchos",
    "windows",
    "xous",
];

/// The architecture values recognized for `target.arch`.
pub const KNOWN_ARCH: &[&str] = &[
    "aarch64",
    "aarch64_be",
    "amdgpu",
    "arm",
    "armeb",
    "armv4t",
    "armv5te",
    "armv6",
    "armv6k",
    "armv7",
    "armv7a",
    "armv7r",
    "armv7s",
    "avr",
    "bpfeb",
    "bpfel",
    "csky",
    "hexagon",
    "i386",
    "i486",
    "i586",
    "i686",
    "loongarch64",
    "m68k",
    "mips",
    "mips64",
    "mips64el",
    "mipsel",
    "msp430",
    "nvptx64",
    "powerpc",
    "powerpc64",
    "powerpc64le",
    "riscv32",
    "riscv64",
    "s390x",
    "sh",
    "sparc",
    "sparc64",
    "thumbv6m",
    "thumbv7a",
    "thumbv7em",
    "thumbv7m",
    "wasm32",
    "wasm64",
    "x86",
    "x86_64",
    "xtensa",
];

/// The ABI/environment values recognized for `target.abi`. The empty string is
/// a value: a triple without an environment segment carries no ABI, and
/// `target.abi == ""` is an ordinary, correct comparison.
pub const KNOWN_ABI: &[&str] = &[
    "",
    "eabi",
    "eabihf",
    "elf",
    "gnu",
    "gnu_ilp32",
    "gnueabi",
    "gnueabihf",
    "gnullvm",
    "gnusf",
    "gnux32",
    "macabi",
    "msvc",
    "musl",
    "musleabi",
    "musleabihf",
    "muslsf",
    "newlib",
    "ohos",
    "sgx",
    "simd128",
    "softfloat",
    "uclibc",
];

/// The recognized values of a text fact, for the diagnostic's note. `None` is a
/// name outside the closed fact set.
pub fn known_values(fact: &str) -> Option<&'static [&'static str]> {
    match fact {
        "os" => Some(KNOWN_OS),
        "arch" => Some(KNOWN_ARCH),
        "abi" => Some(KNOWN_ABI),
        // Closed by nature: no union with the target's value, so a value
        // outside the pair is always a misspelling.
        "pointer_bits" => Some(&["32", "64"]),
        "endian" => Some(&["little", "big"]),
        _ => None,
    }
}

impl TargetFacts {
    /// The text a fact carries, when it is a text fact.
    fn text_of(&self, fact: &str) -> Option<&str> {
        match fact {
            "os" => Some(&self.os),
            "arch" => Some(&self.arch),
            "abi" => Some(&self.abi),
            _ => None,
        }
    }

    /// Whether `value` is a value the compiler recognizes for `fact` on this
    /// target (design §6.5): the closed list, or - for the open facts `os`,
    /// `arch` and `abi` - the configured target's own value as well.
    pub fn recognizes(&self, fact: &str, value: &str) -> bool {
        match fact {
            "pointer_bits" => matches!(value, "32" | "64"),
            "endian" => matches!(value, "little" | "big"),
            "os" | "arch" | "abi" => {
                let known = known_values(fact).unwrap_or(&[]);
                known.contains(&value) || self.text_of(fact) == Some(value)
            }
            _ => true,
        }
    }

    /// Every value [`TargetFacts::recognizes`] accepts for `fact`, in the order
    /// a note lists them: the known list, then this target's own value when the
    /// list does not carry it. The empty ABI is dropped (it would read as a gap
    /// in the list).
    pub fn accepted_values(&self, fact: &str) -> Vec<String> {
        let mut values: Vec<String> = known_values(fact)
            .unwrap_or(&[])
            .iter()
            .filter(|value| !value.is_empty())
            .map(|value| value.to_string())
            .collect();
        if let Some(own) = self.text_of(fact) {
            if !own.is_empty() && !values.iter().any(|value| value == own) {
                values.push(own.to_string());
            }
        }
        values
    }
}

/// One `target.<fact>` value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactValue {
    Text(String),
    Int(i64),
}

/// Vendor segments the grammar recognizes in a three-segment triple. Anything
/// else in that position is read as the OS, which is what makes
/// `x86_64-linux-gnu` work without a table of OS names.
fn is_vendor(segment: &str) -> bool {
    matches!(
        segment,
        "unknown" | "pc" | "apple" | "none" | "uwp" | "sun" | "ibm" | "nvidia" | "fortanix"
    )
}

/// Pointer width from the architecture text: the 32-bit families are named,
/// everything else (the 64-bit families the compiler targets today) is 64.
fn pointer_bits_of_arch(arch: &str) -> u32 {
    let narrow = matches!(
        arch,
        "i386"
            | "i486"
            | "i586"
            | "i686"
            | "x86"
            | "arm"
            | "armv6"
            | "armv7"
            | "armv7a"
            | "thumbv6m"
            | "thumbv7m"
            | "thumbv7em"
            | "wasm32"
            | "riscv32"
            | "mips"
            | "mipsel"
            | "powerpc"
            | "sparc"
            | "avr"
            | "msp430"
    );
    if narrow {
        32
    } else {
        64
    }
}

/// Endianness from the architecture text: the big-endian families by name, and
/// an `el` suffix (MIPS little-endian) overrides. Everything else is little.
fn endian_of_arch(arch: &str) -> &'static str {
    if arch.contains("el") {
        return "little";
    }
    let big = matches!(
        arch,
        "powerpc" | "powerpc64" | "s390x" | "mips" | "mips64" | "sparc" | "sparc64" | "avr"
    );
    if big {
        "big"
    } else {
        "little"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(triple: &str) -> TargetFacts {
        TargetFacts::of_triple(Some(triple))
    }

    /// The four triples the increment names: the two v1 profiles, a non-x86
    /// host outside them, and one with no ABI segment.
    #[test]
    fn of_triple_reads_the_text() {
        let windows = facts("x86_64-pc-windows-msvc");
        assert_eq!(windows.os, "windows");
        assert_eq!(windows.arch, "x86_64");
        assert_eq!(windows.abi, "msvc");
        assert_eq!(windows.pointer_bits, 64);
        assert_eq!(windows.endian, "little");

        let linux = facts("x86_64-unknown-linux-gnu");
        assert_eq!(linux.os, "linux");
        assert_eq!(linux.arch, "x86_64");
        assert_eq!(linux.abi, "gnu");
        assert_eq!(facts("x86_64-unknown-linux-musl").abi, "musl");
        assert_eq!(linux.pointer_bits, 64);
        assert_eq!(linux.endian, "little");

        let darwin = facts("aarch64-apple-darwin");
        assert_eq!(darwin.os, "macos");
        assert_eq!(facts("aarch64-apple-darwin23").os, "macos");
        assert_eq!(facts("aarch64-apple-macosx14.0").os, "macos");
        assert_eq!(facts("aarch64-apple-ios17").os, "ios");
        assert_eq!(facts("armv7a-none-solid_asp3").os, "solid_asp3");
        assert_eq!(darwin.arch, "aarch64");
        assert_eq!(darwin.abi, "");
        assert_eq!(darwin.pointer_bits, 64);

        // A bare `<arch>-<os>` triple still yields the two facts it carries.
        let bare = facts("i686-windows");
        assert_eq!(bare.arch, "i686");
        assert_eq!(bare.os, "windows");
        assert_eq!(bare.abi, "");
        assert_eq!(bare.pointer_bits, 32);
    }

    /// No hidden profile table: endian and width follow the architecture text.
    #[test]
    fn endian_and_width_follow_the_arch() {
        assert_eq!(facts("s390x-ibm-linux").endian, "big");
        assert_eq!(facts("s390x-ibm-linux").pointer_bits, 64);
        assert_eq!(facts("mipsel-unknown-linux").endian, "little");
        assert_eq!(facts("mips-unknown-linux").endian, "big");
        assert_eq!(facts("powerpc-unknown-linux").pointer_bits, 32);
        assert_eq!(facts("riscv64-unknown-linux").pointer_bits, 64);
    }

    #[test]
    fn an_absent_triple_means_the_host() {
        let host = TargetFacts::of_triple(None);
        assert_eq!(host, TargetFacts::of_triple(Some("")));
        assert!(!host.arch.is_empty());
    }

    /// The recognized lists must cover the triples the phase documents, or the
    /// warning would fire on a correct `build.tn` (§6.5, owner decision
    /// 2026-11-17). This is the test that keeps the lists from ageing silently.
    #[test]
    fn the_known_lists_cover_the_documented_triples() {
        let triples = [
            "x86_64-pc-windows-msvc",
            "x86_64-unknown-linux-gnu",
            "aarch64-apple-darwin",
            "i686-windows",
            "s390x-ibm-linux",
            "mipsel-unknown-linux",
            "powerpc-unknown-linux",
            "riscv64-unknown-linux",
            "wasm32-unknown-unknown",
        ];
        for triple in triples {
            let facts = TargetFacts::of_triple(Some(triple));
            for (fact, value) in [
                ("os", facts.os.as_str()),
                ("arch", facts.arch.as_str()),
                ("abi", facts.abi.as_str()),
            ] {
                assert!(
                    known_values(fact).expect("a text fact").contains(&value),
                    "`{triple}` yields `{fact} = {value}`, which the recognized list does not                      carry; add it to target_facts.rs or the warning fires on a correct build.tn"
                );
                // The list alone accepts it, so the union rule is not what saves it.
                assert!(facts.recognizes(fact, value));
            }
        }
    }

    /// The configured target's own value is recognized even when the list does
    /// not carry it, and the closed facts take no union.
    #[test]
    fn the_targets_own_value_is_recognized_but_not_the_closed_facts() {
        let haiku = facts("x86_64-unknown-haiku");
        assert!(!KNOWN_OS.contains(&"haiku"));
        assert!(haiku.recognizes("os", "haiku"));
        assert!(haiku.recognizes("arch", "x86_64"));
        assert!(!haiku.recognizes("os", "windwos"));
        // `haiku` is the OS, so it is no architecture.
        assert!(!haiku.recognizes("arch", "haiku"));

        let linux = facts("x86_64-unknown-linux-gnu");
        assert!(!linux.recognizes("os", "haiku"));
        assert!(linux.recognizes("pointer_bits", "64"));
        assert!(!linux.recognizes("pointer_bits", "64b"));
        assert!(linux.recognizes("endian", "little"));
        assert!(!linux.recognizes("endian", "middle"));
    }

    #[test]
    fn the_fact_set_is_closed() {
        let facts = facts("x86_64-unknown-linux-gnu");
        assert_eq!(facts.fact("os"), Some(FactValue::Text("linux".into())));
        assert_eq!(facts.fact("pointer_bits"), Some(FactValue::Int(64)));
        assert_eq!(facts.fact("endian"), Some(FactValue::Text("little".into())));
        assert_eq!(facts.fact("vendor"), None);
        assert_eq!(facts.fact("host"), None);
    }
}
