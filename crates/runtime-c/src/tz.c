/* Phase 58 section 2.6: the zone evaluator over the tables of tzdata_generated.c. It mirrors
   offset_at/footer_offset of scripts/gen_tzdata.py, which the cross-check compares with zic. The
   fragment is linked only into a program that reaches a tn_tz_* entry. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <stdio.h>
#include <unistd.h>
#endif

#define TN_TZ_MAX_RULES 8

static int64_t tn_tz_floor_div(int64_t a, int64_t b) {
    int64_t q = a / b;
    return (a % b != 0 && ((a < 0) != (b < 0))) ? q - 1 : q;
}

static int64_t tn_tz_floor_mod(int64_t a, int64_t b) {
    return a - tn_tz_floor_div(a, b) * b;
}

static int64_t tn_tz_days_from_civil(int64_t y, int64_t m, int64_t d) {
    y -= m <= 2;
    int64_t era = tn_tz_floor_div(y, 400);
    int64_t yoe = y - era * 400;
    int64_t doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    int64_t doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
}

static int64_t tn_tz_year_of(int64_t seconds) {
    int64_t z = tn_tz_floor_div(seconds, 86400) + 719468;
    int64_t era = tn_tz_floor_div(z, 146097);
    int64_t doe = z - era * 146097;
    int64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int64_t y = yoe + era * 400;
    int64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    int64_t mp = (5 * doy + 2) / 153;
    int64_t m = mp < 10 ? mp + 3 : mp - 9;
    return y + (m <= 2);
}

/* Day kinds: 0 fixed, 1 last weekday, 2 weekday >= day, 3 weekday <= day. */
static int64_t tn_tz_day_number(int64_t year, int64_t month, const int32_t* rule) {
    int64_t kind = rule[1], wday = rule[2], day = rule[3];
    if (kind == 0) {
        return tn_tz_days_from_civil(year, month, day);
    }
    if (kind == 1) {
        int64_t next = tn_tz_days_from_civil(year + (month == 12), month == 12 ? 1 : month + 1, 1);
        int64_t last = next - 1;
        return last - tn_tz_floor_mod(last + 4 - wday, 7);
    }
    int64_t base = tn_tz_days_from_civil(year, month, day);
    if (kind == 2) {
        return base + tn_tz_floor_mod(wday - (base + 4), 7);
    }
    return base - tn_tz_floor_mod((base + 4) - wday, 7);
}

typedef struct {
    int64_t local;
    int64_t year;
    const int32_t* rule;
} tn_tz_event;

static int64_t tn_tz_footer_offset(const int32_t* zone, int64_t t) {
    int64_t stdoff = zone[3];
    int32_t first = zone[4], count = zone[5];
    if (count > TN_TZ_MAX_RULES) {
        count = TN_TZ_MAX_RULES;
    }
    int64_t year = tn_tz_year_of(t);
    tn_tz_event events[3 * TN_TZ_MAX_RULES];
    int n = 0;
    for (int64_t y = year - 1; y <= year + 1; y++) {
        for (int32_t r = 0; r < count; r++) {
            const int32_t* rule = tn_tzdata_rules[first + r];
            tn_tz_event e;
            e.local = tn_tz_day_number(y, rule[0], rule) * 86400 + rule[4];
            e.year = y;
            e.rule = rule;
            int i = n++;
            while (i > 0 && events[i - 1].local > e.local) {
                events[i] = events[i - 1];
                i--;
            }
            events[i] = e;
        }
    }
    if (n == 0) {
        return stdoff;
    }
    int64_t save = events[n - 1].rule[6];
    int64_t current = save;
    for (int i = 0; i < n; i++) {
        const int32_t* rule = events[i].rule;
        int64_t instant = tn_tz_day_number(events[i].year, rule[0], rule) * 86400 + rule[4];
        if (rule[5] == 1) {
            instant -= stdoff;
        } else if (rule[5] == 0) {
            instant -= stdoff + save;
        }
        if (instant <= t) {
            current = rule[6];
        }
        save = rule[6];
    }
    return stdoff + current;
}

/* Fixed offsets occupy a disjoint range immediately after the IANA table.
   The one-day margin of Timestamp requires |offset| < 24 hours. */
enum { TN_TZ_MAX_MINUTES = 1439, TN_TZ_FIXED_COUNT = 2 * TN_TZ_MAX_MINUTES + 1 };

int64_t tn_tz_fixed_id(int64_t minutes) {
    if (minutes < -TN_TZ_MAX_MINUTES || minutes > TN_TZ_MAX_MINUTES) return -1;
    return tn_tzdata_zone_count + TN_TZ_MAX_MINUTES + minutes;
}

