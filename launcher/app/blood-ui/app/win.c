// What the launcher's window asks of Windows and Blood's std has no call for.
// Texts come and go as UTF-8 with their length. A call that gives a text
// writes it only if it fits, and says how long it is.
#include <winsock2.h>
#include <windows.h>
#include <commctrl.h>
#include <dxgi.h>
#include <intrin.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <tlhelp32.h>
#include <wincodec.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef const uint8_t *Text;
#define NONE UINT64_MAX

static HWND g_window;

static wchar_t *wide(Text t, size_t n) {
    int len = n ? MultiByteToWideChar(CP_UTF8, 0, (const char *)t, (int)n, NULL, 0) : 0;
    wchar_t *w = calloc((size_t)len + 1, sizeof *w);
    if (w && len) MultiByteToWideChar(CP_UTF8, 0, (const char *)t, (int)n, w, len);
    return w;
}

static uint64_t give(const wchar_t *w, uint8_t *out, size_t cap) {
    int n = (int)wcslen(w);
    int len = n ? WideCharToMultiByte(CP_UTF8, 0, w, n, NULL, 0, NULL, NULL) : 0;
    if (len && (size_t)len <= cap) WideCharToMultiByte(CP_UTF8, 0, w, n, (char *)out, len, NULL, NULL);
    return (uint64_t)len;
}

// ---- This program ----

uint64_t lnxw_env(Text name, size_t n, uint8_t *out, size_t cap) {
    wchar_t *w = wide(name, n);
    DWORD len = GetEnvironmentVariableW(w, NULL, 0);
    wchar_t *v = calloc((size_t)len + 1, sizeof *v);
    if (len) GetEnvironmentVariableW(w, v, len);
    uint64_t got = give(v, out, cap);
    free(v); free(w);
    return got;
}

// The argument after `name`; empty if there is none.
uint64_t lnxw_argument(Text name, size_t n, uint8_t *out, size_t cap) {
    wchar_t *w = wide(name, n);
    int count = 0;
    wchar_t **all = CommandLineToArgvW(GetCommandLineW(), &count);
    uint64_t got = 0;
    for (int i = 1; all && i + 1 < count; i++) {
        if (!wcscmp(all[i], w)) { got = give(all[i + 1], out, cap); break; }
    }
    LocalFree(all); free(w);
    return got;
}

uint64_t lnxw_exe(uint8_t *out, size_t cap) {
    wchar_t path[2048] = {0};
    GetModuleFileNameW(NULL, path, 2047);
    return give(path, out, cap);
}

uint64_t lnxw_temp(uint8_t *out, size_t cap) {
    wchar_t path[MAX_PATH + 2] = {0};
    GetTempPathW(MAX_PATH + 1, path);
    return give(path, out, cap);
}

static DWORD WINAPI shown_again(void *event) {
    while (WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0) {
        HWND w = g_window;
        if (!w) continue;
        if (IsIconic(w)) ShowWindowAsync(w, SW_RESTORE);
        SetForegroundWindow(w);
    }
    return 0;
}

// One launcher at a time: 1 if another one was there, which is shown then.
uint64_t lnxw_single(void) {
    wchar_t many[4] = {0};
    if (GetEnvironmentVariableW(L"LNX_LAUNCHER_MANY", many, 4) == 1 && many[0] == L'1') return 0;
    HANDLE event = CreateEventW(NULL, FALSE, FALSE, L"Local\\LNX-xsp.launcher.show");
    if (!event) return 0;
    if (GetLastError() == ERROR_ALREADY_EXISTS && !GetEnvironmentVariableW(L"LNX_LAUNCHER_AFTER_UPDATE", NULL, 0)) {
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event);
        return 1;
    }
    HANDLE t = CreateThread(NULL, 0, shown_again, event, 0, NULL);
    if (t) CloseHandle(t);
    return 0;
}

// The files a player edits, as this package ships them, and the game's own keys.
static const uint8_t k_options[] = {
#embed "../../../options.ini"
};
static const uint8_t k_switches[] = {
#embed "../../../bin/extra-env.txt"
};
static const uint8_t k_keys[] = {
#embed "../../../bin/bindings.ini"
};
static const uint8_t k_own_keys[] = {
#embed "../../../../crates/larp-hle/src/modules/gameinput/default-bindings.ini"
};

uint64_t lnxw_shipped(uint64_t which, uint8_t *out, size_t cap) {
    const struct { const uint8_t *t; size_t n; } all[] = { { k_options, sizeof k_options }, { k_switches, sizeof k_switches }, { k_keys, sizeof k_keys }, { k_own_keys, sizeof k_own_keys } };
    if (which > 3) return 0;
    if (all[which].n <= cap) memcpy(out, all[which].t, all[which].n);
    return all[which].n;
}

// ---- Time: YYYYMMDDhhmmss as one number ----

static uint64_t packed(const SYSTEMTIME *t) {
    return ((((uint64_t)t->wYear * 100 + t->wMonth) * 100 + t->wDay) * 100 + t->wHour) * 10000 + (uint64_t)t->wMinute * 100 + t->wSecond;
}

