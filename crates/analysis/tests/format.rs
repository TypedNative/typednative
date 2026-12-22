//! Formatting conformance (Phase 56 section 5.18, T56.8.36).

use analysis::{format_source, format_source_with_options, FormatOptions};

#[test]
fn the_formatter_is_canonical_preserves_comments_and_is_idempotent() {
    let input = "//@ run-pass\n\
                 // leading note\n\
                 function main(){let x=1;print(x);}  // trailing\n\
                 /* block */\n\
                 struct Point{a:i32,b:i32}\n";
    let formatted = format_source("main.tn", input).expect("the fixture parses");
    assert!(
        formatted.contains("//@ run-pass"),
        "the test directive is preserved: {formatted}"
    );
    assert!(
        formatted.contains("// leading note"),
        "the leading comment is preserved: {formatted}"
    );
    assert!(
        formatted.contains("// trailing"),
        "the trailing comment is preserved: {formatted}"
    );
    assert!(
        formatted.contains("/* block */"),
        "the block comment is preserved: {formatted}"
    );
    assert!(
        formatted.contains("function main() {\n    let x = 1; // trailing\n    print(x);\n}"),
        "the function is canonical: {formatted}"
    );
    assert!(
        formatted.contains("struct Point {\n    a: i32,\n    b: i32,\n}"),
        "the struct is canonical: {formatted}"
    );
    assert!(
        formatted.ends_with('\n'),
        "one trailing newline: {formatted:?}"
    );

    assert_eq!(
        format_source("main.tn", &formatted).as_deref(),
        Some(formatted.as_str()),
        "formatting is idempotent"
    );
}

#[test]
fn a_file_with_a_syntax_error_is_not_formatted() {
    assert!(format_source("main.tn", "function main( {\n").is_none());
    assert!(format_source("main.tn", "let x = ;\n").is_none());
}

#[test]
fn the_default_options_are_the_canonical_text() {
    let input = "function main(){let x=1;print(x);}\n";
    let canonical = format_source("main.tn", input).expect("the fixture parses");
    assert_eq!(
        format_source_with_options("main.tn", input, &FormatOptions::default()).as_deref(),
        Some(canonical.as_str())
    );
}

#[test]
fn formatting_options_change_only_indentation_and_the_final_newline() {
    let input = "function main(){if(true){let x=1;print(x);}}\n";
    let canonical = format_source("main.tn", input).expect("the fixture parses");
    let tabs = format_source_with_options(
        "main.tn",
        input,
        &FormatOptions {
            insert_spaces: false,
            ..FormatOptions::default()
        },
    )
    .expect("the fixture parses");
    assert!(tabs.contains("\n\t\tlet x = 1;"), "{tabs:?}");
    assert!(tabs.contains("\n\t\tprint(x);"), "{tabs:?}");
    assert!(tabs.ends_with('\n'));
    assert_eq!(tabs.replace('\t', "    "), canonical);

    let two_spaces = format_source_with_options(
        "main.tn",
        input,
        &FormatOptions {
            tab_size: 2,
            ..FormatOptions::default()
        },
    )
    .expect("the fixture parses");
    assert!(two_spaces.contains("\n  if (true) {"), "{two_spaces:?}");
    assert!(two_spaces.contains("\n    let x = 1;"), "{two_spaces:?}");
    let restored: String = two_spaces
        .split_inclusive('\n')
        .map(|line| {
            let (body, newline) = match line.strip_suffix('\n') {
                Some(body) => (body, "\n"),
                None => (line, ""),
            };
            let spaces = body.len() - body.trim_start_matches(' ').len();
            format!("{}{}{}", " ".repeat(spaces * 2), &body[spaces..], newline)
        })
        .collect();
    assert_eq!(restored, canonical);

    let no_final_newline = format_source_with_options(
        "main.tn",
        input,
        &FormatOptions {
            insert_final_newline: false,
            ..FormatOptions::default()
        },
    )
    .expect("the fixture parses");
    assert!(!no_final_newline.ends_with('\n'), "{no_final_newline:?}");
    assert_eq!(no_final_newline, canonical.trim_end_matches('\n'));

    // Trailing whitespace cannot be reintroduced and extra final newlines are
    // collapsed; both leave the canonical text untouched here.
    let canonical_with_options = format_source_with_options(
        "main.tn",
        input,
        &FormatOptions {
            trim_trailing_whitespace: false,
            trim_final_newlines: true,
            ..FormatOptions::default()
        },
    )
    .expect("the fixture parses");
    assert_eq!(canonical_with_options, canonical);
}
