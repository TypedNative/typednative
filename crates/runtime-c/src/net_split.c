/* Phase 51 rev40: one connection, two owning directions. No socket duplication or helper thread. */
int64_t tn_net_split(int64_t handle) {
    tn_net* n = (tn_net*)(intptr_t)handle;
    if (n->split || __atomic_load_n(&n->refs, __ATOMIC_ACQUIRE) != 1) return -NE_STATE;
#ifdef _WIN32
    WSAEVENT read_event = WSACreateEvent(), write_event; int error;
    if (read_event == WSA_INVALID_EVENT) return tn_net_fail(tn_net_err());
    write_event = WSACreateEvent();
    if (write_event == WSA_INVALID_EVENT) { error = tn_net_err(); WSACloseEvent(read_event); return tn_net_fail(error); }
    if (WSAEventSelect(n->s, n->ev, FD_READ | FD_WRITE | FD_CLOSE) != 0) {
        error = tn_net_err(); WSACloseEvent(read_event); WSACloseEvent(write_event); return tn_net_fail(error);
    }
    n->read_event = read_event; n->write_event = write_event;
#endif
    n->split = 1; __atomic_store_n(&n->refs, 2, __ATOMIC_RELEASE); return 0;
}
int64_t tn_net_close_half(int64_t handle, int64_t writing) {
    tn_net* n = (tn_net*)(intptr_t)handle;
    int64_t result = 0;
    if (writing) result = tn_net_shutdown_write(handle);
    if (__atomic_fetch_sub(&n->refs, 1, __ATOMIC_ACQ_REL) == 1) {
        int error = tn_net_dispose(n);
        if (!result && error) result = tn_net_fail(error);
    }
    return result;
}
