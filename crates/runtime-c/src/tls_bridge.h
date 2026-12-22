#ifndef TN_TLS_BRIDGE_H
#define TN_TLS_BRIDGE_H
#include <stdint.h>
#include <stddef.h>
/* Trusted ABI: handles are owning native addresses, bytes are borrowed ONLY for
 * the duration of a call. Caller serializes each handle and releases exactly once.
 * Constructors/clones return a positive handle or a negative TlsConfigError:
 * -1 InvalidInput, -2 InvalidCertificate, -3 InvalidPrivateKey, -4 KeyMismatch,
 * -5 Unsupported, -6 ResourceLimit, -7 EntropyUnavailable, -8 Provider.
 * Config constructors BORROW roots/identity and retain an immutable native snapshot.
 * DER vectors use repeated [u32 big-endian length, certificate bytes], no padding.
 * ALPN uses repeated [u8 length, protocol bytes], no outer length prefix.
 */
/* Fixed time validation excludes this sentinel. Config constructors accept it
 * to request one system time snapshot per context. */
#define TN_TLS_SYSTEM_CLOCK (-INT64_C(1))
int64_t tn_tls_time_check(int64_t seconds);
int64_t tn_tls_trust_system(void);
int64_t tn_tls_trust_require_crls(int64_t trust, uintptr_t input, size_t length);
int64_t tn_tls_trust_new(int64_t pem, uintptr_t bytes, uintptr_t length);
int64_t tn_tls_identity_new(int64_t pem, uintptr_t chain, uintptr_t chain_len,
                          uintptr_t key, uintptr_t key_len);
int64_t tn_tls_clone(int64_t handle);
void tn_tls_release(int64_t handle);
int64_t tn_tls_client_config(int64_t roots, uintptr_t name, uintptr_t name_len,
                             int64_t seconds, uintptr_t alpn, uintptr_t alpn_len);
int64_t tn_tls_server_config(int64_t identity, int64_t seconds,
                             uintptr_t alpn, uintptr_t alpn_len);
/* Context creation borrows config; context retains its own immutable snapshot.
 * Returns handle or STREAM error. Native stream codes follow TlsError order:
 * -1 InvalidInput, -2 InvalidState, -3 TimedOut, -4 Cancelled,
 * -5 CertificateInvalid, -6 UntrustedIssuer, -7 NameMismatch, -8 Expired,
 * -9 NotYetValid, -10 UnrecognizedName, -11 NoApplicationProtocol,
 * -12 ProtocolError, -13 UnexpectedEof, -14 EntropyUnavailable,
 * -15 ResourceLimit, -16 RESERVED Transport (never returned), -17 Provider.
 */
int64_t tn_tls_client_config_ip(int64_t roots, uintptr_t ip, uintptr_t ip_len, int64_t seconds, uintptr_t alpn, uintptr_t alpn_len, int64_t identity, int64_t resume);
int64_t tn_tls_client_config_options(int64_t roots, uintptr_t name, uintptr_t name_len, int64_t seconds, uintptr_t alpn, uintptr_t alpn_len, int64_t identity, int64_t resume);
/* Routing records contain [name address, name size, identity, client roots], as
 * uintptr_t words. The constructor copies names and retains materials. */
int64_t tn_tls_server_slot_new(int64_t config);
int64_t tn_tls_server_slot_replace(int64_t slot, int64_t config);
int64_t tn_tls_server_slot_snapshot(int64_t slot);
int64_t tn_tls_server_config_routed(int64_t identity, int64_t seconds, uintptr_t alpn,
    uintptr_t alpn_len, int64_t roots, int64_t resume, uintptr_t routes, size_t count);
int64_t tn_tls_server_config_options(int64_t identity, int64_t seconds, uintptr_t alpn, uintptr_t alpn_len, int64_t roots, int64_t resume);
int64_t tn_tls_session_reused(int64_t context);
int64_t tn_tls_context_new(int64_t config);
/* Bind the next synchronous operation's native-only stop scope. token is a
 * borrowed native CancelToken handle (0 = unset), held alive through that call.
 * absolute_ns is the original monotonic Deadline nanos (-1 = never).
 * Returns 0 or stream error. Each operation return clears the borrowed scope.
 */
int64_t tn_tls_set_budget(int64_t context, int64_t token, int64_t absolute_ns);
/* Each step does bounded synchronous work. 0 DONE, 1 NEED_INPUT,
 * 2 NEED_OUTPUT, 3 AGAIN (budget checkpoint; no transport I/O required),
 * negative = fatal stream error. Wrapper checks token/deadline before/after
 * EVERY step, including AGAIN and DONE, and drains output before publication.
 * Retry the SAME operation until DONE. For write, only the first call copies
 * at most 16384 plaintext bytes; retry arguments are ignored. result_count
 * reports authenticated plaintext progress, including short writes.
 */
int64_t tn_tls_handshake(int64_t context);
int64_t tn_tls_read(int64_t context, uintptr_t maximum);
int64_t tn_tls_write(int64_t context, uintptr_t bytes, uintptr_t length);
int64_t tn_tls_shutdown(int64_t context);
int64_t tn_tls_result_count(int64_t context);
/* Feed copies ciphertext, returns accepted count (short accepted), or error.
 * eof marks raw input EOF AFTER all fed bytes. Poison on transport/budget stops.
 */
int64_t tn_tls_feed(int64_t context, uintptr_t bytes, uintptr_t length);
void tn_tls_eof(int64_t context);
void tn_tls_poison(int64_t context);
int64_t tn_tls_output_count(int64_t context);
int64_t tn_tls_output_copy(int64_t context, uintptr_t bytes, uintptr_t maximum);
/* Output copy consumes copied ciphertext. Read copy consumes native plaintext. */
int64_t tn_tls_read_copy(int64_t context, uintptr_t bytes, uintptr_t maximum);
int64_t tn_tls_alpn_count(int64_t context);
int64_t tn_tls_alpn_copy(int64_t context, uintptr_t bytes, uintptr_t maximum);
int64_t tn_tls_last_code(void);
/* Verification time is bound per native X509 context before path selection. */
#endif

