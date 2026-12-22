/* Internal handles are move-only and thread-bound. Callers must never reuse a
   released handle; all live-handle state errors terminate rather than corrupt it. */
typedef struct tn_async_scope {
    struct tn_async_scope* parent;
    size_t children, refs;
    int closed;
} tn_async_scope;
typedef struct tn_async_task {
    tn_async_spec spec;
    void* data;
    void* output;
    tn_async_root roots[2];
    tn_async_scope* lexical;
    tn_async_scope* owner;
    struct tn_async_task* next;
    struct tn_async_task* parent;
    struct tn_async_task* dependency;
    int running, ready, taken, destroying, queued, blocked;
} tn_async_task;
static _Thread_local tn_async_scope* tn_async_current;
static _Thread_local tn_async_task* tn_async_head;
static _Thread_local tn_async_task* tn_async_tail;
static _Thread_local tn_async_task* tn_async_running;

static void tn_async_fail(const char* why) {
    fprintf(stderr, "typednative: async: %s\n", why);
    abort();
}
static void* tn_async_alloc(size_t n, size_t a) {
    if (!a || (a & (a - 1)) || a > SIZE_MAX - sizeof(void*) ||
        (n ? n : 1) > SIZE_MAX - a - sizeof(void*))
        tn_async_fail("invalid layout");
    /* The system allocator's base-pointer prefix must itself be aligned. */
    if (a < _Alignof(void*)) a = _Alignof(void*);
    if ((n ? n : 1) > SIZE_MAX - a - sizeof(void*)) tn_async_fail("layout overflow");
    void* p = tn_system_alloc(n, a);
    if (!p) tn_async_fail("out of memory");
    memset(p, 0, n ? n : 1);
    return p;
}
static tn_async_task* tn_async_live(uintptr_t h) {
    if (!h) tn_async_fail("null task");
    tn_async_task* t = (tn_async_task*)h;
    if (t->destroying) tn_async_fail("task is being destroyed");
    return t;
}
static void tn_async_scope_hold(tn_async_scope* s) {
    if (!s) return;
    if (s->refs == SIZE_MAX) tn_async_fail("scope reference overflow");
    s->refs++;
}
static void tn_async_scope_drop(tn_async_scope* s) {
    while (s && --s->refs == 0) {
        tn_async_scope* parent = s->parent;
        tn_system_free(s, 0);
        s = parent;
    }
}
static void tn_async_set_lexical(tn_async_task* t, tn_async_scope* s) {
    tn_async_scope_hold(s);
    tn_async_scope_drop(t->lexical);
    t->lexical = s;
}
uintptr_t tn_async_new(const tn_async_spec* spec) {
    if (!spec || !spec->resume || !spec->destroy) tn_async_fail("invalid callbacks");
    tn_async_task* t = tn_async_alloc(sizeof(*t), _Alignof(tn_async_task));
    t->spec = *spec;
    t->data = tn_async_alloc(spec->data_size, spec->data_align);
    t->output = tn_async_alloc(spec->output_size, spec->output_align);
    tn_async_set_lexical(t, tn_async_current);
    t->roots[0] = (tn_async_root){t->data, spec->data_size, spec->data_desc, 0};
    t->roots[1] = (tn_async_root){t->output, spec->output_size, spec->output_desc, 0};
    tn_async_root_add(&t->roots[0]);
    tn_async_root_add(&t->roots[1]);
    return (uintptr_t)t;
}
void* tn_async_data(uintptr_t h) { return tn_async_live(h)->data; }
void* tn_async_output(uintptr_t h) { return tn_async_live(h)->output; }
static void tn_async_enqueue(tn_async_task* t) {
    /* A scope join in a destructor can harvest the task's pending I/O. */
    if (t->queued || t->running || t->blocked || t->destroying) return;
    t->queued = 1;
    t->next = 0;
    if (tn_async_tail) tn_async_tail->next = t; else tn_async_head = t;
    tn_async_tail = t;
}
static void tn_async_unqueue(tn_async_task* t) {
    if (!t->queued) return;
    tn_async_task* prev = 0;
    tn_async_task* p = tn_async_head;
    while (p && p != t) { prev = p; p = p->next; }
    if (!p) tn_async_fail("queue corruption");
    if (prev) prev->next = t->next; else tn_async_head = t->next;
    if (tn_async_tail == t) tn_async_tail = prev;
    t->queued = 0;
    t->next = 0;
}
uintptr_t tn_async_current_task(void) { return (uintptr_t)tn_async_running; }
void tn_async_block_task(uintptr_t h) { tn_async_live(h)->blocked = 1; }
void tn_async_wake_task(uintptr_t h) {
    tn_async_task* t = tn_async_live(h);
    while (t) {
        t->blocked = 0;
        if (!t->parent) { tn_async_enqueue(t); return; }
        t = t->parent;
    }
}
static void tn_async_link_parent(tn_async_task* parent, tn_async_task* child) {
    if (!parent) return;
    if (child->parent && child->parent != parent) tn_async_fail("multiple task waiters");
    if (parent->dependency && parent->dependency != child) tn_async_fail("multiple pending children");
    parent->dependency = child;
    child->parent = parent;
    if (child->blocked) parent->blocked = 1;
}
static void tn_async_unlink_parent(tn_async_task* child) {
    if (child->parent && child->parent->dependency == child) child->parent->dependency = 0;
    child->parent = 0;
}
int64_t tn_async_step(uintptr_t h) {
    tn_async_task* t = tn_async_live(h);
    tn_async_task* parent = tn_async_running;
    if (t->running || t->taken) tn_async_fail("invalid poll");
    if (t->ready) { tn_async_unlink_parent(t); return 1; }
    if (t->blocked) { tn_async_link_parent(parent, t); return 0; }
    tn_async_unqueue(t);
    t->running = 1;
    tn_async_scope* saved = tn_async_current;
    tn_async_current = t->lexical;
    tn_async_running = t;
    int64_t ready = t->spec.resume(t->data, t->output);
    tn_async_running = parent;
    tn_async_set_lexical(t, tn_async_current);
    tn_async_current = saved;
    t->running = 0;
    if (ready != 0 && ready != 1) tn_async_fail("invalid poll result");
    t->ready = (int)ready;
    if (ready) tn_async_unlink_parent(t); else tn_async_link_parent(parent, t);
    return ready;
}

