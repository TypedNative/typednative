//! Build integer, vector and matrix overloads once, only when std.math is imported.
//! Keep each operation in one place. Pointer-sized bounds are evaluated by
//! the target compiler, never inferred from the host's pointer width.
use std::fmt::Write;

const TYPES: &[&str] = &[
    "i32", "u32", "i8", "u8", "i16", "u16", "i64", "u64", "isize", "usize",
];

const BOUNDS: &str = "
    let all_bits: u64 = 18446744073709551615;
    let high = saturating_cast<T>(all_bits);
    let low = ~high;
";

struct Module(String);

impl Module {
    // T denotes the operand type and $unsigned its unsigned counterpart.
    fn operation(&mut self, name: &str, params: &str, result: &str, signed: &str, unsigned: &str) {
        self.emit(name, params, result, "", signed, unsigned);
    }

    fn emit(
        &mut self,
        name: &str,
        params: &str,
        result: &str,
        access: &str,
        signed: &str,
        unsigned: &str,
    ) {
        let mut members = Vec::new();
        for &ty in TYPES {
            let member = format!("{name}_{ty}");
            let body = if ty.starts_with('i') {
                signed
            } else {
                unsigned
            };
            let code = format!("({params}): {result} {{\n{body}\n}}");
            let code = code
                .replace("$bounds", BOUNDS)
                .replace("$unsigned", &format!("u{}", &ty[1..]))
                .replace('T', ty);
            writeln!(self.0, "export {access}function {member}{code}").unwrap();
            members.push(member);
        }
        writeln!(
            self.0,
            "export function {name} = overload {{ {} }};\n",
            members.join(", ")
        )
        .unwrap();
    }

    // Each shape lists parameters in order: v vector, s scalar, c easing curve, m easing mode.
    // Delegate each lane to the original operation to retain signed zeros,
    // endpoint rules, tolerance checks and single-rounding FMA.
    fn component_math(&mut self) {
        let curves = include_str!("../std_math_curves.tn");
        self.0.push_str(curves);
        self.0.push_str(
            &curves
                .replace("f32", "f64")
                .replace("PI_F32", "PI")
                .replace("F32_", "F64_"),
        );
        self.components("ease", &["vcm"]);
        self.components("rsqrt", &["v"]);
        self.components("saturate", &["v"]);
        self.components("step", &["vs", "sv", "vv"]);
        self.components("fract", &["v"]);
        self.components("degrees", &["v"]);
        self.components("radians", &["v"]);
        self.components("lerp", &["vvs", "vvv"]);
        self.components("quadratic_bezier", &["vvvs", "vvvv"]);
        for name in ["cubic_bezier", "hermite", "catmull_rom"] {
            self.components(name, &["vvvvs", "vvvvv"]);
        }
        for name in ["fma", "smoothstep", "smootherstep", "inverse_lerp"] {
            self.components(name, &["vss", "svs", "ssv", "vvs", "vsv", "svv", "vvv"]);
        }
        // Value, input interval and output interval broadcast independently.
        self.components(
            "remap",
            &[
                "vssss", "svvss", "sssvv", "vvvss", "vssvv", "svvvv", "vvvvv",
            ],
        );
        self.components("approx_equal", &["vv"]);
    }

