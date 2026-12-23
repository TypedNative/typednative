/* Phase 63: publish one already size/CRC-checked entry under a borrowed
 * Phase 51 Dir.handle. No cwd fallback, path reconstruction or owner close.
 * Only the current temporary file is discarded on failure. */
#include <stdint.h>
#include <string.h>

static int tn_zip_fs_component(const unsigned char *s, size_t n) {
    if (!n || n > 255 || s[0] == ' ' || s[n-1] == '.' || s[n-1] == ' ') return 0;
    for (size_t i = 0; i < n; ++i)
        if (s[i] < 32 || s[i] > 126 || strchr("\\/:*?\"<>|~", s[i])) return 0;
    /* Match the portable ZIP subset, including device names with extensions. */
    size_t stem = 0;
    while (stem < n && s[stem] != '.') ++stem;
    while (stem && s[stem-1] == ' ') --stem;
    if (stem >= 3 && stem <= 7) {
        char base[8] = {0};
        for (size_t i = 0; i < stem; ++i)
            base[i] = (char)(s[i] >= 'a' && s[i] <= 'z' ? s[i]-32 : s[i]);
        if (!strcmp(base, "CON") || !strcmp(base, "PRN") || !strcmp(base, "AUX") ||
            !strcmp(base, "CLOCK$") || !strcmp(base, "NUL") || !strcmp(base, "CONIN$") || !strcmp(base, "CONOUT$"))
            return 0;
        if (!memcmp(base, "COM", 3) || !memcmp(base, "LPT", 3)) {
            if (stem == 4 && s[3] >= '0' && s[3] <= '9') return 0;
        }
    }
    return 1;
}

#if defined(_WIN32)
#include <windows.h>
#include <winternl.h>

typedef NTSTATUS (NTAPI *tn_zip_fs_create_fn)(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES,
    PIO_STATUS_BLOCK, PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, PVOID, ULONG);
typedef NTSTATUS (NTAPI *tn_zip_fs_set_fn)(HANDLE, PIO_STATUS_BLOCK, PVOID, ULONG, ULONG);

static int tn_zip_fs_status(NTSTATUS st) {
    switch ((ULONG)st) {
    case 0xc0000035UL: return 11; /* name collision */
    case 0xc0000033UL: case 0xc000003bUL: case 0xc0000103UL:
    case 0xc000050bUL: case 0x8000002dUL: return 10;
    case 0xc00000bbUL: return 13;
    default: return 12;
    }
}

/* One validated component per lookup. Never open through a reparse point.
   The handle stays open without delete sharing while used as a parent. */
static int tn_zip_fs_open(tn_zip_fs_create_fn create, HANDLE parent, WCHAR *name,
                          int count, int folder, int exclusive, HANDLE *out) {
    UNICODE_STRING us = {(USHORT)(count*2), (USHORT)(count*2), name};
    /* MinGW names the x64 padding fields explicitly. */
    OBJECT_ATTRIBUTES oa = {0};
    oa.Length = sizeof(oa);
    oa.RootDirectory = parent;
    oa.ObjectName = &us;
    oa.Attributes = OBJ_CASE_INSENSITIVE;
    IO_STATUS_BLOCK ios;
    ACCESS_MASK access = SYNCHRONIZE | FILE_READ_ATTRIBUTES |
        (folder ? FILE_TRAVERSE | FILE_LIST_DIRECTORY : FILE_READ_DATA | FILE_WRITE_DATA | DELETE);
    ULONG opts = 0x00200000UL | 0x20UL | (folder ? 1UL : 0x40UL);
    HANDLE h = NULL;
    NTSTATUS st = create(&h, access, &oa, &ios, NULL, FILE_ATTRIBUTE_NORMAL,
        folder ? FILE_SHARE_READ | FILE_SHARE_WRITE : 0,
        exclusive ? 2UL /* FILE_CREATE */ : 3UL /* FILE_OPEN_IF */, opts, NULL, 0);
    if (st < 0) return tn_zip_fs_status(st);
    if (folder) {
        BY_HANDLE_FILE_INFORMATION info;
        int rc = !GetFileInformationByHandle(h, &info) ? 12 :
            (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) ? 10 : 0;
        if (rc) { CloseHandle(h); return rc; }
    }
    *out = h;
    return 0;
}

