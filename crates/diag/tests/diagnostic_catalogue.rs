//! Catalogue coverage includes forwarded/table-selected codes and formatted notes.
use diag::explain::{explanation, EXPLANATIONS};

// Audited production-source inventory, including constants and dynamic selection
// families (FFI rejection/translation, target options, ownership/access errors,
// build/package helpers), plus the formatted E4717 performance note.
const EMITTED_CODES: &str = "E0001 E0002 E0003 E0004 E0005 E0006 E0010 E0011 E0012 E0013 E0014 E0015 E0201 E0202 E0203 E0204 E0205 E0206 E0208 E0301 E0302 E0303 E0304 E0305 E0306 E0307 E0309 E0310 E0311 E0312 E0313 E0314 E0315 E0316 E0317 E0401 E0501 E0502 E0601 E0602 E0603 E0701 E0702 E0703 E0704 E0801 E0803 E0903 E1001 E1004 E1101 E1102 E1103 E1301 E1501 E1701 E2001 E2004 E2005 E2101 E2201 E2203 E2204 E2206 E2401 E2402 E2403 E2405 E2406 E2407 E2501 E2502 E2505 E2506 E2507 E2508 E2509 E2510 E2511 E2601 E2602 E2603 E2604 E2605 E2608 E2609 E2610 E2701 E2702 E2703 E2801 E2803 E3001 E3002 E3003 E3004 E3201 E3202 E3203 E3204 E3205 E3206 E3207 E3208 E3209 E3210 E3211 E3212 E3213 E3301 E3302 E3303 E3501 E3502 E3504 E3505 E3506 E3510 E3511 E3512 E3513 E3514 E3601 E3602 E3603 E3604 E3605 E3606 E3701 E3801 E3802 E3804 E3901 E3902 E3903 E4001 E4002 E4003 E4004 E4005 E4006 E4007 E4008 E4009 E4010 E4011 E4012 E4013 E4014 E4015 E4101 E4102 E4103 E4104 E4110 E4201 E4202 E4203 E4204 E4206 E4207 E4209 E4210 E4212 E4213 E4214 E4215 E4216 E4301 E4302 E4303 E4304 E4305 E4306 E4307 E4308 E4309 E4312 E4313 E4314 E4315 E4316 E4401 E4402 E4403 E4404 E4405 E4406 E4407 E4408 E4409 E4410 E4411 E4412 E4413 E4414 E4416 E4417 E4418 E4419 E4420 E4421 E4422 E4423 E4424 E4427 E4428 E4429 E4431 E4432 E4433 E4434 E4435 E4436 E4437 E4438 E4439 E4440 E4441 E4442 E4443 E4501 E4502 E4503 E4504 E4505 E4506 E4507 E4508 E4509 E4510 E4511 E4601 E4602 E4603 E4604 E4605 E4606 E4607 E4608 E4611 E4612 E4613 E4614 E4701 E4702 E4703 E4704 E4705 E4706 E4707 E4708 E4709 E4712 E4713 E4714 E4715 E4716 E4717 E4718 E4719 E4720 E4721 E4722 E4801 E4802 E4803 E4804 E4805 E4806 E4807 E4809 E4810 E4901 E4902 E4903 E4904 E4905 E4906 E4907 E4908 E4909 E4910 E4911 E4912 E4913 E4914 E4915 E4916 E4917 E4918 E4919 E4920 E4921 E4922 E4923 E4924 E4925 E5001 E5002 E5004 E5005 E5006 E5101 E5301 E5302 E5303 E5304 E5305 E5306 E5307 E5308 E5309 E5310 E5311 E5312 E5313 E5314 E5315 E5402 E5403 E5404 E5405 E5406 E5407 E5408 E5409 E5410 E5411 E5501 E5502 E5503 E5504 E5505 E5506 E5507 E5508 E5509 E9000 E9001 E9002 E9003 N0000 N2002 N2003 P1900 W0301 W0302 W1101 W2603 W3201 W3202 W4301 W4302 W4435 W4436 W5101 W5314";

