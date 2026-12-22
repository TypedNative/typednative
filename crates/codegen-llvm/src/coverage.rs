//! Opt-in executable-line locations, independent of DI metadata.
use span::{SourceMap, Span};
use std::collections::BTreeMap;
use std::fmt::Write;

const PLACEHOLDER: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Clone, Debug)]
pub struct CoveragePoint {
    pub source: String,
    pub hash: String,
    pub line: u32,
}
#[derive(Clone, Debug, Default)]
pub struct CoverageMap {
    pub build_id: String,
    pub points: Vec<CoveragePoint>,
}

/// Immutable user bytes captured before native-test harness transformation.
#[derive(Clone, Debug)]
pub struct CoverageOrigin {
    pub source: String,
    pub hash: String,
    pub bytes: usize,
}
impl CoverageOrigin {
    pub fn from_text(source: String, text: &str) -> Self {
        let mut hash = span::hash::Sha256::new();
        hash.update(text.as_bytes());
        Self {
            source,
            hash: span::hash::hex(&hash.finish()),
            bytes: text.len(),
        }
    }
}

impl CoverageMap {
    pub fn encode(&self) -> String {
        let mut text = format!("TN-COV-MAP1 {}\n", self.build_id);
        for point in &self.points {
            let encoded = point
                .source
                .bytes()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            let _ = writeln!(text, "{}\t{}\t{}", point.line, point.hash, encoded);
        }
        text
    }
    pub fn decode(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        let build_id = lines
            .next()
            .and_then(|line| line.strip_prefix("TN-COV-MAP1 "))
            .ok_or("invalid coverage map")?;
        if !digest(build_id) {
            return Err("invalid coverage build identity".into());
        }
        let mut points = Vec::new();
        for line in lines {
            let fields: Vec<_> = line.split('\t').collect();
            if fields.len() != 3
                || !digest(fields[1])
                || fields[2].len() % 2 != 0
                || !fields[2].bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err("invalid coverage map point".into());
            }
            let bytes = (0..fields[2].len())
                .step_by(2)
                .map(|index| {
                    u8::from_str_radix(&fields[2][index..index + 2], 16)
                        .map_err(|_| "invalid source encoding")
                })
                .collect::<Result<Vec<_>, _>>()?;
            let source = String::from_utf8(bytes).map_err(|_| "invalid source path")?;
            let line: u32 = fields[0].parse().map_err(|_| "invalid source line")?;
            if line == 0 || !std::path::Path::new(&source).is_absolute() {
                return Err("invalid source location".into());
            }
            points.push(CoveragePoint {
                source,
                hash: fields[1].into(),
                line,
            });
        }
        Ok(Self {
            build_id: build_id.into(),
            points,
        })
    }
}
fn digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Default)]
pub(crate) struct Coverage {
    pub points: Vec<CoveragePoint>,
    indices: BTreeMap<(String, u32), usize>,
    sources: BTreeMap<String, Option<(String, usize)>>,
    origin: Option<CoverageOrigin>,
}
impl Coverage {
    pub fn new(origin: Option<&CoverageOrigin>) -> Self {
        Self {
            origin: origin.cloned(),
            ..Self::default()
        }
    }
    pub fn location(&mut self, span: Span, sm: &SourceMap) -> Option<usize> {
        if span.is_empty() {
            return None;
        }
        let file = sm.try_file(span.src)?;
        let source = file.name().to_string();
        let origin = self.origin.as_ref();
        let identity = self
            .sources
            .entry(source.clone())
            .or_insert_with(|| {
                let path = std::path::Path::new(&source);
                if !path.is_absolute() || source.starts_with('<') {
                    return None;
                }
                if let Some(origin) = origin.filter(|origin| origin.source == source) {
                    return Some((origin.hash.clone(), origin.bytes));
                }
                let bytes = file.text().as_bytes();
                let mut hash = span::hash::Sha256::new();
                hash.update(bytes);
                Some((span::hash::hex(&hash.finish()), bytes.len()))
            })
            .as_ref()?;
        // Native harness code is appended beyond the original source bytes.
        if span.lo.to_usize() >= identity.1 {
            return None;
        }
        let line = sm.lookup(span.src, span.lo).line;
        let key = (source.clone(), line);
        if let Some(id) = self.indices.get(&key) {
            return Some(*id);
        }
        let id = self.points.len();
        self.points.push(CoveragePoint {
            source,
            hash: identity.0.clone(),
            line,
        });
        self.indices.insert(key, id);
        Some(id)
    }

