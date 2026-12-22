//! Position conversion conformance (Phase 56 section 5.4, T56.8.11).

use analysis::{BytePos, SourceId, SourceMap};
use typednative_lsp::position::{byte_of, position_of, Position};

fn map() -> (SourceMap, SourceId) {
    let mut sources = SourceMap::new();
    let src = sources.add("utf16.tn", "aé😀b\r\nsecond\n");
    (sources, src)
}

#[test]
fn bytes_map_to_utf16_positions_and_back() {
    let (sources, src) = map();
    let file = sources.file(src);
    let cases = [
        (
            0,
            Position {
                line: 0,
                character: 0,
            },
        ),
        (
            1,
            Position {
                line: 0,
                character: 1,
            },
        ),
        (
            3,
            Position {
                line: 0,
                character: 2,
            },
        ),
        (
            7,
            Position {
                line: 0,
                character: 4,
            },
        ),
        (
            8,
            Position {
                line: 0,
                character: 5,
            },
        ),
        (
            10,
            Position {
                line: 1,
                character: 0,
            },
        ),
        (
            16,
            Position {
                line: 1,
                character: 6,
            },
        ),
        (
            17,
            Position {
                line: 2,
                character: 0,
            },
        ),
    ];
    for (byte, position) in cases {
        assert_eq!(position_of(file, BytePos(byte)), position, "byte {byte}");
        assert_eq!(byte_of(file, position), byte, "position {position:?}");
    }
}

#[test]
fn a_position_inside_a_surrogate_pair_uses_the_pair_start() {
    let (sources, src) = map();
    let file = sources.file(src);
    assert_eq!(
        byte_of(
            file,
            Position {
                line: 0,
                character: 3
            }
        ),
        3,
        "the second UTF-16 unit of the emoji maps to its first byte"
    );
}

#[test]
fn out_of_range_positions_are_clamped() {
    let (sources, src) = map();
    let file = sources.file(src);
    assert_eq!(
        byte_of(
            file,
            Position {
                line: 99,
                character: 99
            }
        ),
        17
    );
    assert_eq!(
        position_of(file, BytePos(9999)),
        Position {
            line: 2,
            character: 0
        }
    );
    assert_eq!(
        byte_of(
            file,
            Position {
                line: 0,
                character: 99
            }
        ),
        8
    );
}
