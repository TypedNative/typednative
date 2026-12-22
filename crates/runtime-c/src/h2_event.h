/* One registration per suspended operation. The session lock protects
 * membership. Only the one-shot signal crosses executor threads. */
typedef struct tn_h2_event {
    int64_t signal;
    uintptr_t socket;
    int interest;
    void *stream;
    struct h2_conn *capacity_owner;
    void *lock;
    struct tn_h2_event **head, *next;
} tn_h2_event;
