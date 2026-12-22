//! Semantic versions and version requirements.
//!
//! A [`Version`] is `MAJOR.MINOR.PATCH` with optional `-prerelease` and
//! `+build`; precedence follows semver and ignores build metadata. A
//! [`VersionRequirement`] is a comma-separated list of comparators (`>`, `<`,
//! `>=`, `<=`, `=`, `==`, `^`, `~`); a bare version means `=`.

use std::fmt;

/// A semantic version (`MAJOR.MINOR.PATCH`, optional `-prerelease` and
/// `+build`). Precedence follows semver; build metadata is ignored there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
    pub build: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Result<Version, String> {
        let text = text.trim();
        let (without_build, build) = match text.split_once('+') {
            Some((core, build)) => (core, Some(build)),
            None => (text, None),
        };
        let (core, pre) = match without_build.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (without_build, None),
        };

        let mut parts = core.split('.');
        let major = parse_component(parts.next(), text)?;
        let minor = parse_component(parts.next(), text)?;
        let patch = parse_component(parts.next(), text)?;
        if parts.next().is_some() {
            return Err(format!("`{text}` has more than three version components"));
        }

        if let Some(pre) = pre {
            validate_prerelease(pre).map_err(|reason| format!("`{text}`: {reason}"))?;
        }
        if let Some(build) = build {
            validate_identifiers(build).map_err(|reason| format!("`{text}`: {reason}"))?;
        }

        Ok(Version {
            major,
            minor,
            patch,
            pre: pre.map(str::to_string),
            build: build.map(str::to_string),
        })
    }

    /// Semver precedence, ignoring build metadata.
    pub fn precedence(&self, other: &Version) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| compare_prerelease(self.pre.as_deref(), other.pre.as_deref()))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        if let Some(build) = &self.build {
            write!(f, "+{build}")?;
        }
        Ok(())
    }
}

fn parse_component(part: Option<&str>, text: &str) -> Result<u64, String> {
    let Some(part) = part.filter(|part| !part.is_empty()) else {
        return Err(format!("`{text}` is missing a version component"));
    };
    if !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("`{text}` has a non-numeric version component"));
    }
    if part.len() > 1 && part.starts_with('0') {
        return Err(format!(
            "`{text}` has a leading zero in a version component"
        ));
    }
    part.parse::<u64>()
        .map_err(|_| format!("`{text}` version component is too large"))
}

fn validate_prerelease(text: &str) -> Result<(), String> {
    validate_identifiers(text)?;
    if text
        .split('.')
        .any(|id| id.len() > 1 && id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("numeric prerelease identifiers may not have leading zeros".to_string());
    }
    Ok(())
}

fn validate_identifiers(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Err("empty version suffix".to_string());
    }
    let valid = text.split('.').all(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    });
    if valid {
        Ok(())
    } else {
        Err("version suffixes take dot-separated alphanumeric identifiers".to_string())
    }
}

fn compare_prerelease(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let mut a = a.split('.');
            let mut b = b.split('.');
            loop {
                match (a.next(), b.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(x), Some(y)) => {
                        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => x.cmp(y),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

/// A version requirement such as `>=1.2.0, <2.0.0` (design §81). Comparators
/// are `>` `<` `>=` `<=` `=` `==` `^` `~`; a bare version means `=`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionRequirement {
    comparators: Vec<Comparator>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CompareOp {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
    Caret,
    Tilde,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Comparator {
    op: CompareOp,
    version: Version,
}

impl VersionRequirement {
    pub fn parse(text: &str) -> Result<VersionRequirement, String> {
        let mut comparators = Vec::new();
        for part in text.split(',') {
            let part = part.trim();
            if part.is_empty() {
                return Err(format!("`{text}` has an empty comparator"));
            }
            let (op, rest) = split_comparator(part);
            let version = Version::parse(rest)?;
            comparators.push(Comparator { op, version });
        }
        if comparators.is_empty() {
            return Err("empty version requirement".to_string());
        }
        Ok(VersionRequirement { comparators })
    }

    pub fn matches(&self, version: &Version) -> bool {
        self.comparators
            .iter()
            .all(|comparator| comparator.matches(version))
    }
}

impl fmt::Display for VersionRequirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, comparator) in self.comparators.iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            let op = match comparator.op {
                CompareOp::Eq => "=",
                CompareOp::Gt => ">",
                CompareOp::Ge => ">=",
                CompareOp::Lt => "<",
                CompareOp::Le => "<=",
                CompareOp::Caret => "^",
                CompareOp::Tilde => "~",
            };
            write!(f, "{op}{}", comparator.version)?;
        }
        Ok(())
    }
}

