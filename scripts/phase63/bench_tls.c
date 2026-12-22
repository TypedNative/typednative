/* Phase 63 I9. Build as C11 with the selected OpenSSL 3.5 provider.
 * bench_tls SCALE -> name,iterations,bytes_per_op,total_ns (no header).
 * Both endpoints run on this thread. No network, files or system trust.
 * Full handshakes include fresh SSL objects, BIO setup and verification.
 * Each group uses the same P-256 signing certificate. Only ECDHE changes.
 * Throughput on the last P-256 connection includes encryption, transport, decryption and byte comparison.
 * The test CA, leaf and SSL_CTX objects are created outside the timers. */
#ifndef _WIN32
# define _POSIX_C_SOURCE 200809L
#else
# define WIN32_LEAN_AND_MEAN
# include <windows.h>
#endif
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <openssl/err.h>
#include <openssl/ssl.h>
#include <openssl/x509v3.h>

#define HOST_NAME_TLS "bench.typenative.test"
#define CIPHER_TLS "TLS_AES_128_GCM_SHA256"
enum { BLOCK = 16384, BLOCKS_PER_SCALE = 64, HANDSHAKES_PER_SCALE = 5 };

static void fail(const char *reason)
{
    fprintf(stderr, "bench_tls: %s\n", reason);
    ERR_print_errors_fp(stderr);
    exit(EXIT_FAILURE);
}

#define REQUIRE(expr) do { if (!(expr)) fail(#expr); } while (0)

static uint64_t now_ns(void)
{
#ifdef _WIN32
    static uint64_t frequency;
    LARGE_INTEGER ticks;
    if (!frequency) {
        LARGE_INTEGER hz;
        REQUIRE(QueryPerformanceFrequency(&hz) && hz.QuadPart > 0);
        frequency = (uint64_t)hz.QuadPart;
    }
    REQUIRE(QueryPerformanceCounter(&ticks));
    uint64_t n = (uint64_t)ticks.QuadPart;
    return n / frequency * UINT64_C(1000000000) +
           n % frequency * UINT64_C(1000000000) / frequency;
#else
    struct timespec t;
    REQUIRE(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
#endif
}

static void extension(X509 *cert, int nid, const char *value)
{
    X509_EXTENSION *ext = X509V3_EXT_conf_nid(NULL, NULL, nid, value);
    REQUIRE(ext && X509_add_ext(cert, ext, -1) == 1);
    X509_EXTENSION_free(ext);
}

static X509 *certificate(EVP_PKEY *key, X509 *issuer, EVP_PKEY *signer)
{
    X509 *cert = X509_new();
    REQUIRE(cert && X509_set_version(cert, 2) == 1);
    REQUIRE(ASN1_INTEGER_set(X509_get_serialNumber(cert), issuer ? 2 : 1) == 1);
    REQUIRE(X509_gmtime_adj(X509_getm_notBefore(cert), -3600));
    REQUIRE(X509_gmtime_adj(X509_getm_notAfter(cert), 86400));
    REQUIRE(X509_set_pubkey(cert, key) == 1);
    X509_NAME *subject = X509_get_subject_name(cert);
    const char *cn = issuer ? "TLS benchmark leaf" : "TLS benchmark CA";
    REQUIRE(subject && X509_NAME_add_entry_by_txt(subject, "CN", MBSTRING_ASC,
            (const unsigned char *)cn, -1, -1, 0) == 1);
    REQUIRE(X509_set_issuer_name(cert, issuer ? X509_get_subject_name(issuer) : subject) == 1);
    extension(cert, NID_basic_constraints, issuer ? "critical,CA:FALSE" : "critical,CA:TRUE");
    extension(cert, NID_key_usage, issuer ? "critical,digitalSignature" : "critical,keyCertSign");
    if (issuer) {
        extension(cert, NID_ext_key_usage, "serverAuth");
        extension(cert, NID_subject_alt_name, "DNS:" HOST_NAME_TLS);
    }
    REQUIRE(X509_sign(cert, signer, EVP_sha256()) > 0);
    return cert;
}

/* Match tn_configure_context's non-resuming policy in tls_stream.c. */
static SSL_CTX *context(int server)
{
    SSL_CTX *ctx = SSL_CTX_new(server ? TLS_server_method() : TLS_client_method());
    REQUIRE(ctx);
    REQUIRE(SSL_CTX_set_min_proto_version(ctx, TLS1_3_VERSION));
    REQUIRE(SSL_CTX_set_max_proto_version(ctx, TLS1_3_VERSION));
    REQUIRE(SSL_CTX_set_ciphersuites(ctx, CIPHER_TLS));
    REQUIRE(SSL_CTX_set1_groups_list(ctx, "P-256:P-384"));
    REQUIRE(SSL_CTX_set1_sigalgs_list(ctx,
        "ecdsa_secp256r1_sha256:ecdsa_secp384r1_sha384:rsa_pss_rsae_sha256:"
        "rsa_pss_rsae_sha384:rsa_pss_pss_sha256:rsa_pss_pss_sha384:"
        "rsa_pkcs1_sha256:rsa_pkcs1_sha384"));
    SSL_CTX_set_security_level(ctx, 2);
    SSL_CTX_set_options(ctx, SSL_OP_NO_TICKET | SSL_OP_NO_RENEGOTIATION | SSL_OP_NO_COMPRESSION);
    SSL_CTX_set_session_cache_mode(ctx, SSL_SESS_CACHE_OFF);
    SSL_CTX_set_mode(ctx, SSL_MODE_NO_AUTO_CHAIN);
    REQUIRE(SSL_CTX_set_num_tickets(ctx, 0));
    REQUIRE(SSL_CTX_set_max_early_data(ctx, 0));
    SSL_CTX_set_max_cert_list(ctx, 1048576);
    SSL_CTX_set_verify_depth(ctx, 16);
    if (!server) {
        SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, NULL);
        REQUIRE(SSL_CTX_set_purpose(ctx, X509_PURPOSE_SSL_SERVER));
    }
    return ctx;
}