    fn components(&mut self, name: &str, shapes: &[&str]) {
        let parameters: &[&str] = match name {
            "ease" => &["t", "curve", "mode"],
            "rsqrt" | "saturate" | "fract" => &["value"],
            "degrees" => &["radians_value"],
            "radians" => &["degrees_value"],
            "lerp" => &["start", "end", "t"],
            "fma" => &["x", "y", "addend"],
            "step" => &["edge", "value"],
            "smoothstep" | "smootherstep" | "inverse_lerp" => &["start", "end", "value"],
            "quadratic_bezier" => &["start", "control", "end", "t"],
            "cubic_bezier" => &["start", "control1", "control2", "end", "t"],
            "hermite" => &["start", "start_tangent", "end", "end_tangent", "t"],
            "catmull_rom" => &["previous", "start", "end", "next", "t"],
            "remap" => &["value", "in_start", "in_end", "out_start", "out_end"],
            "approx_equal" => &["a", "b"],
            _ => unreachable!("unknown component operation: {name}"),
        };
        let compare = name == "approx_equal";
        let mut members = Vec::new();
        let variants: &[&str] = if compare { &["", "_with"] } else { &[""] };
        for &suffix in variants {
            let function = format!("{name}{suffix}");
            members.push(format!("{function}_f64"));
            members.push(format!("{function}_f32"));
            for scalar in ["f32", "f64"] {
                for n in 2..=4 {
                    let vector = format!("vec<{scalar}, {n}>");
                    for shape in shapes {
                        let member = format!("{function}_{scalar}x{n}_{shape}");
                        let mut params = Vec::new();
                        let mut args = vec![Vec::new(); n];
                        for (index, kind) in shape.chars().enumerate() {
                            let param = parameters[index];
                            let ty = match kind {
                                'v' => &vector,
                                's' => scalar,
                                'c' => "Easing",
                                'm' => "EaseMode",
                                _ => unreachable!(),
                            };
                            params.push(format!("{param}: {ty}"));
                            for (i, lane) in args.iter_mut().enumerate() {
                                lane.push(if kind == 'v' {
                                    format!("{param}[{i}]")
                                } else {
                                    param.to_string()
                                });
                            }
                        }
                        if !suffix.is_empty() {
                            params.push("read limits: Tolerance".to_owned());
                            for lane in &mut args {
                                lane.push("limits".to_owned());
                            }
                        }
                        let calls = args
                            .iter()
                            .map(|lane| format!("{function}_{scalar}({})", lane.join(", ")))
                            .collect::<Vec<_>>();
                        let (result, expr) = if compare {
                            ("bool", calls.join(" && "))
                        } else {
                            (vector.as_str(), format!("{vector}({})", calls.join(", ")))
                        };
                        writeln!(
                            self.0,
                            "export function {member}({}): {result} {{ return {expr}; }}",
                            params.join(", ")
                        )
                        .unwrap();
                        if compare {
                            self.matrix_comparisons(
                                &mut members,
                                scalar,
                                n,
                                &member,
                                !suffix.is_empty(),
                            );
                        }
                        members.push(member);
                    }
                }
            }
        }
        writeln!(
            self.0,
            "export function {name} = overload {{ {} }};",
            members.join(", ")
        )
        .unwrap();
    }

    // A logical column has exactly the vector type just emitted. Reuse
    // its scalar comparison rules regardless of the matrix storage order.
    fn matrix_comparisons(
        &mut self,
        members: &mut Vec<String>,
        scalar: &str,
        rows: usize,
        column: &str,
        with_limits: bool,
    ) {
        let (param, arg) = if with_limits {
            (", read limits: Tolerance", ", limits")
        } else {
            ("", "")
        };
        for cols in 2..=4 {
            let matrix = format!("mat<{scalar}, {rows}, {cols}>");
            let member = format!("{column}_cols{cols}");
            let test = (0..cols)
                .map(|i| format!("{column}(a[{i}], b[{i}]{arg})"))
                .collect::<Vec<_>>()
                .join(" && ");
            writeln!(
                self.0,
                "export function {member}(read a: {matrix}, read b: {matrix}{param}): bool {{ return {test}; }}"
            )
            .unwrap();
            members.push(member);
        }
    }

