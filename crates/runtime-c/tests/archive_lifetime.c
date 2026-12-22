/* Link this translation unit in place of the archive fragment for
 * crates/driver/tests/phase63_archive.tn only. The fixture runs serially. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <stdio.h>
#include "../src/archive_prefix.inc"
#include "../../../third_party/zlib/inflate.inc"

#define tn_archive_open  tn_archive_lifetime_real_open
#define tn_archive_close tn_archive_lifetime_real_close
/* This fixture links only the gzip path of the public dispatcher. */
#define tn_archive_step tn_codec_step
#define tn_archive_scratch tn_codec_scratch
#include "../src/archive.c"
#include "../src/zip_fs.c"
#include "../src/zip.c"
#include "../src/tar.c"
#include "../src/fastlanes.c"
#include "../src/alp.c"
#include "../src/columns.c"
#include "../src/fsst.c"
#undef tn_archive_open
#undef tn_archive_close

/* E = encode, D = decode. Pre-cancelled and already-expired calls must
 * return before opening a codec. Update this trace with the fixture. */
static const char expected_modes[] =
    "DDDDED" /* byte cases and round trip */
    "ED"     /* successful streaming round trip */
    "EEED"   /* T9 read, short write, final write, deadline during write */
    "DEE";   /* destination failure, source failure, zero write */

static uintptr_t live_handle;
static unsigned opens, closes, encoders, decoders;

static void lifetime_fail(const char *reason) {
    fprintf(stderr, "archive_lifetime: %s (opens=%u closes=%u encoders=%u "
            "decoders=%u live=%d)\n", reason, opens, closes, encoders,
            decoders, live_handle != 0);
    fflush(stderr);
    abort();
}

static void lifetime_verify(void) {
    if (live_handle || closes != opens)
        lifetime_fail("unclosed codec");
    if (opens != sizeof expected_modes - 1 || encoders != 7 || decoders != 8)
        lifetime_fail("unexpected fixture counts");
}

uintptr_t tn_codec_open(int32_t encode, uint64_t output, uint64_t memory) {
    if (!opens && atexit(lifetime_verify) != 0)
        lifetime_fail("cannot register exit check");
    if (live_handle)
        lifetime_fail("previous codec still live at next open");
    if (opens >= sizeof expected_modes - 1 ||
        expected_modes[opens] != (encode ? 'E' : 'D'))
        lifetime_fail("unexpected codec open");
    live_handle = tn_archive_lifetime_real_open(encode, output, memory);
    if (!live_handle)
        lifetime_fail("unexpected allocation failure");
    ++opens;
    if (encode) ++encoders;
    else ++decoders;
    return live_handle;
}

void tn_codec_close(uintptr_t handle) {
    if (!handle || handle != live_handle)
        lifetime_fail("duplicate or unknown close");
    tn_archive_lifetime_real_close(handle);
    live_handle = 0;
    ++closes;
}
