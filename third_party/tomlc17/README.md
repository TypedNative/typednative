# tomlc17

Vendored from [cktan/tomlc17 at 93f6a3e](https://github.com/cktan/tomlc17/tree/93f6a3eedeaeba594cd6b8831222e1e036823142) under the accompanying MIT license.

The TypedNative patch carries parser errors as structured line and byte-column fields, retains the start of quoted tokens for diagnostics, and allows the C source to be embedded after its header. TypedNative copies the tree into its own values and frees the vendor result before returning.

The embedded timestamp field is `nsec`. The scanner retains nine fractional digits and rejects nonzero digits beyond nanosecond precision.