uint64_t lnxw_now(void) { SYSTEMTIME t; GetLocalTime(&t); return packed(&t); }

static uint64_t ticks(void) { FILETIME f; GetSystemTimeAsFileTime(&f); return ((uint64_t)f.dwHighDateTime << 32) | f.dwLowDateTime; }

uint64_t lnxw_seconds(void) { return ticks() / 10000000u - 11644473600u; }

// Seconds since 1970 as the local time here.
uint64_t lnxw_local(uint64_t seconds) {
    uint64_t at = (seconds + 11644473600u) * 10000000u;
    FILETIME f = { (DWORD)at, (DWORD)(at >> 32) };
    SYSTEMTIME utc, here;
    if (!FileTimeToSystemTime(&f, &utc) || !SystemTimeToTzSpecificLocalTime(NULL, &utc, &here)) return 0;
    return packed(&here);
}

// ---- The PC ----

uint64_t lnxw_memory(uint64_t *commit) {
    MEMORYSTATUSEX m = { .dwLength = sizeof m };
    GlobalMemoryStatusEx(&m);
    *commit = m.ullTotalPageFile;
    return m.ullTotalPhys;
}

uint64_t lnxw_refresh(void) {
    DEVMODEW m = { .dmSize = sizeof m };
    return EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &m) && m.dmDisplayFrequency > 1 ? m.dmDisplayFrequency : 0;
}

// The main screen in its own pixels: width in the upper half, height below.
uint64_t lnxw_screen(void) {
    DEVMODEW m = { .dmSize = sizeof m };
    if (!EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &m)) return 0;
    return ((uint64_t)m.dmPelsWidth << 32) | m.dmPelsHeight;
}

// The card with the most memory: its name, and its numbers.
uint64_t lnxw_card(uint64_t *vendor, uint64_t *device, uint64_t *vram_mb, uint8_t *out, size_t cap) {
    *vendor = *device = *vram_mb = 0;
    IDXGIFactory1 *f = NULL;
    if (FAILED(CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&f))) return 0;
    wchar_t best[129] = {0};
    IDXGIAdapter1 *a;
    for (UINT i = 0; f->lpVtbl->EnumAdapters1(f, i, &a) == S_OK; i++) {
        DXGI_ADAPTER_DESC1 d;
        if (SUCCEEDED(a->lpVtbl->GetDesc1(a, &d)) && !(d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) {
            uint64_t mb = (uint64_t)d.DedicatedVideoMemory >> 20;
            if (!best[0] || mb > *vram_mb) {
                memcpy(best, d.Description, sizeof d.Description);
                *vendor = d.VendorId; *device = d.DeviceId; *vram_mb = mb;
            }
        }
        a->lpVtbl->Release(a);
    }
    f->lpVtbl->Release(f);
    size_t n = wcslen(best);
    while (n && best[n - 1] == L' ') best[--n] = 0;
    return give(best, out, cap);
}

// `root` 0: the machine's keys, 1: the player's. Empty and `there` 0 if it is not there.
uint64_t lnxw_registry(uint64_t root, Text key, size_t kn, Text name, size_t nn, uint64_t *there, uint8_t *out, size_t cap) {
    wchar_t *k = wide(key, kn), *v = wide(name, nn);
    wchar_t text[1025] = {0};
    DWORD size = 1024 * sizeof *text;
    LSTATUS s = RegGetValueW(root ? HKEY_CURRENT_USER : HKEY_LOCAL_MACHINE, k, v, RRF_RT_REG_SZ, NULL, text, &size);
    free(k); free(v);
    *there = s == ERROR_SUCCESS;
    return *there ? give(text, out, cap) : 0;
}

// Writes a text of the player's own keys: 0, or Windows' error.
uint64_t lnxw_registry_set(Text key, size_t kn, Text name, size_t nn, Text value, size_t vn) {
    wchar_t *k = wide(key, kn), *n = wide(name, nn), *v = wide(value, vn);
    LSTATUS s = RegSetKeyValueW(HKEY_CURRENT_USER, k, n, REG_SZ, v, (DWORD)((wcslen(v) + 1) * sizeof *v));
    free(k); free(n); free(v);
    return (uint64_t)s;
}

// What the program is built for and this processor has not.
uint64_t lnxw_processor_lacks(uint8_t *out, size_t cap) {
    int a[4], b[4], c[4];
    __cpuidex(a, 1, 0); __cpuidex(b, 7, 0); __cpuidex(c, (int)0x80000001, 0);
    bool os = (a[2] >> 27 & 1) && (_xgetbv(0) & 6) == 6;
    struct { const wchar_t *name; bool has; } all[] = {
        { L"AVX", os && (a[2] >> 28 & 1) }, { L"AVX2", os && (b[1] >> 5 & 1) }, { L"BMI1", b[1] >> 3 & 1 }, { L"BMI2", b[1] >> 8 & 1 },
        { L"F16C", os && (a[2] >> 29 & 1) }, { L"FMA", os && (a[2] >> 12 & 1) }, { L"LZCNT", c[2] >> 5 & 1 }, { L"MOVBE", a[2] >> 22 & 1 },
    };
    wchar_t text[128] = {0};
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) {
        if (all[i].has) continue;
        if (text[0]) wcscat(text, L", ");
        wcscat(text, all[i].name);
    }
    return give(text, out, cap);
}

