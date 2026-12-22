/* The public tree owns its data. This handle lives only during conversion. */
void* tn_toml_parse(void* source, uint64_t length) {
    toml_result_t* result = malloc(sizeof(*result));
    if (!result) return NULL;
    if (length >= INT_MAX) {
        *result = (toml_result_t){0};
        snprintf(result->errmsg, sizeof(result->errmsg), "TOML input is too large");
    } else {
        *result = toml_parse(length ? source : "", (int)length);
    }
    return result;
}

void tn_toml_release(void* handle) {
    toml_result_t* result = handle;
    toml_free(*result);
    free(result);
}

void* tn_toml_root(void* handle) {
    toml_result_t* result = handle;
    return result->ok ? &result->toptab : NULL;
}

uint64_t tn_toml_error_line(void* handle) {
    const toml_result_t* result = handle;
    return result->error_line > 0 ? (uint64_t)result->error_line : 1;
}

uint64_t tn_toml_error_column(void* handle) {
    const toml_result_t* result = handle;
    return result->error_column > 0 ? (uint64_t)result->error_column : 1;
}

void* tn_toml_error_text(void* handle) {
    toml_result_t* result = handle;
    return result->errmsg;
}

uint64_t tn_toml_error_length(void* handle) {
    const toml_result_t* result = handle;
    return strlen(result->errmsg);
}

uint64_t tn_toml_line(void* node) {
    int n = ((const toml_datum_t*)node)->lineno;
    return n > 0 ? (uint64_t)n : 0;
}

uint64_t tn_toml_column(void* node) {
    int n = ((const toml_datum_t*)node)->colno;
    return n > 0 ? (uint64_t)n : 0;
}

int32_t tn_toml_kind(void* node) { return ((const toml_datum_t*)node)->type; }
int64_t tn_toml_integer(void* node) { return ((const toml_datum_t*)node)->u.int64; }
double tn_toml_float(void* node) { return ((const toml_datum_t*)node)->u.fp64; }
int32_t tn_toml_bool(void* node) { return ((const toml_datum_t*)node)->u.boolean; }

void* tn_toml_string(void* node) { return (void*)((const toml_datum_t*)node)->u.str.ptr; }
uint64_t tn_toml_string_length(void* node) { return (uint64_t)((const toml_datum_t*)node)->u.str.len; }

uint64_t tn_toml_count(void* node) {
    const toml_datum_t* d = node;
    return (uint64_t)(d->type == TOML_TABLE ? d->u.tab.size : d->u.arr.size);
}

void* tn_toml_child(void* node, uint64_t index) {
    const toml_datum_t* d = node;
    return d->type == TOML_TABLE ? &d->u.tab.value[index] : &d->u.arr.elem[index];
}

void* tn_toml_key(void* node, uint64_t index) {
    return (void*)((const toml_datum_t*)node)->u.tab.key[index];
}

uint64_t tn_toml_key_length(void* node, uint64_t index) {
    return (uint64_t)((const toml_datum_t*)node)->u.tab.len[index];
}

int32_t tn_toml_time_part(void* node, int32_t part) {
    const toml_datum_t* d = node;
    switch (part) {
    case 0: return d->u.ts.year;
    case 1: return d->u.ts.month;
    case 2: return d->u.ts.day;
    case 3: return d->u.ts.hour;
    case 4: return d->u.ts.minute;
    case 5: return d->u.ts.second;
    case 6: return d->u.ts.nsec;
    default: return d->u.ts.tz;
    }
}

/* Formatting uses a caller-owned 128-byte scratch buffer. */
#define TN_TOML_FORMAT_CAP 128

uint64_t tn_toml_format_integer(void* buffer, int64_t value) {
    return (uint64_t)snprintf(buffer, TN_TOML_FORMAT_CAP, "%lld", (long long)value);
}

extern uint64_t tn_format_f64(void* buffer, double value);

uint64_t tn_toml_format_float(void* buffer, double value) {
    return tn_format_f64(buffer, value);
}

uint64_t tn_toml_format_date(void* buffer, int32_t year, int32_t month, int32_t day) {
    if (year > 9999 || !is_valid_date(year, month, day)) return 0;
    return (uint64_t)snprintf(buffer, TN_TOML_FORMAT_CAP, "%04d-%02d-%02d", year, month, day);
}

uint64_t tn_toml_format_time(void* buffer, int32_t hour, int32_t minute, int32_t second, int32_t micros, int32_t remainder) {
    if (micros > 999999 || !is_valid_time(hour, minute, second, micros)) return 0;
    if (remainder < 0 || remainder > 999) return 0;
    if (remainder != 0) {
        return (uint64_t)snprintf(buffer, TN_TOML_FORMAT_CAP, "%02d:%02d:%02d.%06d%03d",
                                  hour, minute, second, micros, remainder);
    }
    if (micros == 0) {
        return (uint64_t)snprintf(buffer, TN_TOML_FORMAT_CAP, "%02d:%02d:%02d", hour, minute, second);
    }
    return (uint64_t)snprintf(buffer, TN_TOML_FORMAT_CAP, "%02d:%02d:%02d.%06d", hour, minute, second, micros);
}

uint64_t tn_toml_format_offset(void* buffer, int32_t minutes) {
    char* out = buffer;
    if (minutes == 0) {
        out[0] = 'Z';
        return 1;
    }
    if (minutes < -1439 || minutes > 1439) return 0;
    int magnitude = minutes < 0 ? -minutes : minutes;
    return (uint64_t)snprintf(out, TN_TOML_FORMAT_CAP, "%c%02d:%02d",
                             minutes < 0 ? '-' : '+', magnitude / 60, magnitude % 60);
}
