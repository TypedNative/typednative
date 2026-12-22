#include <string.h>
#include "csv_scan.c"

int main(void) {
    const uint8_t delimiters[] = {0, ',', ';', '|', '\t'};
    const uint8_t candidates[] = {'"', '\r', '\n', ',', ';', '|', '\t', 0xc3};
    uint8_t data[96];
    memset(data, 'a', sizeof data);
    for (size_t d = 0; d < sizeof delimiters; ++d) {
        const int sep = delimiters[d];
        for (size_t c = 0; c < sizeof candidates; ++c) {
            const int b = candidates[c];
            const int stop = b == '"' || (sep && (b == sep || b == '\r' || b == '\n'));
            for (size_t len = 0; len <= 80; ++len) {
                uint8_t *start = data + (len % 16);
                for (size_t pos = 0; pos <= len; ++pos) {
                    start[pos] = (uint8_t)b;
                    if (tn_csv_field_run(start, len, sep) != (stop ? pos : len)) return 1;
                    start[pos] = 'a';
                }
            }
        }
    }
    return 0;
}
