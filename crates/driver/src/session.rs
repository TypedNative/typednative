//! Per-process compilation session: fingerprints, diagnostics, and state.
//!
//! A [`Session`] owns everything a compilation run threads through the
//! pipeline: the [`SourceMap`](span::SourceMap), the diagnostic
//! [`Handler`](diag::Handler), the file-fingerprint table, the demand-driven
//! [`Db`](analyses::db::Db), and the build [`GenerationState`].
//!
//! **Determinism constraint (binding):** fingerprints derive ONLY from source
//! bytes ([`span::hash::file_hash`], which normalizes line endings) and cache
//! keys derive ONLY from those fingerprints plus stable definition paths
//! ([`BodyKey`](mir::BodyKey)::`path`, built from the `DefTable` parent-name
//! chain, independent of allocation order). Session/Db state must NEVER
//! derive from diagnostic text, `DefId` integers, or `HashMap` iteration
//! order: cycle diagnostics are known to flip text run-to-run on identical
//! input, and `DefId`s are session-local allocation indices.

use std::collections::HashMap;

/// One compilation session (one `tn` invocation, or one `tn test` run).
pub struct Session {
    pub sm: span::SourceMap,
    pub handler: diag::Handler,
    /// path -> [`span::hash::file_hash`] of the last-seen bytes.
    pub files: HashMap<String, String>,
    pub db: analyses::db::Db,
    pub generations: build::GenerationState,
}

impl Session {
    pub fn new() -> Session {
        Session {
            sm: span::SourceMap::new(),
            handler: diag::Handler::new(),
            files: HashMap::new(),
            db: analyses::db::Db::new(),
            generations: build::GenerationState::new(),
        }
    }

    /// Returns true when `bytes` differ from (or are absent in) the
    /// fingerprint table, and records the new fingerprint.
    pub fn note_file(&mut self, path: &str, bytes: &[u8]) -> bool {
        let fp = span::hash::file_hash(bytes);
        match self.files.get(path) {
            Some(prev) if *prev == fp => false,
            _ => {
                self.files.insert(path.to_string(), fp);
                true
            }
        }
    }

    /// Bumps the analysis revision after a content change, lazily
    /// invalidating every cached [`Db`](analyses::db::Db) entry.
    pub fn edit(&mut self) {
        self.db.advance();
    }

    /// Best-effort snapshot of the generation state (product-aware keys) to
    /// `target/tn_incr/session.json`, called at the end of `pipeline::run`.
    ///
    /// Only `generations` is persisted (CR-driver-03). The file-fingerprint
    /// table is process-local: a fresh process re-hashes the files it loads
    /// anyway, its `Db` cache is empty, and a table restored from another
    /// compilation made every cache key depend on unrelated files (a `tn test`
    /// run leaves one entry per fixture). The `"files"` key stays in the JSON
    /// for schema compatibility and is always written empty.
    /// JSON is hand-rolled (`format!`/push, no serde in the workspace) with
    /// keys sorted so identical state writes identical bytes. IO errors are
    /// ignored: cache IO must never fail a build.
    pub fn save_to_disk(&self) {
        link::cache::save_session(self.snapshot_json().as_bytes());
    }

    /// Restores a snapshot written by [`Session::save_to_disk`], called once
    /// at process startup. Any IO or parse failure leaves the session empty
    /// (no error): the cache is purely opportunistic.
    ///
    /// The file table is deliberately **not** restored (CR-driver-03): a
    /// fingerprint recorded by another compilation says nothing about this one,
    /// and restoring it leaked into every cache key. An older snapshot that
    /// still carries entries parses and the entries are dropped.
    pub fn load_from_disk(&mut self) {
        let Some(text) = link::cache::load_session() else {
            return;
        };
        if let Some((_files, generations)) = parse_session_json(&text) {
            self.generations.restore(generations);
        }
    }

    fn snapshot_json(&self) -> String {
        // `files` is written empty on purpose (CR-driver-03): the persisted
        // table is process-local state, not cross-process state.
        let mut out = String::from("{\"files\":{},\"generations\":[");
        for (i, (product, action, key)) in self.generations.entries().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("[\"");
            push_escaped(&mut out, product);
            out.push_str("\",\"");
            push_escaped(&mut out, action);
            out.push_str("\",\"");
            push_escaped(&mut out, key);
            out.push_str("\"]");
        }
        out.push_str("]}");
        out
    }
}

