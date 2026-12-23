struct Guard {
    int *out;
    ~Guard() { *out = 1; }
};

__declspec(noinline) static int guarded(int x, int *released) {
    Guard guard{released};
    if (x < 0) throw x;
    return x;
}

// Only the integer status crosses the C ABI.
extern "C" __declspec(dllexport) int caught(int x) noexcept {
    int released = 0;
    try {
        int result = guarded(x, &released);
        return released ? result : 0;
    } catch (int code) {
        return released ? code : 0;
    }
}
