#!/usr/bin/env python3
"""Build the LLVM Linux bundle for typed JSON and TOML conversions."""

from shutil import copyfile

from linux_matrix import DRIVER, ROOT, build_matrix, options


def main():
    args = options(__doc__)
    sources = [DRIVER / "const_interface_abi.tn", *sorted(DRIVER.glob("*serde*.tn"))]

    sources.extend(DRIVER / f"{name}_cases.tn" for name in
                   ("json", "json_scanner", "json_arena", "json_document", "toml"))

    # Match the driver's package layout for direct imports and the two
    # re-export hops. Helpers are modules, never standalone test programs.
    for name in ("serde_flatten_more.tn", "serde_flatten_complete.tn"):
        source = DRIVER / name
        sources[sources.index(source)] = copyfile(source, args.out / name)
    copyfile(DRIVER / "flatten_model.tn", args.out / "flatten_model.tn")
    for name in ("facade.tn", "bridge.tn"):
        copyfile(DRIVER / "serde_modules" / name, args.out / name)

    build_matrix(args, sources, ROOT / "scripts/serde_linux/run.sh")


if __name__ == "__main__":
    main()
