// These probes compile the hosted-thread trampoline with clang -Werror.
// Older releases do not recognize the callback cast warning group.
#if __has_warning("-Wcast-function-type-mismatch")
#pragma clang diagnostic ignored "-Wcast-function-type-mismatch"
#endif