// Sticks of RAM from the firmware's table: 1 for one that can be taken out, 2 for
// anything else, 0 if the table lists none. As crates/larp-core/src/sticks.rs reads it.
uint64_t lnxw_sticks(void) {
    DWORD size = GetSystemFirmwareTable('RSMB', 0, NULL, 0);
    uint8_t *all = size > 8 ? calloc(size, 1) : NULL;
    if (!all) return 0;
    DWORD got = GetSystemFirmwareTable('RSMB', 0, all, size);
    if (got < size) size = got;
    size_t at = 8, count = 0;
    bool removable = true;
    while (at + 2 <= size) {
        uint8_t kind = all[at], length = all[at + 1];
        if (kind == 127 || length < 4 || at + length > size) break;
        if (kind == 17 && length > 0x0E && (all[at + 0x0C] || all[at + 0x0D])) {
            count++;
            removable = removable && (all[at + 0x0E] == 0x09 || all[at + 0x0E] == 0x0D);
        }
        at += length;
        while (at + 1 < size && (all[at] || all[at + 1])) at++;
        if (at + 1 >= size) break;
        at += 2;
    }
    free(all);
    return !count ? 0 : count == 1 && removable ? 1 : 2;
}

// Whether one of the two programs of this package runs: `bin` is its folder.
uint64_t lnxw_running(Text bin, size_t n) {
    static const wchar_t *const names[2] = { L"lnx.exe", L"larp.exe" };
    wchar_t *dir = wide(bin, n);
    HANDLE all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    uint64_t found = 0;
    if (all != INVALID_HANDLE_VALUE) {
        PROCESSENTRY32W e = { .dwSize = sizeof e };
        for (BOOL more = Process32FirstW(all, &e); more && !found; more = Process32NextW(all, &e)) {
            if (_wcsicmp(e.szExeFile, names[0]) && _wcsicmp(e.szExeFile, names[1])) continue;
            HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, e.th32ProcessID);
            if (!p) continue;
            wchar_t path[2048], ours[2048];
            DWORD len = 2048;
            if (QueryFullProcessImageNameW(p, 0, path, &len)) {
                for (int i = 0; i < 2; i++) {
                    _snwprintf_s(ours, 2048, _TRUNCATE, L"%ls\\%ls", dir, names[i]);
                    if (!_wcsicmp(path, ours)) found = 1;
                }
            }
            CloseHandle(p);
        }
        CloseHandle(all);
    }
    free(dir);
    return found;
}

// ---- The Discord status (discord.blood) ----

// What plays: 1 lnx.exe of this package, 2 LNX-native beside it (its game, or what makes the game's
// files before it). `start` is when lnx.exe began, in seconds since 1970.
uint64_t lnxw_playing(Text bin, size_t n, uint64_t *start) {
    wchar_t *dir = wide(bin, n), ours[2048];
    _snwprintf_s(ours, 2048, _TRUNCATE, L"%ls\\lnx.exe", dir);
    free(dir);
    HANDLE all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (all == INVALID_HANDLE_VALUE) return 0;
    uint64_t found = 0;
    PROCESSENTRY32W e = { .dwSize = sizeof e };
    for (BOOL more = Process32FirstW(all, &e); more; more = Process32NextW(all, &e)) {
        if (!_wcsicmp(e.szExeFile, L"lnx-native-game.exe") || !_wcsicmp(e.szExeFile, L"lnx-native.exe")) { found |= 2; continue; }
        if (_wcsicmp(e.szExeFile, L"lnx.exe")) continue;
        HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, e.th32ProcessID);
        if (!p) continue;
        wchar_t path[2048];
        DWORD len = 2048;
        FILETIME began, t1, t2, t3;
        if (QueryFullProcessImageNameW(p, 0, path, &len) && !_wcsicmp(path, ours) && GetProcessTimes(p, &began, &t1, &t2, &t3)) {
            found |= 1;
            *start = (((uint64_t)began.dwHighDateTime << 32) | began.dwLowDateTime) / 10000000u - 11644473600u;
        }
        CloseHandle(p);
    }
    CloseHandle(all);
    return found;
}

// The number of a started program; of this one for all ones.
uint64_t lnxw_pid(uint64_t handle) { return handle == NONE ? GetCurrentProcessId() : GetProcessId((HANDLE)(uintptr_t)handle); }

// A running program by its number, for lnxw_ended; 0 if there is none.
uint64_t lnxw_hold(uint64_t pid) {
    return (uint64_t)(uintptr_t)OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, (DWORD)pid);
}

void lnxw_wait(uint64_t ms) { Sleep((DWORD)ms); }

