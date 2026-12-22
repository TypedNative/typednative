//! Retained single-file artifacts and measured-coverage report publication.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::native_tests::{Expect, NativeTest};

pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn absolute(path: &Path) -> std::io::Result<PathBuf> {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Ok(path)
}

pub fn manifest_path(exe: &Path) -> PathBuf {
    PathBuf::from(format!("{}.tn-test.json", exe.display()))
}
pub fn map_path(exe: &Path) -> PathBuf {
    PathBuf::from(format!("{}.tn-cov-map", exe.display()))
}

pub fn invalidate(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn publish(path: &Path, text: &str) -> std::io::Result<()> {
    let staging = PathBuf::from(format!("{}.{}.pending", path.display(), std::process::id()));
    let result = fs::write(&staging, text).and_then(|()| fs::rename(&staging, path));
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

pub fn package_root(source: &Path) -> std::io::Result<PathBuf> {
    let source = absolute(source)?;
    let mut sm = span::SourceMap::new();
    let resolution = pkg::resolve(&mut sm, &source.to_string_lossy(), false);
    if resolution
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.level == diag::Level::Error)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            diag::render_human(&resolution.diagnostics, &sm),
        ));
    }
    let owner = resolution
        .graph
        .package_for_path(&source)
        .unwrap_or_else(|| resolution.graph.root());
    Ok(resolution.graph.get(owner).root.clone())
}

pub fn retain(
    exe: &Path,
    source: &Path,
    chosen: &[(usize, &NativeTest)],
    root: &Path,
) -> std::io::Result<()> {
    let source = absolute(source)?;
    let tests = chosen
        .iter()
        .map(|(index, test)| {
            let expect = match &test.expect {
                Expect::Pass => "{\"kind\":\"pass\"}".to_string(),
                Expect::Abort(message) => {
                    format!("{{\"kind\":\"abort\",\"message\":{}}}", quote(message))
                }
            };
            format!(
                "{{\"index\":{index},\"display\":{},\"line\":{},\"expect\":{expect}}}",
                quote(&test.display),
                test.line
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    publish(&manifest_path(exe), &format!("{{\"version\":1,\"executable\":{},\"source\":{},\"packageRoot\":{},\"tests\":[{tests}]}}", quote(&absolute(exe)?.to_string_lossy()), quote(&source.to_string_lossy()), quote(&root.to_string_lossy())))
}

pub fn coverage_report(
    map: &codegen_llvm::CoverageMap,
    logs: &[PathBuf],
    destination: &Path,
) -> Result<(), String> {
    let mut hits = BTreeSet::new();
    for log in logs {
        let text = fs::read_to_string(log).map_err(|e| format!("coverage log: {e}"))?;
        if !text.ends_with('\n') {
            return Err("torn coverage log".into());
        }
        let mut lines = text.lines();
        if lines.next() != Some(&format!("TN-COV1 {}", map.build_id)) {
            return Err("foreign coverage log".into());
        }
        for line in lines {
            let (build, id) = line.split_once(' ').ok_or("malformed coverage record")?;
            let id: usize = id.parse().map_err(|_| "invalid coverage point")?;
            if build != map.build_id || id >= map.points.len() {
                return Err("foreign coverage point".into());
            }
            hits.insert(id);
        }
        let stderr = fs::read_to_string(log.with_file_name("stderr.txt"))
            .map_err(|e| format!("coverage stderr: {e}"))?;
        if stderr.contains("tn-coverage: write failed") {
            return Err("runtime coverage write failed".into());
        }
    }
    let mut files: BTreeMap<&str, (&str, BTreeMap<u32, bool>)> = BTreeMap::new();
    for (id, point) in map.points.iter().enumerate() {
        let file = files
            .entry(&point.source)
            .or_insert((&point.hash, BTreeMap::new()));
        *file.1.entry(point.line).or_insert(false) |= hits.contains(&id);
    }
    let mut encoded = Vec::new();
    for (source, (hash, lines)) in files {
        let current = fs::read(source).map_err(|e| format!("coverage source: {e}"))?;
        let mut digest = span::hash::Sha256::new();
        digest.update(&current);
        if span::hash::hex(&digest.finish()) != hash {
            return Err(format!("coverage source changed: {source}"));
        }
        let lines = lines
            .into_iter()
            .map(|(line, hit)| format!("{{\"line\":{line},\"hit\":{hit}}}"))
            .collect::<Vec<_>>()
            .join(",");
        encoded.push(format!(
            "{{\"source\":{},\"hash\":{},\"lines\":[{lines}]}}",
            quote(source),
            quote(hash)
        ));
    }
    publish(
        destination,
        &format!(
            "{{\"version\":1,\"kind\":\"emitted-line\",\"buildId\":{},\"files\":[{}]}}",
            quote(&map.build_id),
            encoded.join(",")
        ),
    )
    .map_err(|e| format!("coverage report: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::scratch::Scratch;

    #[test]
    fn coverage_rejects_foreign_torn_failed_io_and_stale_source_records() {
        let scratch = Scratch::new("coverage-report-validation");
        let source = scratch.path().join("source.tn");
        fs::write(&source, "source\r\n").unwrap();
        let mut digest = span::hash::Sha256::new();
        digest.update(b"source\r\n");
        let map = codegen_llvm::CoverageMap {
            build_id: "a".repeat(64),
            points: vec![codegen_llvm::CoveragePoint {
                source: source.to_string_lossy().into_owned(),
                hash: span::hash::hex(&digest.finish()),
                line: 1,
            }],
        };
        let log = scratch.path().join("coverage.log");
        let stderr = scratch.path().join("stderr.txt");
        let report = scratch.path().join("report.json");
        fs::write(&stderr, "tn-test: start\n").unwrap();
        for text in [
            "TN-COV1 wrong\n".into(),
            format!("TN-COV1 {}\n{} 0", map.build_id, map.build_id),
            format!("TN-COV1 {}\n{} 99\n", map.build_id, map.build_id),
        ] {
            fs::write(&log, text).unwrap();
            assert!(coverage_report(&map, std::slice::from_ref(&log), &report).is_err());
            assert!(!report.exists());
        }
        fs::write(
            &log,
            format!("TN-COV1 {}\n{} 0\n", map.build_id, map.build_id),
        )
        .unwrap();
        fs::write(&stderr, "tn-coverage: write failed\n").unwrap();
        assert!(coverage_report(&map, std::slice::from_ref(&log), &report).is_err());
        fs::write(&stderr, "tn-test: start\n").unwrap();
        fs::write(&source, "changed\n").unwrap();
        assert!(coverage_report(&map, std::slice::from_ref(&log), &report).is_err());
        assert!(!report.exists());
        fs::write(&source, "source\r\n").unwrap();
        coverage_report(&map, &[log], &report).unwrap();
        assert!(fs::read_to_string(report)
            .unwrap()
            .contains("\"line\":1,\"hit\":true"));
    }

    #[test]
    fn json_quoting_preserves_unicode_and_escapes_paths_and_control_characters() {
        assert_eq!(quote("a\\b\"\n\t\u{1}é"), "\"a\\\\b\\\"\\n\\t\\u0001é\"");
    }
}