static void handshake_step(SSL *ssl)
{
    if (SSL_is_init_finished(ssl)) return;
    ERR_clear_error();
    int result = SSL_do_handshake(ssl);
    if (result != 1) {
        int error = SSL_get_error(ssl, result);
        if (error != SSL_ERROR_WANT_READ && error != SSL_ERROR_WANT_WRITE)
            fail("handshake failed");
    }
}

static void connect_pair(SSL *client, SSL *server, int group)
{
    BIO *a = NULL, *b = NULL;
    REQUIRE(BIO_new_bio_pair(&a, 2 * BLOCK, &b, 2 * BLOCK) == 1);
    SSL_set_bio(client, a, a);
    SSL_set_bio(server, b, b);
    SSL_set_connect_state(client);
    SSL_set_accept_state(server);
    SSL_set_hostflags(client, X509_CHECK_FLAG_NEVER_CHECK_SUBJECT |
                              X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
    REQUIRE(SSL_set1_host(client, HOST_NAME_TLS));
    REQUIRE(SSL_set_tlsext_host_name(client, HOST_NAME_TLS));
    for (unsigned round = 0; round < 32; ++round) {
        handshake_step(client);
        handshake_step(server);
        if (SSL_is_init_finished(client) && SSL_is_init_finished(server)) break;
    }
    REQUIRE(SSL_is_init_finished(client) && SSL_is_init_finished(server));
    REQUIRE(!SSL_session_reused(client) && !SSL_session_reused(server));
    REQUIRE(SSL_get_verify_result(client) == X509_V_OK);
    REQUIRE(SSL_get0_peer_certificate(client));
    REQUIRE(sk_X509_num(SSL_get0_verified_chain(client)) == 2);
    REQUIRE(SSL_version(client) == TLS1_3_VERSION);
    REQUIRE(strcmp(SSL_get_cipher_name(client), CIPHER_TLS) == 0);
    REQUIRE(SSL_get_negotiated_group(client) == group);
}

static uint64_t transfer(SSL *client, SSL *server, uint64_t blocks)
{
    unsigned char input[BLOCK], output[BLOCK];
    for (size_t i = 0; i < BLOCK; ++i) input[i] = (unsigned char)(i * 31 + i / 256);
    uint64_t start = now_ns();
    for (uint64_t i = 0; i < blocks; ++i) {
        memcpy(input, &i, sizeof i);
        size_t sent = 0, received = 0;
        REQUIRE(SSL_write_ex(client, input, BLOCK, &sent) == 1 && sent == BLOCK);
        REQUIRE(SSL_read_ex(server, output, BLOCK, &received) == 1 && received == BLOCK);
        REQUIRE(memcmp(input, output, BLOCK) == 0);
    }
    return now_ns() - start;
}

int main(int argc, char **argv)
{
    if (argc != 2 || !argv[1][0]) fail("usage: bench_tls POSITIVE_SCALE");
    uint64_t scale = 0;
    for (const char *p = argv[1]; *p; ++p) {
        unsigned digit = (unsigned)(*p - '0');
        if (digit > 9 || scale > (UINT64_MAX / (BLOCK * BLOCKS_PER_SCALE) - digit) / 10)
            fail("invalid scale");
        scale = scale * 10 + digit;
    }
    if (!scale) fail("scale must be positive");
    const uint64_t handshakes = scale * HANDSHAKES_PER_SCALE;
    const uint64_t blocks = scale * BLOCKS_PER_SCALE;

    REQUIRE(OPENSSL_init_ssl(OPENSSL_INIT_NO_LOAD_CONFIG, NULL));
    SSL_CTX *client_ctx = context(0), *server_ctx = context(1);
    EVP_PKEY *ca_key = EVP_PKEY_Q_keygen(NULL, NULL, "EC", "P-256");
    EVP_PKEY *leaf_key = EVP_PKEY_Q_keygen(NULL, NULL, "EC", "P-256");
    REQUIRE(ca_key && leaf_key);
    X509 *ca = certificate(ca_key, NULL, ca_key);
    X509 *leaf = certificate(leaf_key, ca, ca_key);
    REQUIRE(X509_STORE_add_cert(SSL_CTX_get_cert_store(client_ctx), ca));
    REQUIRE(SSL_CTX_use_certificate(server_ctx, leaf));
    REQUIRE(SSL_CTX_use_PrivateKey(server_ctx, leaf_key));
    REQUIRE(SSL_CTX_check_private_key(server_ctx));
    X509_free(leaf);
    X509_free(ca);
    EVP_PKEY_free(leaf_key);
    EVP_PKEY_free(ca_key);

    const int groups[] = { NID_X9_62_prime256v1, NID_secp384r1 };
    uint64_t handshake_ns[2] = {0, 0}, transfer_ns = 0;
    for (unsigned profile = 0; profile < 2; ++profile) {
        if (profile == 1) {
            /* Offer P-384 first on both sides to avoid a HelloRetryRequest.
             * Reuse the same contexts, trust store and signing identity. */
            REQUIRE(SSL_CTX_set1_groups_list(client_ctx, "P-384:P-256"));
            REQUIRE(SSL_CTX_set1_groups_list(server_ctx, "P-384:P-256"));
        }
        for (uint64_t i = 0; i < handshakes; ++i) {
            uint64_t start = now_ns();
            SSL *client = SSL_new(client_ctx);
            SSL *server = SSL_new(server_ctx);
            REQUIRE(client && server);
            connect_pair(client, server, groups[profile]);
            handshake_ns[profile] += now_ns() - start;
            if (profile == 0 && i + 1 == handshakes)
                transfer_ns = transfer(client, server, blocks);
            SSL_free(client);
            SSL_free(server);
        }
    }
    SSL_CTX_free(client_ctx);
    SSL_CTX_free(server_ctx);
    REQUIRE(handshake_ns[0] && handshake_ns[1] && transfer_ns);
    printf("tls13_handshake,%" PRIu64 ",0,%" PRIu64 "\n", handshakes, handshake_ns[0]);
    printf("tls13_throughput,%" PRIu64 ",%d,%" PRIu64 "\n", blocks, BLOCK, transfer_ns);
    printf("tls13_handshake_p384,%" PRIu64 ",0,%" PRIu64 "\n", handshakes, handshake_ns[1]);
    return fflush(stdout) == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