// Holds a port of this PC until the program ends: 1 if nobody else has it. It is only taken, not
// listened on: nothing can connect to it.
uint64_t lnxw_port(uint64_t port) {
    WSADATA d;
    if (WSAStartup(MAKEWORD(2, 2), &d)) return 0;
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons((u_short)port), .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    if (s != INVALID_SOCKET && !bind(s, (struct sockaddr *)&at, sizeof at)) return 1;
    if (s != INVALID_SOCKET) closesocket(s);
    WSACleanup();
    return 0;
}

// A pipe another program made: 0 if it is not there. That program may learn who we are, not act as us.
uint64_t lnxw_pipe(Text name, size_t n) {
    wchar_t *w = wide(name, n);
    HANDLE p = CreateFileW(w, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, NULL);
    free(w);
    return p == INVALID_HANDLE_VALUE ? 0 : (uint64_t)(uintptr_t)p;
}

// All of it within two seconds, or not: the other side may hang.
static uint64_t through(HANDLE p, uint8_t *at, size_t n, bool out) {
    HANDLE done = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!done) return 0;
    ULONGLONG end = GetTickCount64() + 2000;
    while (n) {
        OVERLAPPED o = { .hEvent = done };
        DWORD part = 0;
        BOOL ok = out ? WriteFile(p, at, (DWORD)n, NULL, &o) : ReadFile(p, at, (DWORD)n, NULL, &o);
        if (!ok && GetLastError() != ERROR_IO_PENDING) break;
        ULONGLONG now = GetTickCount64();
        if (WaitForSingleObject(done, now < end ? (DWORD)(end - now) : 0) != WAIT_OBJECT_0) CancelIoEx(p, &o);
        if (!GetOverlappedResult(p, &o, &part, TRUE) || !part) break;
        at += part; n -= part;
    }
    CloseHandle(done);
    return n == 0;
}

uint64_t lnxw_pipe_write(uint64_t pipe, Text text, size_t n) { return through((HANDLE)(uintptr_t)pipe, (uint8_t *)text, n, true); }

// Fills all of `out`: 1, or 0 if that much did not come.
uint64_t lnxw_pipe_read(uint64_t pipe, uint8_t *out, size_t cap) { return through((HANDLE)(uintptr_t)pipe, out, cap, false); }

// Bytes that wait to be read; all ones when the other side is gone.
uint64_t lnxw_pipe_waiting(uint64_t pipe) {
    DWORD n = 0;
    return PeekNamedPipe((HANDLE)(uintptr_t)pipe, NULL, 0, NULL, &n, NULL) ? n : NONE;
}

void lnxw_pipe_close(uint64_t pipe) { CloseHandle((HANDLE)(uintptr_t)pipe); }

// Free bytes where a folder is or would be; all ones if unknown.
uint64_t lnxw_free(Text path, size_t n) {
    wchar_t *w = wide(path, n);
    ULARGE_INTEGER left;
    uint64_t got = NONE;
    while (w[0]) {
        DWORD kind = GetFileAttributesW(w);
        if (kind != INVALID_FILE_ATTRIBUTES && (kind & FILE_ATTRIBUTE_DIRECTORY)) {
            if (GetDiskFreeSpaceExW(w, &left, NULL, NULL)) got = left.QuadPart;
            break;
        }
        wchar_t *cut = wcsrchr(w, L'\\');
        if (!cut) break;
        if (cut[1]) cut[1] = 0; else cut[0] = 0; // "C:\" is a folder, "C:" is another one
    }
    free(w);
    return got;
}

uint64_t lnxw_version(Text path, size_t n, uint8_t *out, size_t cap) {
    wchar_t *w = wide(path, n), text[64] = {0};
    DWORD size = GetFileVersionInfoSizeW(w, NULL);
    void *block = size ? malloc(size) : NULL;
    VS_FIXEDFILEINFO *v;
    UINT len;
    if (block && GetFileVersionInfoW(w, 0, size, block) && VerQueryValueW(block, L"\\", (void **)&v, &len) && len >= sizeof *v)
        _snwprintf_s(text, 64, _TRUNCATE, L"%u.%u.%u.%u", HIWORD(v->dwFileVersionMS), LOWORD(v->dwFileVersionMS), HIWORD(v->dwFileVersionLS), LOWORD(v->dwFileVersionLS));
    free(block); free(w);
    return give(text, out, cap);
}

// Windows' mark on a downloaded file: 0 none, 1 there (and gone after `remove`), 2 not known.
uint64_t lnxw_mark(Text path, size_t n, uint64_t take_out) {
    wchar_t *w = wide(path, n), name[2100];
    _snwprintf_s(name, 2100, _TRUNCATE, L"%ls:Zone.Identifier", w);
    free(w);
    HANDLE f = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) {
        DWORD e = GetLastError();
        return e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND || e == ERROR_INVALID_NAME ? 0 : 2;
    }
    CloseHandle(f);
    return !take_out || DeleteFileW(name) ? 1 : 2;
}

// ---- Programs ----

static void close(HANDLE h) { if (h && h != INVALID_HANDLE_VALUE) CloseHandle(h); }