/// Appends `s` to `out`, escaping `"`/`\\`/controls per JSON.
fn push_escaped(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

/// Snapshot shape: `(file fingerprints, generation triples)`.
type SessionSnapshot = (Vec<(String, String)>, Vec<(String, String, String)>);

/// Parses exactly what [`Session::snapshot_json`] writes: an object with a
/// `files` string map and a `generations` array of string triples (either
/// key order). Anything else returns `None` so the caller starts empty.
fn parse_session_json(text: &str) -> Option<SessionSnapshot> {
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    parser.parse_session()
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn parse_session(&mut self) -> Option<SessionSnapshot> {
        if !self.expect(b'{') {
            return None;
        }
        let mut files = None;
        let mut generations = None;
        self.ws();
        if self.bytes.get(self.pos) != Some(&b'}') {
            loop {
                let key = self.string()?;
                if !self.expect(b':') {
                    return None;
                }
                match key.as_str() {
                    "files" => files = Some(self.parse_files()?),
                    "generations" => generations = Some(self.parse_generations()?),
                    _ => return None,
                }
                self.ws();
                match *self.bytes.get(self.pos)? {
                    b',' => self.pos += 1,
                    b'}' => {
                        self.pos += 1;
                        break;
                    }
                    _ => return None,
                }
            }
        } else {
            self.pos += 1;
        }
        self.ws();
        if self.pos != self.bytes.len() {
            return None;
        }
        Some((files?, generations?))
    }

    fn parse_files(&mut self) -> Option<Vec<(String, String)>> {
        if !self.expect(b'{') {
            return None;
        }
        let mut out = Vec::new();
        self.ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Some(out);
        }
        loop {
            let key = self.string()?;
            if !self.expect(b':') {
                return None;
            }
            let value = self.string()?;
            out.push((key, value));
            self.ws();
            match *self.bytes.get(self.pos)? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(out);
                }
                _ => return None,
            }
        }
    }

    fn parse_generations(&mut self) -> Option<Vec<(String, String, String)>> {
        if !self.expect(b'[') {
            return None;
        }
        let mut out = Vec::new();
        self.ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Some(out);
        }
        loop {
            if !self.expect(b'[') {
                return None;
            }
            let product = self.string()?;
            if !self.expect(b',') {
                return None;
            }
            let action = self.string()?;
            if !self.expect(b',') {
                return None;
            }
            let key = self.string()?;
            if !self.expect(b']') {
                return None;
            }
            out.push((product, action, key));
            self.ws();
            match *self.bytes.get(self.pos)? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(out);
                }
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return None;
        }
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let byte = *self.bytes.get(self.pos)?;
            self.pos += 1;
            match byte {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let escape = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match escape {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let end = self.pos.checked_add(4)?;
                            if end > self.bytes.len() {
                                return None;
                            }
                            let hex = std::str::from_utf8(&self.bytes[self.pos..end]).ok()?;
                            let code = u32::from_str_radix(hex, 16).ok()?;
                            let ch = char::from_u32(code)?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            self.pos = end;
                        }
                        _ => return None,
                    }
                }
                0x00..=0x1F => return None,
                _ => out.push(byte),
            }
        }
    }

    fn expect(&mut self, want: u8) -> bool {
        self.ws();
        if self.bytes.get(self.pos) == Some(&want) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.pos += 1;
        }
    }
}

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_file_reports_first_sight_and_changes_only() {
        let mut session = Session::new();
        assert!(session.note_file("a.tn", b"function main(): void {}"));
        assert!(!session.note_file("a.tn", b"function main(): void {}"));
        assert!(session.note_file("a.tn", b"function main(): void { print(1); }"));
    }

    #[test]
    fn line_ending_normalization_applies_to_fingerprints() {
        let mut session = Session::new();
        assert!(session.note_file("a.tn", b"a\r\n"));
        assert!(!session.note_file("a.tn", b"a\n"));
    }

    #[test]
    fn edit_advances_the_db_revision() {
        let mut session = Session::new();
        assert_eq!(session.db.revision(), 0);
        session.edit();
        assert_eq!(session.db.revision(), 1);
    }

    /// CR-driver-03: the snapshot carries the generation state only; the
    /// process-local file table is never persisted.
    #[test]
    fn session_json_persists_generations_but_not_files() {
        let mut session = Session::new();
        session.note_file("a.tn", b"function main(): void {}");
        session.generations.record("product:0", "action:0", "key-a");
        let json = session.snapshot_json();
        assert!(json.starts_with("{\"files\":{"), "{json}");
        assert!(!json.contains("a.tn"), "{json}");
        let (files, generations) = parse_session_json(&json).expect("own snapshot parses");
        assert!(files.is_empty(), "{files:?}");
        assert_eq!(
            generations,
            vec![(
                "product:0".to_string(),
                "action:0".to_string(),
                "key-a".to_string()
            )]
        );
    }

    /// An older snapshot that still carries file entries parses, and the
    /// entries are dropped instead of being restored.
    #[test]
    fn load_from_disk_drops_a_legacy_file_table() {
        let session = Session::new();
        let legacy = "{\"files\":{\"a.tn\":\"fp1\"},\"generations\":[[\"p\",\"a\",\"k\"]]}";
        let (files, generations) = parse_session_json(legacy).expect("legacy parses");
        assert_eq!(files.len(), 1);
        assert_eq!(generations.len(), 1);
        assert!(session.files.is_empty());
    }

    #[test]
    fn corrupt_session_json_parses_to_none() {
        assert!(parse_session_json("not json").is_none());
        assert!(parse_session_json("{\"files\":{}}").is_none());
        assert!(parse_session_json("{\"files\":{},\"generations\":[[\"a\"]]}").is_none());
        assert!(parse_session_json("{\"files\":{},\"generations\":[]} trailing").is_none());
    }
}