static int tn_tz_fixed(int64_t id) {
    return id >= tn_tzdata_zone_count && id < tn_tzdata_zone_count + TN_TZ_FIXED_COUNT;
}

static int tn_tz_valid(int64_t id) {
    return id >= 0 && id < tn_tzdata_zone_count;
}

/* The UTC offset (seconds) of zone `id` at the instant `utc_seconds`. */
int64_t tn_tz_offset_at(int64_t id, int64_t utc_seconds) {
    if (tn_tz_fixed(id)) return (id - tn_tzdata_zone_count - TN_TZ_MAX_MINUTES) * 60;
    if (!tn_tz_valid(id)) {
        return 0;
    }
    const int32_t* zone = tn_tzdata_zones[id];
    if (zone[5] > 0 && utc_seconds >= tn_tzdata_footer_from[id]) {
        return tn_tz_footer_offset(zone, utc_seconds);
    }
    int64_t lo = 0, hi = zone[2], start = zone[1];
    while (lo < hi) {
        int64_t mid = lo + (hi - lo) / 2;
        if (tn_tzdata_times[start + mid] <= utc_seconds) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    return lo > 0 ? tn_tzdata_offsets[start + lo - 1] : zone[0];
}

/* The zone a name (or link) resolves to, case-sensitively; -1 for an unknown name. */
int64_t tn_tz_lookup(const uint8_t* name, int64_t len) {
    if (len < 0 || (len > 0 && name == NULL)) {
        return -1;
    }
    int64_t lo = 0, hi = tn_tzdata_lookup_count;
    while (lo < hi) {
        int64_t mid = lo + (hi - lo) / 2;
        const char* entry = tn_tzdata_lookup_names[mid];
        int64_t elen = (int64_t)strlen(entry);
        int64_t common = elen < len ? elen : len;
        int cmp = common > 0 ? memcmp(entry, name, (size_t)common) : 0;
        if (cmp == 0) {
            cmp = elen < len ? -1 : (elen > len ? 1 : 0);
        }
        if (cmp == 0) {
            return tn_tzdata_lookup_zones[mid];
        }
        if (cmp < 0) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    return -1;
}

/* The offsets a local (wall-clock) time can have in zone `id`, ordered by ascending instant
   (`local - offset`): count 1 for a plain time, 2 for an overlap. For a gap (count 0) the two
   slots hold the offsets in effect before and after the gap. */
static int64_t tn_tz_local(int64_t id, int64_t local, int64_t slots[2]) {
    int64_t before = tn_tz_offset_at(id, local - 86400);
    int64_t after = tn_tz_offset_at(id, local + 86400);
    int64_t count = 0;
    int64_t found[2];
    int64_t candidates[2] = {before, after};
    for (int i = 0; i < 2; i++) {
        int64_t o = candidates[i];
        if (i == 1 && o == before) {
            break;
        }
        if (tn_tz_offset_at(id, local - o) == o) {
            found[count++] = o;
        }
    }
    if (count == 0) {
        slots[0] = before;
        slots[1] = after;
        return 0;
    }
    if (count == 2 && found[0] < found[1]) {
        int64_t swap = found[0];
        found[0] = found[1];
        found[1] = swap;
    }
    slots[0] = found[0];
    slots[1] = count == 2 ? found[1] : found[0];
    return count;
}

int64_t tn_tz_local_count(int64_t id, int64_t local) {
    int64_t slots[2];
    return tn_tz_local(id, local, slots);
}

/* Slot `k` (0 or 1) of tn_tz_local_count's answer. */
int64_t tn_tz_local_offset(int64_t id, int64_t local, int64_t k) {
    int64_t slots[2];
    tn_tz_local(id, local, slots);
    return slots[k == 0 ? 0 : 1];
}

const uint8_t* tn_tz_name_ptr(int64_t id) {
    if (tn_tz_fixed(id)) {
        /* zone_name returns a process-lifetime string. Publish each label once,
           so looking up a different zone never invalidates an earlier name. */
        static uint8_t names[TN_TZ_FIXED_COUNT][10];
        static unsigned char state[TN_TZ_FIXED_COUNT];
        int slot = (int)(id - tn_tzdata_zone_count);
        unsigned char empty = 0;
        if (__atomic_compare_exchange_n(&state[slot], &empty, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
            int minutes = slot - TN_TZ_MAX_MINUTES;
            int n = abs(minutes);
            uint8_t label[10] = {'U','T','C', minutes < 0 ? '-' : '+',
                '0' + n / 600, '0' + n / 60 % 10, ':', '0' + n % 60 / 10, '0' + n % 10, 0};
            memcpy(names[slot], label, sizeof label);
            __atomic_store_n(&state[slot], 2, __ATOMIC_RELEASE);
        } else {
            while (__atomic_load_n(&state[slot], __ATOMIC_ACQUIRE) != 2) {}
        }
        return names[slot];
    }
    return (const uint8_t*)(tn_tz_valid(id) ? tn_tzdata_zone_names[id] : "");
}

int64_t tn_tz_name_len(int64_t id) {
    return (int64_t)strlen((const char*)tn_tz_name_ptr(id));
}

const uint8_t* tn_tz_version_ptr(void) {
    return (const uint8_t*)tn_tzdata_version;
}

int64_t tn_tz_version_len(void) {
    return (int64_t)strlen(tn_tzdata_version);
}

/* Phase 58 section 2.7 item 1: the process's zone, computed once: `TZ` when it names a known zone
   (a leading `:` is ignored), else the system setting (the `/etc/localtime` link target on POSIX,
   the Windows zone key through CLDR's windowsZones map), else UTC. */
static int64_t tn_tz_utc_id(void) {
    int64_t id = tn_tz_lookup((const uint8_t*)"UTC", 3);
    return id < 0 ? 0 : id;
}

static int64_t tn_tz_lookup_text(const char* name) {
    if (name == NULL) {
        return -1;
    }
    if (name[0] == ':') {
        name++;
    }
    return tn_tz_lookup((const uint8_t*)name, (int64_t)strlen(name));
}

#ifndef _WIN32
/* POSIX: the zone named by the `localtime` link target after `zoneinfo/`, else the first line of the
   `timezone` file (Debian and Ubuntu keep it when `localtime` is a copy instead of a link). */
static int64_t tn_tz_posix_system_id(const char* localtime_path, const char* timezone_path) {
    char target[512];
    ssize_t n = readlink(localtime_path, target, sizeof target - 1);
    if (n > 0) {
        target[n] = 0;
        const char* zone = strstr(target, "zoneinfo/");
        int64_t id = zone == NULL ? -1 : tn_tz_lookup_text(zone + 9);
        if (id >= 0) {
            return id;
        }
    }
    FILE* file = fopen(timezone_path, "r");
    if (file == NULL) {
        return -1;
    }
    char line[256];
    char* got = fgets(line, sizeof line, file);
    fclose(file);
    if (got == NULL) {
        return -1;
    }
    char* start = line;
    while (*start == ' ' || *start == '\t') {
        start++;
    }
    size_t len = strlen(start);
    while (len > 0 && (start[len - 1] == '\n' || start[len - 1] == '\r' || start[len - 1] == ' ' || start[len - 1] == '\t')) {
        start[--len] = 0;
    }
    return len == 0 ? -1 : tn_tz_lookup_text(start);
}
#endif

static int64_t tn_tz_system_id(void) {
#ifdef _WIN32
    DYNAMIC_TIME_ZONE_INFORMATION info;
    if (GetDynamicTimeZoneInformation(&info) == TIME_ZONE_ID_INVALID) {
        return -1;
    }
    char key[128];
    size_t n = 0;
    for (; n + 1 < sizeof key && info.TimeZoneKeyName[n] != 0; n++) {
        WCHAR c = info.TimeZoneKeyName[n];
        if (c > 127) {
            return -1;
        }
        key[n] = (char)c;
    }
    key[n] = 0;
    for (int32_t i = 0; i < tn_tzdata_windows_count; i++) {
        if (strcmp(tn_tzdata_windows_names[i], key) == 0) {
            return tn_tzdata_windows_zones[i];
        }
    }
    return -1;
#else
    return tn_tz_posix_system_id("/etc/localtime", "/etc/timezone");
#endif
}

int64_t tn_tz_local_id(void) {
    static int64_t cached = -1;
    int64_t id = __atomic_load_n(&cached, __ATOMIC_ACQUIRE);
    if (id >= 0) {
        return id;
    }
#ifdef _WIN32
    char tz[256];
    DWORD len = GetEnvironmentVariableA("TZ", tz, sizeof tz);
    id = (len > 0 && len < sizeof tz) ? tn_tz_lookup_text(tz) : -1;
#else
    id = tn_tz_lookup_text(getenv("TZ"));
#endif
    if (id < 0) {
        id = tn_tz_system_id();
    }
    if (id < 0) {
        id = tn_tz_utc_id();
    }
    __atomic_store_n(&cached, id, __ATOMIC_RELEASE);
    return id;
}