static bool spawn(wchar_t *line, const wchar_t *dir, HANDLE in, HANDLE out, DWORD flags, PROCESS_INFORMATION *p) {
    STARTUPINFOW s = { .cb = sizeof s };
    if (out) { s.dwFlags = STARTF_USESTDHANDLES; s.hStdInput = in; s.hStdOutput = out; s.hStdError = out; }
    return CreateProcessW(NULL, line, NULL, NULL, out != NULL, flags, NULL, dir && dir[0] ? dir : NULL, &s, p);
}

struct Feed { HANDLE to; Text text; size_t n; };
static DWORD WINAPI feed(void *of) {
    struct Feed *f = of;
    DWORD done;
    if (f->n) WriteFile(f->to, f->text, (DWORD)f->n, &done, NULL);
    CloseHandle(f->to);
    return 0;
}

// Runs a program without a window and waits for it. What it printed is given (the
// first `cap` bytes), `code` is its exit code, all ones if it did not start.
uint64_t lnxw_run(Text line, size_t ln, Text dir, size_t dn, Text input, size_t in, uint64_t *code, uint8_t *out, size_t cap) {
    *code = NONE;
    SECURITY_ATTRIBUTES pass = { sizeof pass, NULL, TRUE };
    HANDLE their_in = NULL, my_in = NULL, their_out = NULL, my_out = NULL;
    if (!CreatePipe(&their_in, &my_in, &pass, 0)) return 0;
    if (!CreatePipe(&my_out, &their_out, &pass, 0)) { close(their_in); close(my_in); return 0; }
    SetHandleInformation(my_in, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(my_out, HANDLE_FLAG_INHERIT, 0);
    wchar_t *l = wide(line, ln), *d = wide(dir, dn);
    PROCESS_INFORMATION p;
    bool up = spawn(l, d, their_in, their_out, CREATE_NO_WINDOW, &p);
    free(l); free(d);
    close(their_in); close(their_out);
    size_t got = 0;
    if (up) {
        struct Feed f = { my_in, input, in };
        HANDLE t = CreateThread(NULL, 0, feed, &f, 0, NULL);
        uint8_t part[8192];
        DWORD n;
        while (ReadFile(my_out, part, sizeof part, &n, NULL) && n) {
            size_t take = got + n <= cap ? n : cap - got;
            memcpy(out + got, part, take);
            got += take;
        }
        WaitForSingleObject(p.hProcess, INFINITE);
        DWORD c = 0;
        GetExitCodeProcess(p.hProcess, &c);
        *code = c;
        if (t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
        CloseHandle(p.hThread); CloseHandle(p.hProcess);
    } else {
        close(my_in);
    }
    close(my_out);
    return got;
}

// Starts a program without a window; what it prints goes to a file, so that it goes on
// when this window is closed. Its handle, or 0.
uint64_t lnxw_start(Text line, size_t ln, Text dir, size_t dn, Text file, size_t fn) {
    SECURITY_ATTRIBUTES pass = { sizeof pass, NULL, TRUE };
    wchar_t *f = wide(file, fn);
    HANDLE out = CreateFileW(f, GENERIC_WRITE, FILE_SHARE_READ, &pass, CREATE_ALWAYS, 0, NULL);
    free(f);
    if (out == INVALID_HANDLE_VALUE) return 0;
    HANDLE in = CreateFileW(L"NUL", GENERIC_READ, 3, &pass, OPEN_EXISTING, 0, NULL);
    wchar_t *l = wide(line, ln), *d = wide(dir, dn);
    PROCESS_INFORMATION p;
    bool up = spawn(l, d, in, out, CREATE_NO_WINDOW, &p);
    free(l); free(d);
    close(in); close(out);
    if (!up) return 0;
    CloseHandle(p.hThread);
    return (uint64_t)(uintptr_t)p.hProcess;
}

// 1 when a started program has ended; its handle is closed then.
uint64_t lnxw_ended(uint64_t handle, uint64_t *code) {
    HANDLE p = (HANDLE)(uintptr_t)handle;
    DWORD c = 0;
    if (WaitForSingleObject(p, 0) == WAIT_TIMEOUT) return 0;
    GetExitCodeProcess(p, &c);
    *code = c;
    CloseHandle(p);
    return 1;
}

// Starts a program and leaves it: 1 if it started.
uint64_t lnxw_leave(Text line, size_t ln, Text dir, size_t dn, uint64_t after_update) {
    wchar_t *l = wide(line, ln), *d = wide(dir, dn);
    if (after_update) SetEnvironmentVariableW(L"LNX_LAUNCHER_AFTER_UPDATE", L"1");
    PROCESS_INFORMATION p;
    bool up = spawn(l, d, NULL, NULL, 0, &p);
    free(l); free(d);
    if (up) { CloseHandle(p.hThread); CloseHandle(p.hProcess); }
    return up;
}

// As administrator, waited for: 0 done, 1 refused by the player, 2 failed.
uint64_t lnxw_elevated(Text program, size_t pn, Text args, size_t an, uint64_t *code) {
    wchar_t *file = wide(program, pn), *a = wide(args, an);
    SHELLEXECUTEINFOW s = { .cbSize = sizeof s, .fMask = SEE_MASK_NOCLOSEPROCESS, .hwnd = g_window, .lpVerb = L"runas", .lpFile = file, .lpParameters = a };
    uint64_t how = 0;
    if (!ShellExecuteExW(&s)) how = GetLastError() == ERROR_CANCELLED ? 1 : 2;
    else if (!s.hProcess) how = 2;
    else {
        WaitForSingleObject(s.hProcess, INFINITE);
        DWORD c = 0;
        GetExitCodeProcess(s.hProcess, &c);
        *code = c;
        CloseHandle(s.hProcess);
    }
    free(file); free(a);
    return how;
}

// A page in the player's browser. The caller gives only its own fixed addresses.
uint64_t lnxw_browse(Text url, size_t n) {
    wchar_t *w = wide(url, n);
    INT_PTR r = !wcsncmp(w, L"https://", 8) ? (INT_PTR)ShellExecuteW(g_window, L"open", w, NULL, NULL, SW_SHOWNORMAL) : 0;
    free(w);
    return r > 32;
}

uint64_t lnxw_copy(Text text, size_t n) {
    int len = n ? MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)n, NULL, 0) : 0;
    HGLOBAL block = GlobalAlloc(GMEM_MOVEABLE, ((size_t)len + 1) * sizeof(wchar_t));
    if (!block) return 0;
    wchar_t *w = GlobalLock(block);
    if (len) MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)n, w, len);
    w[len] = 0;
    GlobalUnlock(block);
    for (int i = 0; i < 10; i++) {
        if (OpenClipboard(g_window)) {
            EmptyClipboard();
            bool ok = SetClipboardData(CF_UNICODETEXT, block) != NULL;
            CloseClipboard();
            if (!ok) GlobalFree(block);
            return ok;
        }
        Sleep(20);
    }
    GlobalFree(block);
    return 0;
}

