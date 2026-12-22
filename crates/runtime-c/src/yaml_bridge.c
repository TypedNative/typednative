
typedef struct {
    yaml_parser_t parser;
    yaml_event_t event;
    const unsigned char *input;
    size_t length;
    yaml_mark_t error_mark;
    int has_event;
} tn_yaml_reader;

void *tn_yaml_open(const unsigned char *input, size_t len) {
    static const unsigned char empty = 0;
    tn_yaml_reader *reader = calloc(1, sizeof(*reader));
    if (!reader) return NULL;
    if (!yaml_parser_initialize(&reader->parser)) {
        free(reader);
        return NULL;
    }
    yaml_parser_set_encoding(&reader->parser, YAML_UTF8_ENCODING);
    reader->input = len ? input : &empty;
    reader->length = len;
    yaml_parser_set_input_string(&reader->parser, reader->input, len);
    return reader;
}

void tn_yaml_close(void *handle) {
    tn_yaml_reader *reader = handle;
    if (reader->has_event) yaml_event_delete(&reader->event);
    yaml_parser_delete(&reader->parser);
    free(reader);
}

/* The reader can detect bad bytes before the grammar consumes this part of
   the buffer. LibYAML supplies a byte offset for those diagnostics. */
static yaml_mark_t tn_yaml_reader_mark(const tn_yaml_reader *reader) {
    yaml_mark_t mark = {0, 0, 0};
    const unsigned char *input = reader->input;
    const size_t offset = reader->parser.problem_offset;
    const size_t end = offset < reader->length ? offset : reader->length;
    size_t i = 0;
    if (end >= 3 && input[0] == 0xef && input[1] == 0xbb && input[2] == 0xbf) i = 3;
    while (i < end) {
        const unsigned char b = input[i++];
        if (b == '\r' || b == '\n') {
            if (b == '\r' && i < end && input[i] == '\n') ++i;
        } else if (b == 0xc2 && i < end && input[i] == 0x85) {
            ++i;
        } else if (b == 0xe2 && end - i >= 2 && input[i] == 0x80 &&
                   (input[i + 1] == 0xa8 || input[i + 1] == 0xa9)) {
            i += 2;
        } else {
            if (b < 0x80 || b >= 0xc0) ++mark.column;
            continue;
        }
        ++mark.line;
        mark.column = 0;
    }
    return mark;
}

int tn_yaml_next(void *handle) {
    tn_yaml_reader *reader = handle;
    if (reader->has_event) yaml_event_delete(&reader->event);
    reader->has_event = yaml_parser_parse(&reader->parser, &reader->event);
    if (!reader->has_event) {
        reader->error_mark = reader->parser.error == YAML_READER_ERROR
            ? tn_yaml_reader_mark(reader)
            : reader->parser.problem_mark;
        return -1;
    }

    const yaml_event_t *event = &reader->event;
    switch (event->type) {
        case YAML_ALIAS_EVENT:
            return -2;
        case YAML_SCALAR_EVENT:
            if (event->data.scalar.anchor || event->data.scalar.tag) return -2;
            break;
        case YAML_SEQUENCE_START_EVENT:
            if (event->data.sequence_start.anchor || event->data.sequence_start.tag) return -2;
            break;
        case YAML_MAPPING_START_EVENT:
            if (event->data.mapping_start.anchor || event->data.mapping_start.tag) return -2;
            break;
        default:
            break;
    }
    return event->type;
}

static yaml_mark_t tn_yaml_mark(const tn_yaml_reader *reader) {
    return reader->has_event ? reader->event.start_mark : reader->error_mark;
}

size_t tn_yaml_line(const void *handle) { return tn_yaml_mark(handle).line + 1; }
size_t tn_yaml_column(const void *handle) { return tn_yaml_mark(handle).column + 1; }

const unsigned char *tn_yaml_scalar(const tn_yaml_reader *reader) {
    return reader->event.data.scalar.value;
}

size_t tn_yaml_scalar_length(const tn_yaml_reader *reader) {
    return reader->event.data.scalar.length;
}

int tn_yaml_plain(const tn_yaml_reader *reader) {
    return reader->event.data.scalar.style == YAML_PLAIN_SCALAR_STYLE;
}