    // One TypedNative body per operation. The overloads constrain the vector
    // shape and scalar width together without introducing compiler intrinsics.
    fn movement(&mut self) {
        for name in [
            "distance_squared",
            "distance",
            "direction_to",
            "limit_length",
            "move_toward",
            "angle_to",
            "signed_angle_to",
        ] {
            let mut members = Vec::new();
            for scalar in ["f32", "f64"] {
                let angles = matches!(name, "angle_to" | "signed_angle_to");
                for n in 2..=if angles { 3 } else { 4 } {
                    let vector = format!("vec<{scalar}, {n}>");
                    let suffix = format!("{scalar}x{n}");
                    let member = format!("{name}_{suffix}");
                    let params = match (name, n) {
                        ("limit_length", _) => "a: V, limit: T",
                        ("move_toward", _) => "a: V, b: V, step: T",
                        ("signed_angle_to", 3) => "a: V, b: V, axis: V",
                        _ => "a: V, b: V",
                    };
                    let result = match name {
                        "direction_to" | "limit_length" | "move_toward" => &vector[..],
                        _ => scalar,
                    };
                    let body = match (name, n) {
                        ("distance_squared", _) => " return length_squared(b - a);",
                        ("distance", _) => " return length(b - a);",
                        // Opposite finite endpoints can overflow on subtraction.
                        ("direction_to", _) => {
                            "
    let delta = b - a;
    let direction = normalize_or_zero(delta);
    if (dot(direction, direction) == 0.0 && a != b) {
        return normalize_or_zero(b * 0.5 - a * 0.5);
    }
    return direction;"
                        }
                        ("limit_length", _) => {
                            "
    if (limit <= 0.0) { return a - a; }
    if (length(a) <= limit) { return a; }
    return normalize_or_zero(a) * limit;"
                        }
                        ("move_toward", _) => {
                            "
    if (step <= 0.0) { return a; }
    let delta = b - a;
    let remaining = length(delta);
    if (remaining <= step) { return b; }
    if (remaining >= $minimum && is_finite(remaining)) { return a + (delta / remaining) * step; }
    return a + direction_to_$shape(a, b) * step;"
                        }
                        ("angle_to", 2) => {
                            "
    return atan2_$scalar(abs(u.x * v.y - u.y * v.x), dot(u, v));"
                        }
                        ("signed_angle_to", 2) => {
                            "
    return atan2_$scalar(u.x * v.y - u.y * v.x, dot(u, v));"
                        }
                        ("angle_to", 3) => {
                            "
    return atan2_$scalar(length(cross(u, v)), dot(u, v));"
                        }
                        ("signed_angle_to", 3) => {
                            "
    let normal = normalize_or_zero(axis);
    if (dot(normal, normal) == 0.0) { return 0.0; }
    let perpendicular = cross(u, v);
    let angle = atan2_$scalar(length(perpendicular), dot(u, v));
    if (dot(normal, perpendicular) < 0.0) { return -angle; }
    return angle;"
                        }
                        _ => unreachable!(),
                    };
                    // atan2 of signed zeros can produce pi for a zero direction.
                    let inputs = if angles {
                        "
    let u = normalize_or_zero(a);
    let v = normalize_or_zero(b);
    if (dot(u, u) == 0.0 || dot(v, v) == 0.0) { return 0.0; }"
                    } else {
                        ""
                    };
                    let params = params.replace('V', &vector).replace('T', scalar);
                    let minimum = if scalar == "f32" {
                        "F32_MIN_POSITIVE"
                    } else {
                        "F64_MIN_POSITIVE"
                    };
                    let body = body
                        .replace("$shape", &suffix)
                        .replace("$scalar", scalar)
                        .replace("$minimum", minimum);
                    writeln!(
                        self.0,
                        "export function {member}({params}): {result} {{{inputs}{body}\n}}"
                    )
                    .unwrap();
                    members.push(member);
                }
            }
            writeln!(
                self.0,
                "export function {name} = overload {{ {} }};",
                members.join(", ")
            )
            .unwrap();
        }
    }