// ---- Choosing a file or a folder: 0 a folder, 1 a file to open, 2 a file to save ----

uint64_t lnxw_pick(uint64_t kind, Text title, size_t tn, Text dir, size_t dn, Text name, size_t nn, Text what, size_t wn, Text ending, size_t en, uint8_t *out, size_t cap) {
    if (FAILED(CoInitializeEx(NULL, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE))) return 0;
    IFileDialog *d = NULL;
    uint64_t got = 0;
    HRESULT made = kind == 2 ? CoCreateInstance(&CLSID_FileSaveDialog, NULL, CLSCTX_INPROC_SERVER, &IID_IFileSaveDialog, (void **)&d)
                             : CoCreateInstance(&CLSID_FileOpenDialog, NULL, CLSCTX_INPROC_SERVER, &IID_IFileOpenDialog, (void **)&d);
    if (SUCCEEDED(made)) {
        wchar_t *t = wide(title, tn), *at = wide(dir, dn), *n = wide(name, nn), *w = wide(what, wn), *e = wide(ending, en);
        wchar_t spec[64];
        _snwprintf_s(spec, 64, _TRUNCATE, L"*.%ls", e);
        FILEOPENDIALOGOPTIONS o = 0;
        d->lpVtbl->GetOptions(d, &o);
        d->lpVtbl->SetOptions(d, o | FOS_FORCEFILESYSTEM | (kind == 0 ? FOS_PICKFOLDERS : 0));
        d->lpVtbl->SetTitle(d, t);
        if (n[0]) d->lpVtbl->SetFileName(d, n);
        if (e[0]) {
            COMDLG_FILTERSPEC f = { w, spec };
            d->lpVtbl->SetFileTypes(d, 1, &f);
            d->lpVtbl->SetDefaultExtension(d, e);
        }
        IShellItem *item = NULL;
        if (at[0] && SUCCEEDED(SHCreateItemFromParsingName(at, NULL, &IID_IShellItem, (void **)&item))) {
            d->lpVtbl->SetFolder(d, item);
            item->lpVtbl->Release(item);
        }
        item = NULL;
        if (SUCCEEDED(d->lpVtbl->Show(d, g_window)) && SUCCEEDED(d->lpVtbl->GetResult(d, &item))) {
            wchar_t *path = NULL;
            if (SUCCEEDED(item->lpVtbl->GetDisplayName(item, SIGDN_FILESYSPATH, &path))) { got = give(path, out, cap); CoTaskMemFree(path); }
            item->lpVtbl->Release(item);
        }
        free(t); free(at); free(n); free(w); free(e);
        d->lpVtbl->Release(d);
    }
    CoUninitialize();
    return got;
}

// ---- Pictures ----

