fn main() {
    println!("cargo:rerun-if-changed=src/zstd.c");
    println!("cargo:rerun-if-changed=../../third_party/zstd/zstd.inc");
    cc::Build::new()
        .file("src/zstd.c")
        .warnings(false)
        .opt_level(2)
        .compile("sdk_zstd");
}