static int tn_zip_fs_write(HANDLE h, const unsigned char *data, size_t length) {
    unsigned char buf[256];
    LARGE_INTEGER zero = {0}, size;
    for (size_t pos = 0; pos < length;) {
        DWORD got, chunk = (DWORD)((length-pos > 65536) ? 65536 : length-pos);
        if (!WriteFile(h, data+pos, chunk, &got, NULL) || !got) return 12;
        pos += got;
    }
    if (!FlushFileBuffers(h) || !GetFileSizeEx(h, &size) || (uint64_t)size.QuadPart != length ||
        !SetFilePointerEx(h, zero, NULL, FILE_BEGIN)) return 12;
    for (size_t pos = 0; pos < length;) {
        DWORD got, chunk = (DWORD)((length-pos > sizeof(buf)) ? sizeof(buf) : length-pos);
        if (!ReadFile(h, buf, chunk, &got, NULL) || !got || memcmp(buf, data+pos, got)) return 12;
        pos += got;
    }
    return 0;
}

static int tn_zip_fs_file(tn_zip_fs_create_fn create, HANDLE parent, const unsigned char *name,
                          int count, const unsigned char *data, size_t length) {
    tn_zip_fs_set_fn set_info = (tn_zip_fs_set_fn)(void*)GetProcAddress(
        GetModuleHandleW(L"ntdll.dll"), "NtSetInformationFile");
    if (!set_info) return 13;
    struct {
        BOOLEAN replace;
        HANDLE root;
        ULONG bytes;
        WCHAR text[256];
    } rename_info = {0};
    for (int i = 0; i < count; ++i) rename_info.text[i] = name[i];
    static volatile LONG serial;
    HANDLE h = NULL;
    int rc = 11;
    for (int attempt = 0; attempt < 64; ++attempt) {
        /* An 8.3 name avoids generating a second, short alias. The exclusive
           create and handle-based cleanup are independent of predictability. */
        WCHAR tmp[] = L"00000000.tmp";
        DWORD x = GetCurrentProcessId() ^ (DWORD)InterlockedIncrement(&serial);
        for (int j = 0; j < 8; ++j, x >>= 4) tmp[j] = L"0123456789ABCDEF"[x & 15];
        if (count == 12 && CompareStringOrdinal(rename_info.text, count, tmp, 12, TRUE) == CSTR_EQUAL)
            continue;
        rc = tn_zip_fs_open(create, parent, tmp, 12, 0, 1, &h);
        if (rc != 11) break;
    }
    if (rc) return rc == 11 ? 12 : rc;
    rc = tn_zip_fs_write(h, data, length);
    if (!rc) {
        /* FileRenameInformation with ReplaceIfExists = FALSE. */
        IO_STATUS_BLOCK ios;
        rename_info.root = parent;
        rename_info.bytes = (ULONG)count * 2;
        NTSTATUS st = set_info(h, &ios, &rename_info, sizeof(rename_info), 10);
        if (st < 0) rc = tn_zip_fs_status(st);
    }
    if (rc) {
        FILE_DISPOSITION_INFO discard = {TRUE};
        if (!SetFileInformationByHandle(h, FileDispositionInfo, &discard, sizeof(discard))) rc = 12;
    }
    CloseHandle(h);
    return rc;
}

#elif defined(__linux__)
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <sys/types.h>
#include <sys/stat.h>
#include <unistd.h>
#include <stdio.h>

/* Strict C11 glibc headers can hide the *at prototypes when an earlier
   fragment has already selected the feature set. */
#if defined(__GLIBC__) && !defined(__USE_ATFILE)
extern int openat(int, const char *, int, ...);
extern int mkdirat(int, const char *, mode_t);
extern int linkat(int, const char *, int, const char *, int);
#endif
#ifndef O_DIRECTORY
#define O_DIRECTORY 0200000
#endif
#ifndef O_NOFOLLOW
#define O_NOFOLLOW 0400000
#endif
#ifndef O_CLOEXEC
#define O_CLOEXEC 02000000
#endif
#ifndef AT_SYMLINK_FOLLOW
#define AT_SYMLINK_FOLLOW 0x400
#endif

/* The fragment follows libc headers, so defining _GNU_SOURCE here is too late.
   Linux x86-64 UAPI values for descriptor publication. */
#ifndef O_TMPFILE
#define O_TMPFILE (020000000 | O_DIRECTORY)
#endif
#ifndef AT_EMPTY_PATH
#define AT_EMPTY_PATH 0x1000
#endif

static int tn_zip_fs_errno(int e) {
    if (e == ELOOP || e == ENOTDIR || e == ENAMETOOLONG) return 10;
    if (e == EEXIST) return 11;
    if (e == EOPNOTSUPP || e == ENOSYS || e == EINVAL) return 13;
    return 12;
}

