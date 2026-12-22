/* Observed after the timed work. Windows process peaks include runtime/OS overhead. */
#include <stdint.h>
#include <windows.h>
#include <psapi.h>
#pragma comment(lib, "psapi.lib")

uint64_t ecs_peak_rss(void) {
    PROCESS_MEMORY_COUNTERS_EX info = {0};
    if (!GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS*)&info, sizeof(info)))
        ExitProcess(90);
    return (uint64_t)info.PeakWorkingSetSize;
}

uint64_t ecs_peak_commit(void) {
    PROCESS_MEMORY_COUNTERS_EX info = {0};
    if (!GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS*)&info, sizeof(info)))
        ExitProcess(90);
    return (uint64_t)info.PeakPagefileUsage;
}