    pub fn finish(self, ir: &mut String, runtime: &str, sm: &SourceMap) -> CoverageMap {
        *ir = strip_restrictions(ir);
        ir.push_str(&format!("\ndeclare void @tn_coverage_hit(ptr, i64)\n@tn_coverage_build_id = private constant [65 x i8] c\"{PLACEHOLDER}\\00\"\n"));
        let mut hash = span::hash::Sha256::new();
        hash.update(b"tn-coverage-v1\0");
        hash.update(ir.as_bytes());
        hash.update(runtime.as_bytes());
        for source in sm.files() {
            hash.update(source.name().as_bytes());
            hash.update(source.text().as_bytes());
        }
        for point in &self.points {
            hash.update(point.source.as_bytes());
            hash.update(point.hash.as_bytes());
            hash.update(&point.line.to_le_bytes());
        }
        let build_id = span::hash::hex(&hash.finish());
        *ir = ir.replace(
            &format!("c\"{PLACEHOLDER}\\00\""),
            &format!("c\"{build_id}\\00\""),
        );
        CoverageMap {
            build_id,
            points: self.points,
        }
    }
}

/// Logger I/O and locking invalidate inferred function/call memory contracts.
fn strip_restrictions(ir: &str) -> String {
    let mut out = String::new();
    let bytes = ir.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push_str(&ir[start..i]);
        } else if bytes[i].is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &ir[start..i];
            let symbol = start > 0 && matches!(bytes[start - 1], b'@' | b'%');
            if !symbol && word == "memory" && bytes.get(i) == Some(&b'(') {
                let mut depth = 0;
                loop {
                    match bytes[i] {
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 || i == bytes.len() {
                        break;
                    }
                }
            } else if symbol
                || !matches!(
                    word,
                    "readonly"
                        | "readnone"
                        | "nosync"
                        | "speculatable"
                        | "argmemonly"
                        | "inaccessiblememonly"
                        | "inaccessiblemem_or_argmemonly"
                        | "nofree"
                        | "willreturn"
                )
            {
                out.push_str(word);
            }
        } else {
            let c = ir[i..].chars().next().expect("in-bounds UTF-8");
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn loaded_source_identity_does_not_follow_a_later_disk_edit() {
        let scratch = test_support::scratch::Scratch::new("coverage-origin-race");
        let path = scratch.path().join("source.tn");
        let parsed = "function f(): void { print(1); }\n";
        std::fs::write(&path, parsed).unwrap();
        let mut sm = span::SourceMap::new();
        let src = sm.add(
            path.to_string_lossy().into_owned(),
            std::fs::read_to_string(&path).unwrap(),
        );
        std::fs::write(&path, "function f(): void { print(2); }\n").unwrap();
        let mut coverage = super::Coverage::default();
        coverage
            .location(
                span::Span::new(src, span::BytePos(21), span::BytePos(29)),
                &sm,
            )
            .unwrap();
        let mut expected = span::hash::Sha256::new();
        expected.update(parsed.as_bytes());
        assert_eq!(coverage.points[0].hash, span::hash::hex(&expected.finish()));
    }

    #[test]
    fn native_harness_uses_immutable_original_identity_and_byte_boundary() {
        let scratch = test_support::scratch::Scratch::new("coverage-harness-origin");
        let path = scratch
            .path()
            .join("source.tn")
            .to_string_lossy()
            .into_owned();
        let original = "@test function f(): void { println(1); }\n";
        let origin = super::CoverageOrigin::from_text(path.clone(), original);
        let mut sm = span::SourceMap::new();
        let transformed = format!("{original}function generated(): void {{ println(2); }}\n");
        let src = sm.add(path, transformed);
        let mut coverage = super::Coverage::new(Some(&origin));
        coverage
            .location(
                span::Span::new(src, span::BytePos(26), span::BytePos(36)),
                &sm,
            )
            .unwrap();
        assert_eq!(coverage.points[0].hash, origin.hash);
        assert!(coverage
            .location(
                span::Span::new(
                    src,
                    span::BytePos(original.len() as u32 + 29),
                    span::BytePos(original.len() as u32 + 36)
                ),
                &sm
            )
            .is_none());
    }

    #[test]
    fn strips_incompatible_attributes_without_changing_quoted_symbols() {
        let ir = "define void @readonly() nosync readonly memory(argmem: read) {\n call void @\"readnone\"() speculatable\n}\n";
        let out = super::strip_restrictions(ir);
        assert!(out.contains("@readonly()"));
        assert!(out.contains("@\"readnone\"()"));
        assert!(!out.contains("nosync"));
        assert!(!out.contains("memory("));
        assert!(!out.contains("speculatable"));
    }
}