    // The sign belongs to the entire normal, not to each lane.
    fn faceforward(&mut self) {
        let mut members = Vec::new();
        for scalar in ["f32", "f64"] {
            for n in 1..=4 {
                let (ty, product) = if n == 1 {
                    (scalar.to_owned(), "reference * incident")
                } else {
                    (format!("vec<{scalar}, {n}>"), "dot(reference, incident)")
                };
                let member = format!("faceforward_{scalar}x{n}");
                writeln!(
                    self.0,
                    "export function {member}_ref(normal: {ty}, incident: {ty}, reference: {ty}): {ty} {{
    if ({product} < 0.0) {{ return normal; }}
    return -normal;
}}
export function {member}(normal: {ty}, incident: {ty}): {ty} {{
    return {member}_ref(normal, incident, normal);
}}"
                )
                .unwrap();
                members.push(format!("{member}_ref"));
                members.push(member);
            }
        }
        writeln!(
            self.0,
            "export function faceforward = overload {{ {} }};",
            members.join(", ")
        )
        .unwrap();
    }

    fn surfaces(&mut self) {
        // Project onto the same axis for all three responses. Scale only at
        // the extremes so that the dot product and reflection can cancel
        // before restoring the original magnitude.
        for name in ["reflect", "refract", "slide", "project_onto"] {
            let mut members = Vec::new();
            for scalar in ["f32", "f64"] {
                for n in 2..=4 {
                    let vector = format!("vec<{scalar}, {n}>");
                    let suffix = format!("{scalar}x{n}");
                    let member = format!("{name}_{suffix}");
                    let params = format!("a: {vector}, axis: {vector}");
                    if name == "refract" {
                        // Snell's law in tangential and normal components.
                        // eta is the incident/transmitted index ratio.
                        writeln!(
                            self.0,
                            "export function {member}({params}, eta: {scalar}): {vector} {{
    let zero = {vector}({zeros});
    if (!is_finite(eta) || eta <= 0.0) {{ return zero; }}
    let ray = normalize_or_zero(a);
    let normal = normalize_or_zero(axis);
    let nn = dot(normal, normal);
    if (nn == 0.0 || dot(ray, ray) == 0.0) {{ return zero; }}
    let tangent = (ray - normal * (dot(ray, normal) / nn)) * eta;
    let k = 1.0 - dot(tangent, tangent);
    if (k < 0.0) {{ return zero; }}
    return tangent - normal * sqrt(k);
}}",
                            zeros = vec!["0.0"; n].join(", ")
                        )
                        .unwrap();
                    } else {
                        let result = match name {
                            "project_onto" => "projection",
                            "slide" => "value - projection",
                            "reflect" => "value - projection - projection",
                            _ => unreachable!(),
                        };
                        let max = if scalar == "f32" {
                            "F32_MAX"
                        } else {
                            "F64_MAX"
                        };
                        let largest = (1..n).fold("abs(a[0])".to_owned(), |prev, i| {
                            format!("max({prev}, abs(a[{i}]))")
                        });
                        let fallback = if name == "project_onto" {
                            "normal"
                        } else {
                            "a"
                        };
                        writeln!(
                            self.0,
                            "export function {member}({params}): {vector} {{
    let normal = normalize_or_zero(axis);
    let nn = dot(normal, normal);
    if (nn == 0.0) {{ return {fallback}; }}
    let scale: {scalar} = if ({largest} > {max} / 8.0) {{ 8.0 }} else {{ 1.0 }};
    let value = a / scale;
    let projection = normal * (dot(value, normal) / nn);
    return ({result}) * scale;
}}"
                        )
                        .unwrap();
                    }
                    members.push(member);
                }
            }
            writeln!(
                self.0,
                "export function {name} = overload {{ {} }};",
                members.join(", ")
            )
            .unwrap();
        }
    }

    // Emit only the width adapters. All numerical work lives in TypedNative.
    fn matrices(&mut self) {
        self.0.push_str(include_str!("../std_math_matrix.tn"));
        for name in [
            "determinant",
            "try_inverse",
            "affine_inverse",
            "orthonormalize",
        ] {
            let mut members = Vec::new();
            for scalar in ["f32", "f64"] {
                let first = if name == "affine_inverse" { 3 } else { 2 };
                for n in first..=4 {
                    let matrix = format!("mat<{scalar}, {n}, {n}>");
                    let member = format!("{name}_{scalar}x{n}");
                    let input = matrix_input(scalar, n);
                    if name == "determinant" {
                        let expr = format!("matrix_det({input}, {n})");
                        let result = if scalar == "f32" {
                            format!("round_cast<f32>({expr})")
                        } else {
                            expr
                        };
                        writeln!(self.0, "export function {member}(read m: {matrix}): {scalar} {{ return {result}; }}").unwrap();
                    } else {
                        let kernel = match name {
                            "try_inverse" => "matrix_inverse",
                            "affine_inverse" => "matrix_affine_inverse",
                            "orthonormalize" => "matrix_orthonormalize",
                            _ => unreachable!(),
                        };
                        let output = matrix_output(scalar, n);
                        writeln!(
                            self.0,
                            "export function {member}(read m: {matrix}): {matrix}? {{
    let result = try {kernel}({input}, {n}) else {{ return none; }};
    {output}
}}"
                        )
                        .unwrap();
                    }
                    members.push(member);
                }
            }
            writeln!(
                self.0,
                "export function {name} = overload {{ {} }};",
                members.join(", ")
            )
            .unwrap();
        }
    }

    fn transforms(&mut self) {
        for name in ["transform_normal", "transform_point", "transform_direction"] {
            let mut members = Vec::new();
            for scalar in ["f32", "f64"] {
                for n in 2..=3 {
                    for size in [n, n + 1] {
                        let matrix = format!("mat<{scalar}, {size}, {size}>");
                        let vector = format!("vec<{scalar}, {n}>");
                        let member = format!("{name}_{scalar}_m{size}v{n}");
                        let params = format!("read m: {matrix}, read v: {vector}");
                        let (optional, body) = if name == "transform_normal" {
                            ("?", normal_body(scalar, n))
                        } else if size == n {
                            ("", "    return m * v;".to_owned())
                        } else {
                            let axes = &"xyz"[..n];
                            let columns = (0..n)
                                .map(|i| format!("m[{i}].{axes}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let linear = format!("mat<{scalar}, {n}, {n}>({columns})");
                            // Never multiply translation by zero. A direction depends
                            // only on the linear map, even if translation overflows.
                            let mut body =
                                format!("    let linear = {linear};\n    return linear * v");
                            if name == "transform_point" {
                                write!(body, " + m[{n}].{axes}").unwrap();
                            }
                            body.push(';');
                            ("", body)
                        };
                        writeln!(
                            self.0,
                            "export function {member}({params}): {vector}{optional} {{\n{body}\n}}"
                        )
                        .unwrap();
                        members.push(member);
                    }
                }
            }
            writeln!(
                self.0,
                "export function {name} = overload {{ {} }};",
                members.join(", ")
            )
            .unwrap();
        }
    }

    fn rotations_and_transforms(&mut self) {
        // Keep both precisions on the same implementation. The default
        // quaternion follows the f32 convention of vec3 and mat3.
        let source = concat!(
            include_str!("../std_math_quat.tn"),
            "\n",
            include_str!("../std_math_trs.tn")
        );
        self.0.push_str(source);
        self.0.push_str(
            &source
                .replace("Quat", "Quat64")
                .replace("Trs", "Trs64")
                .replace("f32", "f64")
                .replace("PI_F32", "PI")
                .replace("F32_", "F64_"),
        );
        self.0
            .push_str("export function slerp = overload { slerp_f32, slerp_f64 };\n");
        for op in ["compose", "decompose"] {
            writeln!(
                self.0,
                "export function {op}_trs = overload {{ {op}_trs_f32, {op}_trs_f64, {op}_planar_trs_f32, {op}_planar_trs_f64 }};"
            ).unwrap();
        }
    }

    fn geometry(&mut self) {
        let source = include_str!("../std_math_geometry.tn");
        self.0.push_str(source);
        self.0.push_str(
            &source
                .replace("Ray", "Ray64")
                .replace("Plane", "Plane64")
                .replace("Aabb", "Aabb64")
                .replace("Sphere", "Sphere64")
                .replace("Frustum", "Frustum64")
                .replace("f32", "f64")
                .replace("F32_", "F64_"),
        );
    }

    fn camera(&mut self) {
        self.0.push_str(include_str!("../std_math_camera.tn"));
        let source = include_str!("../std_math_projection.tn");
        self.0.push_str(source);
        self.0.push_str(
            &source
                .replace("Perspective", "Perspective64")
                .replace("Orthographic", "Orthographic64")
                .replace("Viewport", "Viewport64")
                .replace("f32", "f64")
                .replace("PI_F32", "PI")
                .replace("F32_", "F64_"),
        );
        for op in [
            "look_at",
            "perspective",
            "orthographic",
            "project",
            "unproject",
        ] {
            writeln!(
                self.0,
                "export function {op} = overload {{ {op}_f32, {op}_f64 }};"
            )
            .unwrap();
        }
    }

    fn checked(&mut self) {
        for (name, op, signed, unsigned) in [
            (
                "checked_add",
                "+",
                "if (b > 0) { if (a > high - b) { return none; } }
                 if (b < 0) { if (a < low - b) { return none; } }",
                "if (a > high - b) { return none; }",
            ),
            (
                "checked_sub",
                "-",
                "if (b > 0) { if (a < low + b) { return none; } }
                 if (b < 0) { if (a > high + b) { return none; } }",
                "if (a < b) { return none; }",
            ),
            // None of the bounds checks divide MIN by -1.
            (
                "checked_mul",
                "*",
                "if (a > 0) {
                     if (b > high / a || b < low / a) { return none; }
                 } else if (a < 0) {
                     if (b > 0) { if (a < low / b) { return none; } }
                     if (b < 0) { if (a < high / b) { return none; } }
                 }",
                "if (a != 0) { if (b > high / a) { return none; } }",
            ),
            (
                "checked_div",
                "/",
                "if (b == 0 || (a == low && b == -1)) { return none; }",
                "if (b == 0) { return none; }",
            ),
            (
                "checked_rem",
                "%",
                "if (b == 0 || (a == low && b == -1)) { return none; }",
                "if (b == 0) { return none; }",
            ),
        ] {
            let checked = |test: &str| {
                let bounds = if test.contains("low") || test.contains("high") {
                    "$bounds"
                } else {
                    ""
                };
                format!("{bounds}    {test}\n    return a {op} b;")
            };
            self.operation(
                name,
                "a: T, b: T",
                "T?",
                &checked(signed),
                &checked(unsigned),
            );
        }
        self.same(
            "checked_neg",
            "a: T",
            "T?",
            "    return checked_sub_T(0, a);",
        );
        self.operation(
            "checked_abs",
            "a: T",
            "T?",
            "$bounds    if (a == low) { return none; }\n    return abs(a);",
            "    return a;",
        );
    }

    fn same(&mut self, name: &str, params: &str, result: &str, body: &str) {
        self.operation(name, params, result, body, body);
    }

    fn wrapping(&mut self) {
        self.same(
            "wrapping_sub",
            "a: T, b: T",
            "T",
            "    return wrapping_add(a, wrapping_add(~b, 1));",
        );
        self.same(
            "wrapping_neg",
            "a: T",
            "T",
            "    return wrapping_sub_T(0, a);",
        );
        self.operation(
            "wrapping_abs",
            "a: T",
            "T",
            "    if (a < 0) { return wrapping_neg_T(a); }\n    return a;",
            "    return a;",
        );
        self.operation(
            "wrapping_div",
            "a: T, b: T",
            "T",
            "    if (b == -1) { return wrapping_neg_T(a); }\n    return a / b;",
            "    return a / b;",
        );
        self.operation(
            "wrapping_rem",
            "a: T, b: T",
            "T",
            "    if (b == -1) { return 0; }\n    return a % b;",
            "    return a % b;",
        );
    }

    fn saturation(&mut self) {
        self.operation(
            "saturating_mul",
            "a: T, b: T",
            "T",
            "$bounds    let product = try checked_mul_T(a, b) else {
                if ((a < 0) != (b < 0)) { return low; }
                return high;
            };
            return product;",
            "$bounds    return checked_mul_T(a, b) ?? high;",
        );
        self.operation(
            "saturating_neg",
            "a: T",
            "T",
            "    let zero: T = 0;\n    return saturating_sub(zero, a);",
            "    return 0;",
        );
        self.operation(
            "saturating_abs",
            "a: T",
            "T",
            "    if (a < 0) { return saturating_neg_T(a); }\n    return a;",
            "    return a;",
        );
        self.operation(
            "saturating_div",
            "a: T, b: T",
            "T",
            "    if (b == -1) { return saturating_neg_T(a); }\n    return a / b;",
            "    return a / b;",
        );
    }

    fn euclidean(&mut self) {
        self.operation(
            "div_euclid",
            "a: T, b: T",
            "T",
            "    let q = a / b;
                 if (a % b < 0) {
                     if (b > 0) { return q - 1; }
                     return q + 1;
                 }
                 return q;",
            "    return a / b;",
        );
        // Subtract a negative divisor directly: abs(MIN) is unrepresentable.
        self.operation(
            "rem_euclid",
            "a: T, b: T",
            "T",
            "    let r = a % b;
                 if (r >= 0) { return r; }
                 if (b < 0) { return r - b; }
                 return r + b;",
            "    return a % b;",
        );
        self.same(
            "div_ceil",
            "a: T, b: T",
            "T",
            "    let q = a / b;
                 if (a % b != 0 && (a < 0) == (b < 0)) { return q + 1; }
                 return q;",
        );
        for name in ["div_euclid", "rem_euclid", "div_ceil"] {
            let call = format!("return {name}_T(a, b);");
            self.operation(&format!("checked_{name}"), "a: T, b: T", "T?",
                &format!("$bounds    if (b == 0 || (a == low && b == -1)) {{ return none; }}\n    {call}"),
                &format!("    if (b == 0) {{ return none; }}\n    {call}"));
        }
    }

    fn number_theory(&mut self) {
        self.operation(
            "unsigned_abs",
            "a: T",
            "$unsigned",
            "    return wrapping_cast<$unsigned>(wrapping_abs_T(a));",
            "    return a;",
        );
        self.same(
            "gcd",
            "a: T, b: T",
            "$unsigned",
            "    let x = unsigned_abs_T(a);
                 let y = unsigned_abs_T(b);
                 while (y != 0) {
                     let r = x % y;
                     x = y;
                     y = r;
                 }
                 return x;",
        );
        // Divide before multiplying, so an overflowing intermediate never
        // rejects a representable result.
        for (name, result, product) in [
            ("lcm", "$unsigned", "x * y"),
            ("checked_lcm", "$unsigned?", "checked_mul_$unsigned(x, y)"),
        ] {
            self.same(
                name,
                "a: T, b: T",
                result,
                &format!(
                    "    if (a == 0 || b == 0) {{ return 0; }}
                     let x = unsigned_abs_T(a) / gcd_T(a, b);
                     let y = unsigned_abs_T(b);
                     return {product};"
                ),
            );
        }
    }

    fn bits(&mut self) {
        // Zero-extend the original bit pattern, including for signed inputs.
        let input = "    let bits = wrapping_cast<u64>(wrapping_cast<$unsigned>(a));";
        let width = "wrapping_cast<u32>(size_of<T>() * 8)";
        for (name, expr) in [
            ("count_ones", "tn_math_popcount(bits)"),
            ("count_zeros", "width - tn_math_popcount(bits)"),
            ("leading_zeros", "tn_math_clz(bits) - (64 - width)"),
            ("trailing_zeros", "min(width, tn_math_ctz(bits))"),
            (
                "reverse_bits",
                "wrapping_cast<T>(tn_math_reverse(bits, width))",
            ),
            ("swap_bytes", "wrapping_cast<T>(tn_math_swap(bits, width))"),
            (
                "rotate_left",
                "wrapping_cast<T>(tn_math_rotate(bits, width, count))",
            ),
            (
                "rotate_right",
                "wrapping_cast<T>(tn_math_rotate(bits, width, width - count % width))",
            ),
        ] {
            let params = if name.starts_with("rotate") {
                "a: T, count: u32"
            } else {
                "a: T"
            };
            let result = if expr.starts_with("wrapping_cast") {
                "T"
            } else {
                "u32"
            };
            let body = if name == "count_ones" {
                format!("{input}\n    return {expr};")
            } else {
                format!("{input}\n    let width = {width};\n    return {expr};")
            };
            self.emit(name, params, result, "trusted ", &body, &body);
        }
    }
}