void tn_async_release(uintptr_t h) {
    tn_async_task* t = tn_async_live(h);
    if (t->running || t->owner) tn_async_fail("release of running or scope-owned task");
    tn_async_unqueue(t);
    t->destroying = 1;
    tn_async_unlink_parent(t);
    tn_async_scope* saved = tn_async_current;
    tn_async_current = t->lexical;
    t->spec.destroy(t->data, t->output, t->taken ? 2 : t->ready ? 1 : 0);
    tn_async_current = saved;
    if (t->dependency) tn_async_unlink_parent(t->dependency);
    /* User Drop above may collect. No safepoint is permitted from removal
       through the frees and return, including the taken-output move boundary. */
    tn_async_root_remove(&t->roots[1]);
    tn_async_root_remove(&t->roots[0]);
    tn_async_scope_drop(t->lexical);
    tn_system_free(t->output, 0);
    tn_system_free(t->data, 0);
    tn_system_free(t, 0);
}
static void tn_async_tick(void) {
    tn_async_io_harvest(0);
    if (!tn_async_head) {
        if (!tn_async_io_pending()) tn_async_fail("no runnable task");
        tn_async_io_harvest(1);
        if (!tn_async_head) return;
    }
    tn_async_task* t = tn_async_head;
    tn_async_unqueue(t);
    /* A nested synchronous driver polls its own roots, not its running caller. */
    tn_async_task* saved = tn_async_running;
    tn_async_running = 0;
    int64_t ready = tn_async_step((uintptr_t)t);
    tn_async_running = saved;
    if (!ready) { tn_async_enqueue(t); return; }
    if (t->owner) {
        tn_async_scope* owner = t->owner;
        t->owner = 0;
        tn_async_release((uintptr_t)t);
        owner->children--;
    }
}

void tn_async_run(uintptr_t h) {
    tn_async_task* t = tn_async_live(h);
    if (t->running || t->owner || t->taken) tn_async_fail("invalid drive");
    if (!t->ready) tn_async_enqueue(t);
    while (!t->ready) tn_async_tick();
}
void* tn_async_take(uintptr_t h) {
    tn_async_task* t = tn_async_live(h);
    if (!t->ready || t->running || t->taken || t->owner) tn_async_fail("invalid take");
    t->taken = 1;
    return t->output;
}
uintptr_t tn_async_scope_enter(void) {
    tn_async_scope* s = tn_async_alloc(sizeof(*s), _Alignof(tn_async_scope));
    s->refs = 1;
    s->parent = tn_async_current;
    tn_async_scope_hold(s->parent);
    tn_async_current = s;
    return (uintptr_t)s;
}
void tn_async_scope_leave(uintptr_t h) {
    tn_async_scope* s = (tn_async_scope*)h;
    if (!s || s->closed || tn_async_current != s) tn_async_fail("invalid scope leave");
    while (s->children) tn_async_tick();
    s->closed = 1;
    tn_async_current = s->parent;
    tn_async_scope_drop(s);
}
void tn_async_spawn(uintptr_t h) {
    tn_async_task* t = tn_async_live(h);
    if (!tn_async_current || tn_async_current->closed || t->owner || t->running || t->taken || t->queued)
        tn_async_fail("invalid spawn");
    if (tn_async_current->children == SIZE_MAX) tn_async_fail("child count overflow");
    t->owner = tn_async_current;
    tn_async_set_lexical(t, tn_async_current);
    t->owner->children++;
    /* Completed output remains scope-owned until a driving/join boundary. */
    tn_async_enqueue(t);
}
static int64_t tn_async_yield_resume(void* data, void* output) {
    (void)output;
    unsigned char* state = data;
    if (!*state) { *state = 1; return 0; }
    return 1;
}
static void tn_async_yield_destroy(void* data, void* output, int64_t mode) {
    (void)data; (void)output; (void)mode;
}
uintptr_t tn_async_yield_task(void) {
    const tn_async_spec spec = {1, 1, 0, 1, 0, 0, tn_async_yield_resume, tn_async_yield_destroy};
    return tn_async_new(&spec);
}
