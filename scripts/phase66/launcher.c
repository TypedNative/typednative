// A real console executable for ProcessExecution, cmd and PowerShell.
// The installer supplies absolute paths in launcher.h. Preserve the raw argv tail.
#include <windows.h>
#include <wchar.h>
#include "launcher.h"

int wmain(void) {
    const wchar_t *tail = GetCommandLineW();
    int quoted = 0;
    while (*tail && (quoted || (*tail != L' ' && *tail != L'\t'))) {
        if (*tail++ == L'"') quoted = !quoted;
    }
    static wchar_t command[32768];
    if (swprintf_s(command, _countof(command), L"\"%ls\" -I -B \"%ls\"%ls",
                   python, manager, tail) < 0) return 2;
    STARTUPINFOW startup = {sizeof(startup)};
    PROCESS_INFORMATION proc = {0};
    if (!CreateProcessW(python, command, NULL, NULL, TRUE, 0, NULL, NULL, &startup, &proc)) {
        fwprintf(stderr, L"tn: cannot start %ls (Windows error %lu)\n", python, GetLastError());
        return 2;
    }
    CloseHandle(proc.hThread);
    WaitForSingleObject(proc.hProcess, INFINITE);
    DWORD code = 2;
    GetExitCodeProcess(proc.hProcess, &code);
    CloseHandle(proc.hProcess);
    return (int)code;
}