fn split_comparator(part: &str) -> (CompareOp, &str) {
    for (prefix, op) in [
        (">=", CompareOp::Ge),
        ("<=", CompareOp::Le),
        (">", CompareOp::Gt),
        ("<", CompareOp::Lt),
        ("==", CompareOp::Eq),
        ("=", CompareOp::Eq),
        ("^", CompareOp::Caret),
        ("~", CompareOp::Tilde),
    ] {
        if let Some(rest) = part.strip_prefix(prefix) {
            return (op, rest.trim());
        }
    }
    (CompareOp::Eq, part)
}

impl Comparator {
    fn matches(&self, version: &Version) -> bool {
        use std::cmp::Ordering;
        let ord = version.precedence(&self.version);
        match self.op {
            CompareOp::Eq => ord == Ordering::Equal,
            CompareOp::Gt => ord == Ordering::Greater,
            CompareOp::Ge => ord != Ordering::Less,
            CompareOp::Lt => ord == Ordering::Less,
            CompareOp::Le => ord != Ordering::Greater,
            CompareOp::Caret => {
                ord != Ordering::Less
                    && version.precedence(&caret_upper(&self.version)) == Ordering::Less
            }
            CompareOp::Tilde => {
                ord != Ordering::Less
                    && version.precedence(&tilde_upper(&self.version)) == Ordering::Less
            }
        }
    }
}

fn caret_upper(version: &Version) -> Version {
    if version.major > 0 {
        Version {
            major: version.major.saturating_add(1),
            ..Version::default()
        }
    } else if version.minor > 0 {
        Version {
            minor: version.minor.saturating_add(1),
            ..Version::default()
        }
    } else {
        Version {
            patch: version.patch.saturating_add(1),
            ..Version::default()
        }
    }
}

fn tilde_upper(version: &Version) -> Version {
    Version {
        major: version.major,
        minor: version.minor.saturating_add(1),
        ..Version::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_requirements_match() {
        let range = VersionRequirement::parse(">=1.2.0, <2.0.0").unwrap();
        assert!(range.matches(&Version::parse("1.4.0").unwrap()));
        assert!(!range.matches(&Version::parse("2.0.0").unwrap()));

        let caret = VersionRequirement::parse("^1.2.3").unwrap();
        assert!(caret.matches(&Version::parse("1.9.0").unwrap()));
        assert!(!caret.matches(&Version::parse("2.0.0").unwrap()));

        let zero_caret = VersionRequirement::parse("^0.2.3").unwrap();
        assert!(zero_caret.matches(&Version::parse("0.2.9").unwrap()));
        assert!(!zero_caret.matches(&Version::parse("0.3.0").unwrap()));

        let tilde = VersionRequirement::parse("~1.2.3").unwrap();
        assert!(tilde.matches(&Version::parse("1.2.9").unwrap()));
        assert!(!tilde.matches(&Version::parse("1.3.0").unwrap()));

        let exact = VersionRequirement::parse("=1.0.0").unwrap();
        assert!(exact.matches(&Version::parse("1.0.0").unwrap()));
        assert!(!exact.matches(&Version::parse("1.0.1").unwrap()));
    }

    #[test]
    fn version_precedence_ignores_build_metadata() {
        use std::cmp::Ordering;
        let v = |text: &str| Version::parse(text).unwrap();
        assert_eq!(v("1.0.0").precedence(&v("1.0.0-rc.1")), Ordering::Greater);
        assert_eq!(
            v("1.0.0-rc.2").precedence(&v("1.0.0-rc.1")),
            Ordering::Greater
        );
        assert_eq!(
            v("1.0.0-alpha").precedence(&v("1.0.0-alpha.1")),
            Ordering::Less
        );
        assert_eq!(v("1.0.0+a").precedence(&v("1.0.0+b")), Ordering::Equal);
    }
}
