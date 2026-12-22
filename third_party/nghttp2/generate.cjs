// Generate from the extracted upstream v1.69.0 release tree. No network at build time.
const fs = require("node:fs"), path = require("node:path");
const base = path.resolve(process.argv[2], "lib");
const read = name => fs.readFileSync(path.join(base, name), "utf8").replaceAll("\r\n","\n");
const seen = new Set();
function expand(name) {
  if (seen.has(name)) return "";
  seen.add(name);
  const text = read(name).replace("@PACKAGE_VERSION@", "1.69.0").replace("@PACKAGE_VERSION_NUM@", "0x014500");
  return "\n/* upstream: " + name + " */\n" + text.replace(/^#\s*include\s*["<]([^">]+)[">].*$/gm, (line, file) => {
    if (file === "nghttp2/nghttp2ver.h") return expand("includes/"+file+".in");
    if (file.startsWith("nghttp2/")) return expand("includes/"+file);
    if (fs.existsSync(path.join(base,file))) return expand(file);
    return line;
  });
}
const sources = read("CMakeLists.txt").split("set(NGHTTP2_SOURCES")[1].split(")")[0].trim().split(/\s+/);
let code = "#define NGHTTP2_STATICLIB 1\n#if defined(_MSC_VER)\ntypedef __int64 ssize_t;\n#endif\n#ifdef _WIN32\n#define WIN32_LEAN_AND_MEAN 1\n#define HAVE_WINDOWS_H 1\n#define HAVE_GETTICKCOUNT64 1\n#elif defined(__unix__) || defined(__APPLE__)\n#define HAVE_ARPA_INET_H 1\n#endif\n";
for (const file of sources) code += file === "nghttp2_helper.c"
  ? expand(file).replaceAll("VALID_AUTHORITY_CHARS","HELPER_AUTHORITY_CHARS")
  : expand(file);
// Count complete CONTINUATION headers. A nine-byte header may arrive in
// nine TLS reads, which otherwise exceeds the default limit of eight.
const counter = "      if (++session->num_continuations > session->max_continuations) {\n" +
                "        return NGHTTP2_ERR_TOO_MANY_CONTINUATIONS;\n      }\n\n";
const unpack = "      nghttp2_frame_unpack_frame_hd(&cont_hd, iframe->sbuf.pos);";
if (code.split(counter).length !== 2 || code.split(unpack).length !== 2)
  throw Error("review CONTINUATION accounting for this upstream version");
code = code.replace(counter, "").replace(unpack, counter + unpack);
// Keep a bounded history for peer-closed streams and skipped IDs.
// Locally reset streams may still receive in-flight frames. Leave those
// and IDs outside the history to nghttp2's normal discard/HPACK handling.
function patch(before, after) {
  if (code.split(before).length !== 2) throw Error("review HTTP/2 patch: " + before);
  code = code.replace(before, () => after);
}
patch("  int32_t last_recv_stream_id;", `  int32_t last_recv_stream_id;
  uint64_t tn_opened, tn_peer_closed;`);
patch("  session->last_recv_stream_id = frame->hd.stream_id;", `  if (session->server) {
    unsigned delta = (unsigned)(frame->hd.stream_id - session->last_recv_stream_id + 1u) / 2;
    session->tn_opened = 1 | (delta >= 64 ? 0 : session->tn_opened << delta);
    session->tn_peer_closed = delta >= 64 ? 0 : session->tn_peer_closed << delta;
  }
  session->last_recv_stream_id = frame->hd.stream_id;`);
const closeHook = "  /* We call on_stream_close_callback even if stream->state is";
patch(closeHook, `  if (session->server && (stream_id & 1) && (stream->shut_flags & NGHTTP2_SHUT_RD)) {
    unsigned age = (unsigned)(session->last_recv_stream_id - stream_id) / 2;
    if (age < 64) session->tn_peer_closed |= (uint64_t)1 << age;
  }

` + closeHook);
const ignoredHeaders = "    /* RFC 7540 says if an endpoint receives a HEADERS with invalid";
patch(ignoredHeaders, `    unsigned age = (unsigned)(session->last_recv_stream_id - frame->hd.stream_id) / 2;
    if (age < 64) {
      uint64_t bit = (uint64_t)1 << age;
      if (!(session->tn_opened & bit))
        return session_inflate_handle_invalid_connection(
          session, frame, NGHTTP2_ERR_PROTO, "HEADERS: skipped stream id");
      if (session->tn_peer_closed & bit)
        return session_inflate_handle_invalid_connection(
          session, frame, NGHTTP2_ERR_STREAM_CLOSED, "HEADERS: peer closed");
    }

` + ignoredHeaders);
const missingData = "      failure_reason = \"DATA: stream closed\";";
const rawData = "    stream = nghttp2_session_get_stream_raw(session, stream_id);\n    if (stream && (stream->shut_flags & NGHTTP2_SHUT_RD)) {\n" + missingData;
patch(rawData, `    unsigned age = (unsigned)(session->last_recv_stream_id - stream_id) / 2;
    stream = nghttp2_session_get_stream_raw(session, stream_id);
    if ((stream && (stream->shut_flags & NGHTTP2_SHUT_RD)) ||
        (session->server && (stream_id & 1) && age < 64 &&
         (session->tn_peer_closed & ((uint64_t)1 << age)))) {
` + missingData);
// Validate the legacy PRIORITY frame before discarding its scheduling hint.
const priority = "      case NGHTTP2_PRIORITY:\n        session_inbound_frame_reset(session);";
patch(priority, `      case NGHTTP2_PRIORITY:
        if (iframe->frame.hd.stream_id == 0) {
          rv = nghttp2_session_terminate_session(session, NGHTTP2_PROTOCOL_ERROR);
          if (nghttp2_is_fatal(rv)) return rv;
          return (nghttp2_ssize)inlen;
        }
        if ((nghttp2_get_uint32(iframe->sbuf.pos) & NGHTTP2_STREAM_ID_MASK) ==
            (uint32_t)iframe->frame.hd.stream_id) {
          // RST_STREAM is illegal on idle streams.
          if (session_detect_idle_stream(session, iframe->frame.hd.stream_id)) {
            rv = nghttp2_session_terminate_session(session, NGHTTP2_PROTOCOL_ERROR);
            if (nghttp2_is_fatal(rv)) return rv;
            return (nghttp2_ssize)inlen;
          }
          rv = nghttp2_session_add_rst_stream(session, iframe->frame.hd.stream_id,
                                              NGHTTP2_PROTOCOL_ERROR);
          if (nghttp2_is_fatal(rv)) return rv;
        }
        session_inbound_frame_reset(session);`);
// An overflowing stream window is scoped to that stream (RFC 9113 6.9.1).
const overflow = "    return session_handle_invalid_connection(\n      session, frame, NGHTTP2_ERR_FLOW_CONTROL,\n      \"WINDOW_UPDATE: window size overflow\");\n  }\n  stream->remote_window_size +=";
patch(overflow, "    return session_handle_invalid_stream(session, frame, NGHTTP2_ERR_FLOW_CONTROL);\n  }\n  stream->remote_window_size +=");
fs.writeFileSync(path.join(__dirname,"nghttp2.inc"),code);
fs.copyFileSync(path.join(base,"../COPYING"),path.join(__dirname,"COPYING"));