static int tn_zip_fs_write(int fd, const unsigned char *data, size_t length) {
    unsigned char buf[256];
    struct stat info;
    for (size_t pos = 0; pos < length;) {
        ssize_t got = write(fd, data+pos, length-pos > 65536 ? 65536 : length-pos);
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0) return 12;
        pos += (size_t)got;
    }
    if (fsync(fd) || fstat(fd, &info) || (uint64_t)info.st_size != length ||
        lseek(fd, 0, SEEK_SET) != 0) return 12;
    for (size_t pos = 0; pos < length;) {
        ssize_t got = read(fd, buf, length-pos > sizeof(buf) ? sizeof(buf) : length-pos);
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0 || memcmp(buf, data+pos, (size_t)got)) return 12;
        pos += (size_t)got;
    }
    return 0;
}

static int tn_zip_fs_file(int parent, const char *name, const unsigned char *data, size_t length) {
    /* An unnamed inode cannot be swapped between verification and publication.
       Never fall back to renaming or unlinking a mutable temporary pathname. */
    int fd = openat(parent, ".", O_TMPFILE | O_RDWR | O_CLOEXEC, 0600);
    if (fd < 0) return errno == EISDIR ? 13 : tn_zip_fs_errno(errno);
    int rc = tn_zip_fs_write(fd, data, length);
    if (!rc && linkat(fd, "", parent, name, AT_EMPTY_PATH)) {
        if (errno == ENOENT || errno == EPERM) {
            /* Older unprivileged kernels require the open(2) procfs form.
               Only the kernel's reference to our own still-open inode is
               followed. The destination remains exclusive and dir-relative. */
            char ref[48];
            snprintf(ref, sizeof(ref), "/proc/self/fd/%d", fd);
            if (linkat(fd, ref, parent, name, AT_SYMLINK_FOLLOW))
                rc = errno == ENOENT ? 13 : tn_zip_fs_errno(errno);
        } else rc = tn_zip_fs_errno(errno);
    }
    close(fd);
    return rc;
}
#endif

static int tn_zip_publish(uintptr_t dir, const unsigned char *path, size_t path_len,
                          const unsigned char *data, size_t length, int directory) {
    if (!path || !path_len || path_len > 4095 || (directory && length)) return 10;
    if (!data && length) return 12;
    if (directory && path[path_len-1] == '/') --path_len;
    /* Reject an unsafe suffix before even creating a valid prefix. */
    for (size_t start = 0, i = 0; i <= path_len; ++i) {
        if (i == path_len || path[i] == '/') {
            if (!tn_zip_fs_component(path+start, i-start)) return 10;
            start = i+1;
        }
    }
#if defined(_WIN32)
    HANDLE parent = (HANDLE)dir;
    if (!parent || parent == INVALID_HANDLE_VALUE) return 12;
    tn_zip_fs_create_fn create = (tn_zip_fs_create_fn)(void*)GetProcAddress(
        GetModuleHandleW(L"ntdll.dll"), "NtCreateFile");
    if (!create) return 13;
#elif defined(__linux__)
    if (dir > INT_MAX) return 12;
    int parent = (int)dir;
#else
    (void)dir;
    return 13;
#endif
#if defined(_WIN32) || defined(__linux__)
    int rc = 0;
    for (size_t start = 0; start < path_len;) {
        size_t end = start;
        while (end < path_len && path[end] != '/') ++end;
        int last = end == path_len;
#if defined(_WIN32)
        int count = (int)(end-start);
        if (last && !directory) {
            rc = tn_zip_fs_file(create, parent, path+start, count, data, length);
            break;
        }
        WCHAR name[256];
        for (int i = 0; i < count; ++i) name[i] = path[start+i];
        HANDLE child;
        rc = tn_zip_fs_open(create, parent, name, count, 1, last, &child);
        if (rc) break;
        if (parent != (HANDLE)dir) CloseHandle(parent);
        parent = child;
#else
        char name[256];
        memcpy(name, path+start, end-start);
        name[end-start] = 0;
        if (last && !directory) {
            rc = tn_zip_fs_file(parent, name, data, length);
            break;
        }
        if (mkdirat(parent, name, 0700) && (last || errno != EEXIST)) {
            rc = tn_zip_fs_errno(errno);
            break;
        }
        if (last) break;
        int child = openat(parent, name, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_RDONLY);
        if (child < 0) { rc = tn_zip_fs_errno(errno); break; }
        if (parent != (int)dir) close(parent);
        parent = child;
#endif
        start = end+1;
    }
#if defined(_WIN32)
    if (parent != (HANDLE)dir) CloseHandle(parent);
#else
    if (parent != (int)dir) close(parent);
#endif
    return rc;
#endif
}