// Widen before inversion and only narrow the transformed normal. An
// intermediate inverse may exceed f32 even when the result fits.
fn normal_body(scalar: &str, n: usize) -> String {
    let linear = matrix_input(scalar, n);
    let mut lanes = vec!["0.0".to_owned(); 4];
    for (i, lane) in lanes.iter_mut().take(n).enumerate() {
        *lane = if scalar == "f32" {
            format!("round_cast<f64>(v[{i}])")
        } else {
            format!("v[{i}]")
        };
    }
    let input = lanes.join(", ");
    let mut body = format!("    let result = try matrix_normal({linear}, vec<f64, 4>({input}), {n}) else {{ return none; }};\n");
    if scalar == "f32" {
        body.push_str("    if (matrix_peak(result) > round_cast<f64>(F32_MAX)) { return none; }\n");
        let output = (0..n)
            .map(|i| format!("round_cast<f32>(result[{i}])"))
            .collect::<Vec<_>>()
            .join(", ");
        write!(body, "    return vec<f32, {n}>({output});").unwrap();
    } else {
        write!(body, "    return result.{};", &"xyz"[..n]).unwrap();
    }
    body
}

fn matrix_input(scalar: &str, n: usize) -> String {
    if scalar == "f64" && n == 4 {
        return "m".to_owned();
    }
    let mut lanes = Vec::new();
    for c in 0..4 {
        for r in 0..4 {
            lanes.push(if c >= n || r >= n {
                "0.0".to_owned()
            } else if scalar == "f32" {
                format!("round_cast<f64>(m[{c}][{r}])")
            } else {
                format!("m[{c}][{r}]")
            });
        }
    }
    format!("mat<f64, 4, 4>({})", lanes.join(", "))
}

fn matrix_output(scalar: &str, n: usize) -> String {
    if scalar == "f64" && n == 4 {
        return "return result;".to_owned();
    }
    let mut body = String::new();
    let mut lanes = Vec::new();
    for c in 0..n {
        if scalar == "f32" {
            writeln!(
                body,
                "if (matrix_peak(result[{c}]) > round_cast<f64>(F32_MAX)) {{ return none; }}"
            )
            .unwrap();
        }
        for r in 0..n {
            lanes.push(if scalar == "f32" {
                format!("round_cast<f32>(result[{c}][{r}])")
            } else {
                format!("result[{c}][{r}]")
            });
        }
    }
    write!(
        body,
        "return mat<{scalar}, {n}, {n}>({});",
        lanes.join(", ")
    )
    .unwrap();
    body
}

pub(super) fn source() -> String {
    let mut module = Module(include_str!("../std_math.tn").to_owned());
    module.checked();
    module.wrapping();
    module.saturation();
    module.euclidean();
    module.number_theory();
    module.bits();
    module.component_math();
    module.movement();
    module.faceforward();
    module.surfaces();
    module.matrices();
    module.transforms();
    module.rotations_and_transforms();
    module.camera();
    module.geometry();
    module.0
}