// A picture (JPEG, PNG or WebP) as RGBA. `grey` gives one byte a point instead. It is
// made to fit `most_w` by `most_h` (0: as it is). Gives how many bytes that is, and
// writes them if there is room; 0 if it is no picture.
uint64_t lnxw_picture(Text file, size_t n, uint64_t most_w, uint64_t most_h, uint64_t grey, uint64_t *w, uint64_t *h, uint8_t *out, size_t cap) {
    *w = *h = 0;
    HRESULT up = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    IWICImagingFactory *f = NULL;
    IWICStream *s = NULL;
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICBitmapScaler *scaler = NULL;
    IWICFormatConverter *c = NULL;
    uint64_t need = 0;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&f))) goto end;
    if (FAILED(f->lpVtbl->CreateStream(f, &s)) || FAILED(s->lpVtbl->InitializeFromMemory(s, (BYTE *)file, (DWORD)n))) goto end;
    if (FAILED(f->lpVtbl->CreateDecoderFromStream(f, (IStream *)s, NULL, WICDecodeMetadataCacheOnDemand, &d)) || FAILED(d->lpVtbl->GetFrame(d, 0, &frame))) goto end;
    UINT iw = 0, ih = 0;
    frame->lpVtbl->GetSize(frame, &iw, &ih);
    if (!iw || !ih || iw > 20000 || ih > 20000) goto end;
    double part = 1;
    if (most_w && (double)most_w / iw < part) part = (double)most_w / iw;
    if (most_h && (double)most_h / ih < part) part = (double)most_h / ih;
    UINT ow = (UINT)(iw * part + 0.5), oh = (UINT)(ih * part + 0.5);
    if (!ow) ow = 1;
    if (!oh) oh = 1;
    *w = ow; *h = oh;
    uint64_t each = grey ? 1 : 4;
    need = (uint64_t)ow * oh * each;
    if (need > cap) goto end;
    IWICBitmapSource *from = (IWICBitmapSource *)frame;
    if (ow != iw || oh != ih) {
        if (FAILED(f->lpVtbl->CreateBitmapScaler(f, &scaler)) || FAILED(scaler->lpVtbl->Initialize(scaler, from, ow, oh, WICBitmapInterpolationModeFant))) { need = 0; goto end; }
        from = (IWICBitmapSource *)scaler;
    }
    const GUID *kind = grey ? &GUID_WICPixelFormat8bppGray : &GUID_WICPixelFormat32bppRGBA;
    if (FAILED(f->lpVtbl->CreateFormatConverter(f, &c)) || FAILED(c->lpVtbl->Initialize(c, from, kind, WICBitmapDitherTypeNone, NULL, 0, WICBitmapPaletteTypeCustom))
        || FAILED(c->lpVtbl->CopyPixels(c, NULL, (UINT)(ow * each), (UINT)need, out))) need = 0;
end:
    if (c) c->lpVtbl->Release(c);
    if (scaler) scaler->lpVtbl->Release(scaler);
    if (frame) frame->lpVtbl->Release(frame);
    if (d) d->lpVtbl->Release(d);
    if (s) s->lpVtbl->Release(s);
    if (f) f->lpVtbl->Release(f);
    if (SUCCEEDED(up)) CoUninitialize();
    return need;
}

// ---- PlayStation controllers ----

// The maker and the product of the HID device at that place, or 0 past the last one.
uint64_t lnxw_device(uint64_t at) {
    static RAWINPUTDEVICELIST list[512];
    UINT room = 512;
    UINT got = GetRawInputDeviceList(list, &room, sizeof *list);
    if (got == (UINT)-1) return 0;
    for (UINT i = 0, seen = 0; i < got; i++) {
        if (list[i].dwType != RIM_TYPEHID) continue;
        if (seen++ != at) continue;
        RID_DEVICE_INFO info = { .cbSize = sizeof info };
        UINT size = sizeof info;
        if (GetRawInputDeviceInfoW(list[i].hDevice, RIDI_DEVICEINFO, &info, &size) == (UINT)-1) return 1;
        return ((uint64_t)info.hid.dwVendorId << 32) | info.hid.dwProductId;
    }
    return 0;
}

// Shows a colour on the pads now, with the game's own SDL3.dll; `on` 0 lets them go.
// Always called from the one thread SDL was started on.
void lnxw_light(Text dll, size_t n, uint64_t on, uint64_t rgb) {
    static HMODULE sdl;
    static bool started;
    static struct { uint32_t id; void *pad; } pads[8];
    static int count;
    static bool (*init)(uint32_t); static void (*quit)(void); static void (*update)(void);
    static uint32_t *(*ids)(int *); static void (*release)(void *); static void *(*open)(uint32_t);
    static void (*shut)(void *); static uint16_t (*vendor)(void *); static bool (*led)(void *, uint8_t, uint8_t, uint8_t);
    if (!on) {
        for (int i = 0; i < count; i++) shut(pads[i].pad);
        count = 0;
        if (started) quit();
        started = false;
        return;
    }
    if (!sdl) {
        wchar_t *w = wide(dll, n);
        HMODULE m = LoadLibraryW(w);
        free(w);
        if (!m) return;
        init = (void *)GetProcAddress(m, "SDL_Init"); quit = (void *)GetProcAddress(m, "SDL_Quit");
        update = (void *)GetProcAddress(m, "SDL_UpdateGamepads"); ids = (void *)GetProcAddress(m, "SDL_GetGamepads");
        release = (void *)GetProcAddress(m, "SDL_free"); open = (void *)GetProcAddress(m, "SDL_OpenGamepad");
        shut = (void *)GetProcAddress(m, "SDL_CloseGamepad"); vendor = (void *)GetProcAddress(m, "SDL_GetGamepadVendor");
        led = (void *)GetProcAddress(m, "SDL_SetGamepadLED");
        if (!init || !quit || !update || !ids || !release || !open || !shut || !vendor || !led) return;
        sdl = m;
    }
    if (!started && !(started = init(0x2000))) return;
    update();
    int all = 0;
    uint32_t *list = ids(&all);
    for (int i = 0; list && i < all; i++) {
        bool known = false;
        for (int k = 0; k < count; k++) known |= pads[k].id == list[i];
        if (known || count == 8) continue;
        void *pad = open(list[i]);
        if (!pad) continue;
        if (vendor(pad) == 0x054c) { pads[count].id = list[i]; pads[count++].pad = pad; } else shut(pad);
    }
    if (list) release(list);
    for (int i = 0; i < count; i++) led(pads[i].pad, (uint8_t)(rgb >> 16), (uint8_t)(rgb >> 8), (uint8_t)rgb);
}