#[test]
fn every_audited_emitted_code_has_a_specific_written_explanation() {
    let missing: Vec<_> = EMITTED_CODES
        .split_whitespace()
        .filter(|code| explanation(code).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "missing {} explanations: {}",
        missing.len(),
        missing.join(" ")
    );
    for code in EMITTED_CODES.split_whitespace() {
        let entry = explanation(code).unwrap();
        assert!(
            entry.body.split_whitespace().count() >= 15,
            "{code}: explanation needs a cause and useful guidance"
        );
        assert!(
            !entry.body.contains("No explanation")
                && !entry.body.contains("consult the diagnostic message"),
            "{code}"
        );
    }
    assert!(
        explanation("E9999").is_none(),
        "unknown codes never get a fallback"
    );
}

#[test]
fn explanations_do_not_share_placeholder_bodies() {
    let mut bodies = std::collections::HashSet::new();
    for entry in EXPLANATIONS {
        assert!(
            bodies.insert(entry.body),
            "{} repeats another explanation",
            entry.code
        );
    }
}

#[test]
fn consuming_patterns_explanation_describes_the_feature_gate() {
    let body = explanation("E0011").unwrap().body;
    for guidance in ["partial_moves", "--partial-moves", "package.tn.json"] {
        assert!(body.contains(guidance), "E0011 lacks {guidance}: {body}");
    }
    assert!(!body.contains("not supported in this version"));
}

#[test]
fn dynamically_selected_families_and_formatted_performance_notes_are_covered() {
    for codes in [
        "E3301 E3302", // target option rejection records forwarded by the driver
        "E4905 E4906 E4907 E4908 E4910 E4911 E4912", // C/native ABI rejects
        "E4913 E4914", // NativeAbiMismatch::code()
        "E4916 E4917 E4918 E4919 E4920 E4921 E4922", // UnsupportedKind::code()
        "E0801 E0803 E2507 E2508 E1101 E1102 E1103", // state/access-selected codes
        "E4712 E4717", // rewritten cancellation error and formatted region note
        "E4414 E4432 E4433 E4434 E4435 E4436 E4437 E4438 E4440 E4442 E4443 W4435 W4436",
    ] {
        for code in codes.split_whitespace() {
            assert!(explanation(code).is_some(), "dynamic family member {code}");
        }
    }
}

#[test]
fn shared_codes_describe_their_actual_emission_families() {
    for (code, fragments) in [
        ("E0307", vec!["pin", "enum"]),
        ("E2610", vec!["formatter", "I/O"]),
        ("E3002", vec!["dimensions", "transpose"]),
        ("E4305", vec!["private", "directly", "E4806"]),
        ("E4708", vec!["join;", "conditional"]),
        ("E4903", vec!["header", "linker symbol"]),
        ("W5101", vec!["exported", "context slice"]),
    ] {
        let body = explanation(code).unwrap().body;
        for fragment in fragments {
            assert!(body.contains(fragment), "{code}: missing {fragment}");
        }
    }
}

#[test]
fn production_code_references_do_not_outgrow_the_catalogue() {
    fn collect(dir: &std::path::Path, codes: &mut std::collections::BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().unwrap() != "tests" {
                    collect(&path, codes);
                }
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs")
                || path.file_name().unwrap() == "explain.rs"
                || path
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .contains("tests")
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            // Unit-test suffixes are not production emitters. The audited list
            // above also covers helpers declared below an individual test seam.
            let production = source.split("#[cfg(test)]").next().unwrap();
            for line in production
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
            {
                let mut quoted = false;
                let mut escaped = false;
                let bytes = line.as_bytes();
                for (i, byte) in bytes.iter().copied().enumerate() {
                    if escaped {
                        escaped = false;
                        continue;
                    }
                    if byte == b'\\' {
                        escaped = true;
                        continue;
                    }
                    if byte == b'"' {
                        quoted = !quoted;
                        continue;
                    }
                    if quoted
                        && matches!(byte, b'E' | b'W' | b'N' | b'P')
                        && i + 5 <= bytes.len()
                        && bytes[i + 1..i + 5].iter().all(u8::is_ascii_digit)
                        && (i + 5 == bytes.len() || !bytes[i + 5].is_ascii_alphanumeric())
                    {
                        codes.insert(line[i..i + 5].to_string());
                    }
                }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut references = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            collect(&src, &mut references);
        }
    }
    let missing: Vec<_> = references
        .iter()
        .filter(|code| explanation(code).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "uncatalogued production references: {missing:?}"
    );
}