// ---- The window ----

// Of pkg/ui's Windows host (ui_win.h).
uint32_t blood_win_set_titlebar(void *hwnd, float height_pt, uint32_t flags, const float *client_rects_xywh, uint32_t rect_count);
void *blood_win_hwnd_for_host(uint64_t host);
void blood_win_wake_ui(void);

// The window looks again at once; from any thread.
void lnxw_wake(void) { blood_win_wake_ui(); }
void lnxw_exit(void) { ExitProcess(0); }

static const uint8_t k_icon[] = {
#embed "../../icons/icon.ico"
};

static volatile LONG64 g_caught;
static volatile LONG g_armed, g_backs;

// Takes the next key, mouse button or turn of the wheel while a key is asked for, and
// counts presses of the mouse's back button, which the window itself does not pass on.
static LRESULT CALLBACK watch(HWND h, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR data) {
    (void)id; (void)data;
    if (g_armed) {
        LONG64 got = 0;
        switch (msg) {
        case WM_KEYDOWN: case WM_SYSKEYDOWN: got = (LONG64)w; break;
        case WM_KEYUP: case WM_SYSKEYUP: case WM_CHAR: case WM_SYSCHAR: return 0;
        case WM_MBUTTONDOWN: got = 0x103; break;
        case WM_XBUTTONDOWN: got = HIWORD(w) == XBUTTON1 ? 0x104 : 0x105; break;
        case WM_MOUSEWHEEL: got = GET_WHEEL_DELTA_WPARAM(w) > 0 ? 0x106 : 0x107; break;
        }
        if (got) { g_caught = got; g_armed = 0; PostMessageW(h, WM_NULL, 0, 0); return 0; }
    }
    if (msg == WM_XBUTTONUP && HIWORD(w) == XBUTTON1) { InterlockedIncrement(&g_backs); return TRUE; }
    if (msg == WM_NCDESTROY) { g_window = NULL; RemoveWindowSubclass(h, watch, 1); }
    return DefSubclassProc(h, msg, w, l);
}

static HICON icon(int size) {
    const uint8_t *best = NULL;
    int near_by = 1 << 30;
    for (int i = 0; i < *(const uint16_t *)(k_icon + 4); i++) {
        const uint8_t *e = k_icon + 6 + i * 16;
        int w = e[0] ? e[0] : 256, far_off = w >= size ? w - size : 1000 + size - w;
        if (far_off < near_by) { near_by = far_off; best = e; }
    }
    if (!best) return NULL;
    DWORD len, at;
    memcpy(&len, best + 8, 4); memcpy(&at, best + 12, 4);
    return CreateIconFromResourceEx((BYTE *)k_icon + at, len, TRUE, 0x30000, size, size, 0);
}

// Called once with the window: its icon, and the watch over keys and the back button.
void lnxw_window(uint64_t host) {
    HWND h = blood_win_hwnd_for_host(host);
    if (!h) return;
    g_window = h;
    SetWindowSubclass(h, watch, 1, 0);
    UINT dpi = GetDpiForWindow(h);
    SendMessageW(h, WM_SETICON, ICON_BIG, (LPARAM)icon(MulDiv(32, dpi, 96)));
    SendMessageW(h, WM_SETICON, ICON_SMALL, (LPARAM)icon(MulDiv(16, dpi, 96)));
}

// The head of the window, by which it is moved: what of it is pressed instead, as x, y, width, height.
uint64_t lnxw_head(float height, const float *rects, size_t n) {
    return g_window ? blood_win_set_titlebar(g_window, height, 0, rects, (uint32_t)(n / 4)) : 0;
}

// Asks for a key, or stops asking.
void lnxw_catch(uint64_t on) { g_caught = 0; g_armed = on != 0; }

// The key that was pressed, once: Windows' number, or 0x103 on for the mouse.
uint64_t lnxw_caught(void) { return (uint64_t)InterlockedExchange64(&g_caught, 0); }

uint64_t lnxw_backs(void) { return (uint64_t)InterlockedExchange(&g_backs, 0); }
