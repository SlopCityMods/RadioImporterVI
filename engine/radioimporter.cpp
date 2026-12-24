// RadioImporter: puts any number of imported stations on GTA VI's radio wheel. Made by RadioImporter.exe, which writes radio-importer\stations.txt.
// Loaded from plugins\ by VISE, uses VISE's ViceHook.dll for natives. Game build 1.0.2.1 only; any other build is left alone.
//
// How a station gets on the wheel: the game's radio manager (pointer at +AB5CDF8) holds every station object:
//   +8 name/logo table, +10 its count, +12 its capacity, +40 station pointers, +840 station count, +964 stations on the wheel, +978 "sort again".
//   station +360 = its settings: +1 flags (bits 2-3 = 1: locked, bits 4-5 = 1: hidden), +8 name hash, +C place in the order, +3C track lists.
// Most stations are never on the wheel. Each imported station takes one of those, clears its locked / hidden flags and goes after the last one.
// Its own sound is muted in the player's car and our WAV is played instead. Names, logos and the words of song titles come from scripts\radio-importer.luau.
// Titles: a station has two song slots (list at +14 / +18). Each slot holds its own little list "from this moment, song number N" (+BC count, +C0 list),
//   and the wheel shows the texts "NS" and "NA". We put our song's number there. The list itself stays the game's: it frees it when the song ends.
// Volume: ours follows the radio and master sliders in the game's settings, and the volume Custom Radio gives the game's stations. Both are only read.
// Own row (off unless own_row=1 is in the ini; the button never worked in the real game): the wheel asks the game four things: how many stations, which one is number N, which number is on, in my car / in that car. With own_row=1 those
//   answers cover either the game's stations or ours, whichever the tuned one belongs to, and a button jumps to the other set. The game's list stays whole.
//   The wheel asks once, as it opens, and has no "closed" to look for. So it counts as open while the button that opened it (left on the D-pad) stays down.
//   After the switch it has to ask again: VISE's controller driver hides that button from the game for a moment, so the wheel closes and opens by itself.
//   For that, one call in each of those four natives is pointed at our code (kAsk). No other game code is changed.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <timeapi.h>
#include <xaudio2.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <algorithm>
#include <atomic>
#include <xinput.h>
#pragma comment(lib, "xaudio2.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "ole32.lib")
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32; typedef uint64_t u64; typedef int16_t i16;

static const u32 kStamp = 0x6AF783D4, kImageSize = 0x0B06D000, kManager = 0xAB5CDF8, kLockFn = 0x2460AB0, kSortFn = 0x245DB04;
static const u32 kOrder = 40000;                            // behind all of the game's own (1000 to 23000): it sorts the wheel by this again whenever a station is unlocked
static const u32 kNotThese[] = {0xF2082835 /*Custom Radio is a copy of it*/, 0x914C61B6 /*its hidden track*/, 0x106C5F3A /*The Beat borrows it*/, 0x12533170 /*West Coast Classics borrows it*/};
static const u32 kSliders = 0x9F15E94, kMaster = 0x9F15EAC;    // the volume settings, whole numbers 0-10; the second slider is the radio. The game plays the radio at slider * master / 100
static const u32 kTrackKind = 0x61DA120;                    // what a song slot starts with
static const u32 kBeatLabel = 0xF0D8CABC, kWestLabel = 0x4CCD2013;   // the names of those two stations
struct Row { u32 station, label; u64 picture; u32 pictureName, pad; };
static_assert(sizeof(Row) == 24, "row");

static HMODULE g_self; static u8* g_base; static wchar_t g_dir[MAX_PATH];
static SRWLOCK g_logLock = SRWLOCK_INIT; static char g_logText[8192]; static int g_logLen;
static void say(const char* f, ...) {                        // only notes the line; logger() writes it, so the game never waits for the disk
    char t[512]; SYSTEMTIME c; GetLocalTime(&c); int n = sprintf_s(t, "%02d:%02d:%02d ", c.wHour, c.wMinute, c.wSecond);
    va_list a; va_start(a, f); int k = _vsnprintf_s(t + n, sizeof t - n - 1, _TRUNCATE, f, a); va_end(a); n = k < 0 ? (int)strlen(t) : n + k; t[n++] = '\n';
    AcquireSRWLockExclusive(&g_logLock); if (g_logLen + n <= (int)sizeof g_logText) { memcpy(g_logText + g_logLen, t, n); g_logLen += n; } ReleaseSRWLockExclusive(&g_logLock);
}
static DWORD WINAPI logger(void*) {
    static char out[sizeof g_logText]; wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\radio-importer.log", g_dir);
    for (;; Sleep(50)) {
        AcquireSRWLockExclusive(&g_logLock); int n = g_logLen; memcpy(out, g_logText, n); g_logLen = 0; ReleaseSRWLockExclusive(&g_logLock);
        if (!n) continue; if (FILE* o = _wfsopen(p, L"ab", _SH_DENYNO)) { fwrite(out, 1, n, o); fclose(o); }
    }
}

// ---------------------------------------------------------------- settings (radio-importer.ini, read again while the game runs)
static std::atomic<float> g_volume{0.8f}, g_outside{0.7f}, g_range{35.f}; static std::atomic<bool> g_enabled{true}, g_ownRow{false}, g_debug{false};
static std::atomic<int> g_most{30};                         // most stations the wheel gets at once (0 = all)
static std::atomic<u32> g_button{XINPUT_GAMEPAD_RIGHT_THUMB}, g_key{'T'};
static std::atomic<float> g_wheelVolume{1.f};                // Custom Radio's volume for the game's stations, changed with its buttons on the wheel
static void wheelVolume() {
    static FILETIME last; static bool there; wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\..\\plugins\\gta6-custom-radio\\radio.ini", g_dir);
    WIN32_FILE_ATTRIBUTE_DATA d; if (!GetModuleHandleW(L"gta6-custom-radio.asi") || !GetFileAttributesExW(p, GetFileExInfoStandard, &d)) { g_wheelVolume = 1.f; there = false; return; }
    if (there && !CompareFileTime(&d.ftLastWriteTime, &last)) return;
    FILE* f = _wfsopen(p, L"r", _SH_DENYNO); if (!f) return;       // being saved: look again soon
    char line[1024]; int v = -1; while (fgets(line, sizeof line, f)) if (!strncmp(line, "game_radio_volume=", 18)) v = atoi(line + 18);
    fclose(f); if (v < 0) return; last = d.ftLastWriteTime; there = true; g_wheelVolume = std::min(v, 100) / 100.f;
}
static void settings() {
    wchar_t p[MAX_PATH], b[64]; swprintf_s(p, L"%s\\radio-importer.ini", g_dir);
    static FILETIME last; WIN32_FILE_ATTRIBUTE_DATA d; if (!GetFileAttributesExW(p, GetFileExInfoStandard, &d) || !CompareFileTime(&d.ftLastWriteTime, &last)) return;
    last = d.ftLastWriteTime;
    auto num = [&](const wchar_t* k, float def, float lo, float hi) { GetPrivateProfileStringW(L"radio", k, L"", b, 64, p); wchar_t* e; float v = wcstof(b, &e); return e == b ? def : std::min(hi, std::max(lo, v)); };
    g_enabled = num(L"enabled", 1, 0, 1) != 0; g_volume = num(L"volume", 80, 0, 100) / 100.f;
    g_outside = num(L"outside_volume", 70, 0, 100) / 100.f; g_range = num(L"outside_range", 35, 5, 100);
    g_ownRow = num(L"own_row", 0, 0, 1) != 0; g_debug = num(L"debug", 0, 0, 1) != 0;
    { int most = (int)num(L"wheel_max", 30, 0, 256); g_most = most && most < 8 ? 8 : most; }
    static const struct { const wchar_t* name; u32 bit; } kButtons[] = {{L"RS", XINPUT_GAMEPAD_RIGHT_THUMB}, {L"LS", XINPUT_GAMEPAD_LEFT_THUMB}, {L"X", XINPUT_GAMEPAD_X}, {L"Y", XINPUT_GAMEPAD_Y}, {L"B", XINPUT_GAMEPAD_B}, {L"BACK", XINPUT_GAMEPAD_BACK}, {L"NONE", 0}};
    GetPrivateProfileStringW(L"radio", L"row_button", L"RS", b, 64, p); for (auto& k : kButtons) if (!_wcsicmp(b, k.name)) g_button = k.bit;
    GetPrivateProfileStringW(L"radio", L"row_key", L"T", b, 64, p); wchar_t k = towupper(b[0]); g_key = !b[1] && ((k >= L'A' && k <= L'Z') || (k >= L'0' && k <= L'9')) ? k : 0;
}

// ---------------------------------------------------------------- the stations: stations.txt, one per line: id, name hash, picture hash, picture name hash, loudness
struct Show {
    char id[64]; u32 key, label, pictureName; u64 picture; float gain;
    HANDLE file; u32 rate, channels, block, perBlock; u64 dataAt, frames;       // IMA ADPCM: "perBlock" frames in every "block" bytes
    struct Song { u32 ms, number; } *songs; u32 songCount, now;                 // from <id>.songs; "now" is the one that is on
    std::atomic<u64> place; double carry; u32 station, before; bool told; u8* object;                          // the frame it is at; the game's station it borrows
};
static const int kMax = 100; static Show g_shows[kMax]; static int g_count;
static u32 joaat(const char* s) { u32 h = 0; for (; *s; s++) { h += (u8)((*s >= 'A' && *s <= 'Z') ? *s + 32 : *s); h += h << 10; h ^= h >> 6; } h += h << 3; h ^= h >> 11; return h + (h << 15); }
static bool readAt(HANDLE f, u64 at, void* to, u32 n) { OVERLAPPED o = {}; o.Offset = (DWORD)at; o.OffsetHigh = (DWORD)(at >> 32); DWORD got = 0; return ReadFile(f, to, n, &got, &o) && got == n; }
static bool openShow(Show& s) {
    wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\%hs.wav", g_dir, s.id);
    s.file = CreateFileW(p, GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (s.file == INVALID_HANDLE_VALUE) { say("%s: its wav is missing; left out", s.id); return false; }
    LARGE_INTEGER size; GetFileSizeEx(s.file, &size); u8 h[12], f[20] = {}; bool ok = readAt(s.file, 0, h, 12) && !memcmp(h, "RIFF", 4) && !memcmp(h + 8, "WAVE", 4), fmt = false;
    for (u64 at = 12; ok && at + 8 <= (u64)size.QuadPart;) {
        u8 c[8]; if (!readAt(s.file, at, c, 8)) break; u32 n = *(u32*)(c + 4);
        if (!memcmp(c, "fmt ", 4) && n >= 20) fmt = readAt(s.file, at + 8, f, 20);
        if (!memcmp(c, "data", 4)) {
            s.channels = *(u16*)(f + 2); s.rate = *(u32*)(f + 4); s.block = *(u16*)(f + 12); s.perBlock = *(u16*)(f + 18); s.dataAt = at + 8;
            if (fmt && *(u16*)f == 0x11 && (s.channels == 1 || s.channels == 2) && s.rate >= 8000 && s.rate <= 96000 && s.block > 4 * s.channels && s.block % (4 * s.channels) == 0 && s.perBlock == (s.block / (4 * s.channels) - 1) * 8 + 1)
                s.frames = std::min<u64>(n, size.QuadPart - s.dataAt) / s.block * s.perBlock;
            break;
        }
        at += 8 + (u64)n + (n & 1);
    }
    if (!s.frames) { say("%s: its wav is not one this mod made; left out", s.id); CloseHandle(s.file); return false; }
    return true;
}
static void readSongs(Show& s) {
    wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\%hs.songs", g_dir, s.id); FILE* f = _wfsopen(p, L"r", _SH_DENYNO); if (!f) return;
    s.songs = (Show::Song*)calloc(1000, sizeof(Show::Song)); u32 ms, n;
    while (s.songs && s.songCount < 1000 && fscanf_s(f, "%u %u", &ms, &n) == 2) s.songs[s.songCount++] = {ms, n};
    fclose(f);
}
static void readStations() {
    wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\stations.txt", g_dir); FILE* f = _wfsopen(p, L"r", _SH_DENYNO); if (!f) { say("stations.txt is missing; nothing changed"); return; }
    char line[512];
    while (g_count < kMax && fgets(line, sizeof line, f)) {
        Show& s = g_shows[g_count]; s.gain = 1; s.frames = 0;
        if (sscanf_s(line, "%63s %x %llx %x %f", s.id, (unsigned)sizeof s.id, &s.label, &s.picture, &s.pictureName, &s.gain) < 4 || strpbrk(s.id, "\\/:")) continue;
        s.key = joaat(s.id); s.gain = std::min(1.f, std::max(0.05f, s.gain)); if (openShow(s)) { readSongs(s); say("%s: %.1f minutes, %u Hz", s.id, s.frames / 60.0 / s.rate, s.rate); g_count++; }
    }
    if (g_count == kMax && fgets(line, sizeof line, f)) say("more than %d stations: the rest is left out", kMax);
    fclose(f);
}
static void places(bool save) {                             // remembers where every station is between game starts
    wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\places.txt", g_dir); FILE* f = nullptr;
    if (save) { if (!_wfopen_s(&f, p, L"w") && f) { for (int i = 0; i < g_count; i++) fprintf(f, "%s %llu\n", g_shows[i].id, g_shows[i].place.load()); fclose(f); } return; }
    for (int i = 0; i < g_count; i++) g_shows[i].place = (u64)g_shows[i].key * 7919 % g_shows[i].frames;      // the first time, every station is somewhere in its show already
    if (!_wfopen_s(&f, p, L"r") && f) { char id[64]; u64 v; while (fscanf_s(f, "%63s %llu", id, (unsigned)sizeof id, &v) == 2) for (int i = 0; i < g_count; i++) if (!strcmp(id, g_shows[i].id)) g_shows[i].place = v % g_shows[i].frames; fclose(f); }
}

static std::atomic<bool> g_keep{false};
static void borrowed(bool save) {                            // each station borrows the same one of the game's every time: cars and saves remember a station by it
    wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\borrowed.txt", g_dir); FILE* f = nullptr;
    if (save) { if (!_wfopen_s(&f, p, L"w") && f) { for (int i = 0; i < g_count; i++) if (u32 h = g_shows[i].station ? g_shows[i].station : g_shows[i].before) fprintf(f, "%s %08X\n", g_shows[i].id, h); fclose(f); } return; }
    if (!_wfopen_s(&f, p, L"r") && f) { char id[64]; u32 h; while (fscanf_s(f, "%63s %x", id, (unsigned)sizeof id, &h) == 2) for (int i = 0; i < g_count; i++) if (!strcmp(id, g_shows[i].id)) g_shows[i].before = h; fclose(f); }
}

// ---------------------------------------------------------------- the player: streams the station that is on
static const int kStep[89] = {7,8,9,10,11,12,13,14,16,17,19,21,23,25,28,31,34,37,41,45,50,55,60,66,73,80,88,97,107,118,130,143,157,173,190,209,230,253,279,307,337,371,408,449,494,544,598,658,724,796,876,963,1060,1166,1282,1411,1552,1707,1878,2066,2272,2499,2749,3024,3327,3660,4026,4428,4871,5358,5894,6484,7132,7845,8630,9493,10442,11487,12635,13899,15289,16818,18500,20350,22385,24623,27086,29794,32767};
static void unpack(const u8* in, i16* out, u32 channels, u32 block) {      // one block of IMA ADPCM
    static const int move[8] = {-1,-1,-1,-1,2,4,6,8};
    for (u32 c = 0; c < channels; c++) {
        int v = *(const i16*)(in + c * 4), x = std::min<int>(88, in[c * 4 + 2]); i16* o = out + c; *o = (i16)v; o += channels;
        for (u32 at = (channels + c) * 4; at < block; at += channels * 4) for (u32 k = 0; k < 8; k++) {
            int n = (in[at + k / 2] >> (k & 1) * 4) & 15, step = kStep[x], d = step >> 3; if (n & 1) d += step >> 2; if (n & 2) d += step >> 1; if (n & 4) d += step;
            v = std::min(32767, std::max(-32768, n & 8 ? v - d : v + d)); x = std::min(88, std::max(0, x + move[n & 7])); *o = (i16)v; o += channels;
        }
    }
}
static std::atomic<int> g_want{-1}, g_sounding{-1}; static std::atomic<bool> g_muffled{false}; static std::atomic<float> g_level{0.f};
static std::atomic<u64> g_beat{0};                           // time of the last script tick: ticks stop while the game is paused
static std::atomic<bool> g_broken{false};
static IXAudio2* g_xa; static IXAudio2MasteringVoice* g_master;
struct Watch : IXAudio2EngineCallback {
    void STDMETHODCALLTYPE OnProcessingPassStart() override {}
    void STDMETHODCALLTYPE OnProcessingPassEnd() override {}
    void STDMETHODCALLTYPE OnCriticalError(HRESULT) override { g_broken = true; }
} g_watch;
static bool engine() {
    g_master = nullptr; if (g_xa) { g_xa->Release(); g_xa = nullptr; }
    if (FAILED(XAudio2Create(&g_xa))) return false;
    g_xa->RegisterForCallbacks(&g_watch); g_broken = false;
    return SUCCEEDED(g_xa->CreateMasteringVoice(&g_master, XAUDIO2_DEFAULT_CHANNELS, XAUDIO2_DEFAULT_SAMPLERATE, 0, nullptr, nullptr, AudioCategory_GameMedia));
}
static DWORD WINAPI player(void*) {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED); timeBeginPeriod(1);
    const u32 kBufs = 4; u8* in = nullptr; i16* mem = nullptr; size_t inSize = 0, memSize = 0;
    IXAudio2SourceVoice* voice = nullptr; bool up = engine(); int on = -1; u32 turn = 0; u64 startPlace = 0, readPlace = 0, retry = 0; float vol = 0, cut = 1;
    if (!up) say("no sound output yet; will keep trying");
    for (;; Sleep(10)) {
        u64 now = GetTickCount64();
        if (!up || g_broken) { on = -1; voice = nullptr; g_sounding = -1; if (now > retry) { retry = now + 2000; up = engine(); if (up) say("sound output restarted"); } continue; }
        int want = now - g_beat < 300 ? g_want.load() : -1;  // quiet while the game is paused or loading
        if (on < 0) {
            if (want < 0) continue;
            Show& s = g_shows[want]; u32 blocks = std::max<u32>(1, s.rate / 10 / s.perBlock), frames = blocks * s.perBlock;
            size_t a = blocks * (size_t)s.block, b = (size_t)frames * s.channels * 2 * kBufs;
            if (a > inSize) { free(in); in = (u8*)malloc(a); inSize = in ? a : 0; } if (b > memSize) { free(mem); mem = (i16*)malloc(b); memSize = mem ? b : 0; } if (!in || !mem) continue;
            WAVEFORMATEX f = {WAVE_FORMAT_PCM, (WORD)s.channels, s.rate, s.rate * s.channels * 2, (WORD)(s.channels * 2), 16, 0};
            if (FAILED(g_xa->CreateSourceVoice(&voice, &f, XAUDIO2_VOICE_USEFILTER))) { voice = nullptr; continue; }
            startPlace = readPlace = s.place / s.perBlock * s.perBlock; vol = 0; cut = 1; voice->SetVolume(0); on = want; g_sounding = on; voice->Start();
        }
        Show& s = g_shows[on]; u32 blocks = std::max<u32>(1, s.rate / 10 / s.perBlock), frames = blocks * s.perBlock;
        XAUDIO2_VOICE_STATE st; voice->GetState(&st);
        while (st.BuffersQueued < kBufs) {
            i16* b = mem + (size_t)(turn++ % kBufs) * frames * s.channels; u32 n = (u32)std::min<u64>(blocks, (s.frames - readPlace) / s.perBlock);
            if (readAt(s.file, s.dataAt + readPlace / s.perBlock * s.block, in, n * s.block)) for (u32 k = 0; k < n; k++) unpack(in + k * s.block, b + (size_t)k * s.perBlock * s.channels, s.channels, s.block);
            else memset(b, 0, (size_t)frames * s.channels * 2);
            XAUDIO2_BUFFER x = {}; x.AudioBytes = n * s.perBlock * s.channels * 2; x.pAudioData = (BYTE*)b; if (FAILED(voice->SubmitSourceBuffer(&x))) break;
            readPlace = (readPlace + n * s.perBlock) % s.frames; st.BuffersQueued++;
        }
        s.place = (startPlace + st.SamplesPlayed) % s.frames;
        float to = want == on ? g_level.load() * s.gain : 0.f; vol += std::min(0.05f, std::max(-0.05f, to - vol)); voice->SetVolume(vol);
        float c = g_muffled ? 0.12f : 1.f; if (c != cut) { cut = c; XAUDIO2_FILTER_PARAMETERS f = {LowPassFilter, c, 1.f}; voice->SetFilterParameters(&f); }
        if (want != on && vol <= 0.f) { voice->DestroyVoice(); voice = nullptr; on = -1; g_sounding = -1; }
    }
}

// ---------------------------------------------------------------- putting them on the wheel
static bool readable(const void* p, size_t n) {
    // Not VirtualQuery: it walks the whole block around the address, and the emulator's blocks are 400 MB: up to 40 ms a call.
    u8 b; SIZE_T got; if ((u64)p < 0x10000) return false; HANDLE me = GetCurrentProcess();
    return ReadProcessMemory(me, p, &b, 1, &got) && ReadProcessMemory(me, (const u8*)p + n - 1, &b, 1, &got);
}
// Behind the last row of the name/logo table, for scripts\radio-importer.luau: which station each show borrowed and where it is.
// Older station mods leave a note of their own behind their table, and their scripts look for it behind the newest one. So theirs is copied there, ours follows.
struct Entry { volatile u32 key, station, ms, playing; };
struct Note { u8 theirs[32]; char magic[8]; volatile u32 count, pad; Entry e[1]; };
static Row* g_rows; static Note* g_note; static u8* g_theirs; static u32 g_theirSize;
static u8* asset(u8* s) { return *(u8**)(s + 0x360); }
static bool off(u32 flags) { return (flags & 0xC) == 4 || (flags & 0x30) == 0x10; }
static Row* rowOf(u8* m, u32 h) { Row* r = *(Row**)(m + 8); u16 n = *(u16*)(m + 0x10); for (u16 i = 0; r && i < n; i++) if (r[i].station == h) return r + i; return nullptr; }
struct Mark { volatile u32 ms, number; };
static u32 marksOf(u8* s, int slot, Mark** list) {           // a station's song slot: its title list, 0 when it has none
    if (slot >= (int)std::min<u32>(8, *(u32*)(s + 0x14))) return 0;
    u8* t = (*(u8***)(s + 0x18))[slot]; if (*(u8**)t != g_base + kTrackKind) return 0;
    u32 n = *(volatile u32*)(t + 0xBC); *list = *(Mark* volatile*)(t + 0xC0); return n <= 64 && *list ? n : 0;
}
static bool titled(u8* s) {                                  // both songs it has ready carry a title
    __try { Mark* l; for (int i = 0; i < 2; i++) if (!marksOf(s, i, &l) || l[0].number < 2) return false; return true; } __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}
static void stamp(Show& s) {                                 // our song's number in both slots
    if (!s.object || !s.songCount) return;
    u32 ms = (u32)(s.place * 1000 / s.rate); if (ms < s.songs[s.now].ms) s.now = 0; while (s.now + 1 < s.songCount && ms >= s.songs[s.now + 1].ms) s.now++;
    u32 number = s.songs[s.now].number;
    __try {
        if (*(u32*)(asset(s.object) + 8) != s.station) return;
        for (int i = 0; i < 8; i++) { Mark* l; u32 n = marksOf(s.object, i, &l); for (u32 k = 0; k < n; k++) if (l[k].number != number) { l[k].number = number; if (!k) l[k].ms = 0; } }
    } __except (EXCEPTION_EXECUTE_HANDLER) {}
}
static bool taken(u32 h) { for (int i = 0; i < g_count; i++) if (g_shows[i].station == h) return true; return false; }
static u32 pick(u8* m, bool any, u32* found, u32 only = 0) { // a station that is never on the wheel and that nothing on the wheel depends on; "any": also one without titles; "only": that one, if it still will do
    u32 count = *(u32*)(m + 0x840), wheel = *(u32*)(m + 0x964), best = 0; if (found) *found = 0;
    for (u32 i = wheel; i < count; i++) {
        u8* s = *(u8**)(m + 0x40 + i * 8ull); if (!readable(s, 0x660)) continue; u8* a = asset(s); if (!readable(a, 0x40)) continue;
        u32 h = *(u32*)(a + 8), lists = *(u32*)(a + 0x3C);
        if (*a != 0x10 || !h || (only && h != only) || !off(*(u32*)(a + 1)) || !lists || lists > 32 || !*(u64*)(s + 0x380)) continue;
        if (std::find(std::begin(kNotThese), std::end(kNotThese), h) != std::end(kNotThese) || taken(h) || rowOf(m, h)) continue;   // has a name and logo: the story may unlock it
        if (!only && !found) { bool kept = false; for (int k = 0; k < g_count; k++) kept |= !g_shows[k].station && g_shows[k].before == h; if (kept) continue; }   // another station's, from last time
        if (!any && !titled(s)) continue;
        if (found) ++*found;
        if (!best || h < best) best = h;
    }
    return best;
}
static int indexOf(u8* m, u32 h) { u32 n = *(u32*)(m + 0x840); for (u32 i = 0; i < n; i++) { u8* s = *(u8**)(m + 0x40 + i * 8ull); if (s && asset(s) && *(u32*)(asset(s) + 8) == h) return (int)i; } return -1; }
static bool addRows(u8* m) {                                 // one new table with a row for every station of ours
    Row* old = *(Row**)(m + 8); u16 n = *(u16*)(m + 0x10); if (!old || !n || n > 400 || !readable(old, n * sizeof(Row))) return false;
    Row* t = (Row*)VirtualAlloc(nullptr, (n + g_count) * sizeof(Row) + sizeof(Note) + g_count * sizeof(Entry), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); if (!t) return false;
    memcpy(t, old, n * sizeof(Row)); u16 k = n;
    for (int i = 0; i < g_count; i++) { Show& s = g_shows[i]; if (s.station && !rowOf(m, s.station)) t[k++] = Row{s.station, s.label, s.picture, s.pictureName, 0}; }
    if (k == n) { VirtualFree(t, 0, MEM_RELEASE); return true; }
    Note* note = (Note*)(t + k); u8* behind = (u8*)(old + n);
    if (behind != (u8*)g_note) { g_theirs = nullptr; if (readable(behind, 32) && (!memcmp(behind, "WCCLASSI", 8) || !memcmp(behind, "BEAT1027", 8))) { g_theirs = behind; g_theirSize = *behind == 'W' ? 32 : 16; } }
    if (g_theirs) memcpy(note->theirs, g_theirs, g_theirSize);
    memcpy(note->magic, "RADIOIMP", 8); note->count = g_count; for (int i = 0; i < g_count; i++) { note->e[i].key = g_shows[i].key; note->e[i].station = g_shows[i].station; }
    *(Row* volatile*)(m + 8) = t; MemoryBarrier(); *(volatile u16*)(m + 0x12) = k; *(volatile u16*)(m + 0x10) = k;   // the longer table first, then its length
    g_rows = t; g_note = note; return true;
}
static bool isIn(u8* m, u32 label) {                         // another station mod's station is on the wheel
    __try {
        Row* t = *(Row**)(m + 8); u16 n = *(u16*)(m + 0x10); if (!n || n > 400 || !readable(t, n * sizeof(Row))) return false;
        for (u16 i = 0; i < n; i++) if (t[i].label == label) { int k = indexOf(m, t[i].station); return k >= 0 && k < *(int*)(m + 0x964); }
    } __except (EXCEPTION_EXECUTE_HANDLER) {}
    return false;
}
enum { kWait, kOk, kAdded, kNo };
static int ensure() {                                        // on the script tick: at most one station a time; does nothing when all are in place
    __try {
        u8* m = *(u8**)(g_base + kManager); if (!readable(m, 0x980)) return kWait;
        u32 count = *(u32*)(m + 0x840), wheel = *(u32*)(m + 0x964);
        if (count < 30 || count > 256 || wheel < 5 || wheel >= count) return kWait;
        bool rows = true, none = true;
        for (int i = 0; i < g_count; i++) { Show& s = g_shows[i]; if (!s.station && s.before) { s.station = pick(m, true, nullptr, s.before); if (!s.station) s.before = 0; } }
        for (int songs = 1; songs >= 0; songs--) for (int i = 0; i < g_count; i++) {   // those with song titles choose first: not every spare station can show titles
            Show& s = g_shows[i]; if ((s.songCount > 0) != (songs == 1)) continue;
            if (!s.station && !(s.station = pick(m, false, nullptr)) && !(s.station = pick(m, true, nullptr)) && !s.told) { s.told = true; say("%s: no unused station left for it", s.id); }
            if (s.station) { none = false; rows = rows && rowOf(m, s.station); }
        }
        for (int i = 0; i < g_count; i++) { Show& s = g_shows[i]; if (s.station && s.before != s.station) { s.before = s.station; g_keep = true; } }
        if (none || (!rows && !addRows(m))) return kNo;
        for (int i = 0; i < g_count; i++) { Show& s = g_shows[i]; int k = s.station ? indexOf(m, s.station) : -1; s.object = k < 0 ? nullptr : *(u8**)(m + 0x40 + k * 8ull); }
        for (int i = 0; i < g_count; i++) {
            Show& w = g_shows[i]; if (!w.station) continue; int k = indexOf(m, w.station); if (k < 0 || k < (int)wheel) continue;
            u8* s = *(u8**)(m + 0x40 + k * 8ull); u8* a = asset(s); u8** list = (u8**)(m + 0x40); *(volatile u32*)(a + 0xC) = kOrder + i;
            list[k] = list[wheel]; list[wheel] = s;
            *(volatile u32*)(a + 1) &= ~0x3Cu;               // from here on the game itself counts it as a wheel station
            InterlockedCompareExchange((volatile LONG*)(m + 0x964), (LONG)wheel + 1, (LONG)wheel);
            say("%s: on the wheel as %08X (wheel now %u, stations %u)", w.id, w.station, wheel + 1, count);
            return kAdded;
        }
        return kOk;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return kNo; }
}

// ---------------------------------------------------------------- what the wheel is told: at most so many stations, or the imported ones in their own row
struct Ask { u32 at, was; };                                 // a call in one of the wheel's natives, and what it calls
static const Ask kAsk[] = {{0x4BF464E, 0x4C08390}, {0x4BF4A6C, 0x4C07DD0}, {0x4BF493E, 0x4C07EA0}, {0x4BF510E, 0x17F1F60}, {0x4BF4A17, 0x4C07E20}};
enum { kNum, kName, kIndex, kCarIndex, kInfo, kAsks };
static u32 (*askNum)(); static u32* (*askName)(u32*, u32); static int (*askIndex)(); static int (*askCarIndex)(void*); static void (*askInfo)(u32, void*);
static volatile LONG g_asked[kAsks]; static std::atomic<bool> g_split{false}; static std::atomic<int> g_row{0};      // g_row: 0 = the game's stations, 1 = ours
static std::atomic<u64> g_wheelAt{0};
static int setOf(u8* m, int k) { u32 h = *(u32*)(asset(*(u8**)(m + 0x40 + k * 8ull)) + 8); for (int i = 0; i < g_count; i++) if (g_shows[i].station == h) return 1; return 0; }
static u8* wheelOf(int* n) { u8* m = *(u8**)(g_base + kManager); *n = m ? *(int*)(m + 0x964) : 0; return m && *n > 0 && *n <= 256 ? m : nullptr; }
static int placeIn(u8* m, int n, int k) {                    // number on the whole wheel -> number in its own row
    if (k < 0 || k >= n) return k;                           // 255: the radio is off; -1: no radio
    int row = setOf(m, k), at = 0; for (int i = 0; i < k; i++) at += setOf(m, i) == row; return at;
}
static void follow(u8* m, int n) { int k = askIndex(); if (k >= 0 && k < n) g_row = setOf(m, k); }                  // the row shown is always the one of the station that is on
// The wheel's strip of logos only lines up with the names up to about 30 stations (31 and 34 went wrong: the logo in the frame was 20 places off).
// So with more than that the wheel gets the ones around the station that is on, a new choice every time it opens. They go round in a circle, so all can be reached.
static std::atomic<u32> g_lastOn{0};                         // the last station that was on, for when the radio is off
static int g_from, g_size, g_of; static u64 g_countedAt;     // shown: "size" stations from number "from" on, out of "of". Only used on the game's script thread
static int most(int n) { int k = g_most; return k && n > k ? k : 0; }                                       // 0 = all fit
static void around(int n, int k, int c) { g_size = k; g_of = n; g_from = ((c - k / 2) % n + n) % n; }
static int shownAs(int n, int c) {                           // number on the whole wheel -> number among those shown
    int k = most(n); if (!k || c < 0 || c >= n) return c;
    if (g_of == n && g_size == k) { int p = (c - g_from + n) % n; if (p < k) return p; if (GetTickCount64() - g_countedAt < 500) return 255; }      // 255: none. The wheel is being filled, this is some other car
    around(n, k, c); return k / 2;
}
static u32 myNum() {
    InterlockedIncrement(&g_asked[kNum]); u32 all = askNum();
    if (!g_split) __try {
        int n; u8* m = wheelOf(&n); int k = m ? most(n) : 0; if (!k) return all;
        u64 now = GetTickCount64();
        if (now - g_countedAt > 500 || g_of != n || g_size != k) { int c = askIndex(); if (c < 0 || c >= n) c = indexOf(m, g_lastOn); if (c < 0 || c >= n) c = 0; around(n, k, c); if (g_debug) say("wheel: shows %d of %d, from number %d", k, n, g_from); }
        g_countedAt = now; return k;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return all; }
    __try { int n; u8* m = wheelOf(&n); if (!m) return all; follow(m, n); int row = g_row; u32 c = 0; for (int i = 0; i < n; i++) c += setOf(m, i) == row; return c ? c : all; } __except (EXCEPTION_EXECUTE_HANDLER) { return all; }
}
static u32* myName(u32* out, u32 i) {
    InterlockedIncrement(&g_asked[kName]); 
    if (!g_split) { __try { int n; u8* m = wheelOf(&n); int k = m ? most(n) : 0; if (k && i < (u32)n) i = i >= (u32)k ? 0xFFFF : g_of == n && g_size == k ? (g_from + i) % n : i; } __except (EXCEPTION_EXECUTE_HANDLER) {} return askName(out, i); }
    __try { int n; u8* m = wheelOf(&n); if (m) { int row = g_row; u32 c = 0; for (int k = 0; k < n; k++) if (setOf(m, k) == row && c++ == i) return askName(out, k); if (i < (u32)n) i = 0xFFFF; } } __except (EXCEPTION_EXECUTE_HANDLER) {}
    return askName(out, i);
}
static int myIndex() {
    InterlockedIncrement(&g_asked[kIndex]); int k = askIndex(); if (!g_split) { int n; return wheelOf(&n) ? shownAs(n, k) : k; }
    __try { int n; u8* m = wheelOf(&n); if (m) { if (k >= 0 && k < n) g_row = setOf(m, k); return placeIn(m, n, k); } } __except (EXCEPTION_EXECUTE_HANDLER) {}
    return k;
}
static int myCarIndex(void* car) {
    InterlockedIncrement(&g_asked[kCarIndex]); int k = askCarIndex(car); if (!g_split) { int n; return wheelOf(&n) ? shownAs(n, k) : k; }
    __try { int n; u8* m = wheelOf(&n); if (m) return placeIn(m, n, k); } __except (EXCEPTION_EXECUTE_HANDLER) {}
    return k;
}
static void myInfo(u32 h, void* out) { InterlockedIncrement(&g_asked[kInfo]); g_wheelAt = GetTickCount64(); askInfo(h, out); }
static u8* nearGame() {                                      // a page close enough for the game's calls to reach
    u8* t = nullptr;
    for (u64 d = 0; !t && d < 0x60000000; d += 0x100000) { t = (u8*)VirtualAlloc(g_base + kImageSize + 0x100000 - (kImageSize & 0xFFFFF) + d, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); if (!t && (u64)g_base > d + 0x200000) t = (u8*)VirtualAlloc((u8*)((u64)g_base & ~0xFFFFFull) - 0x100000 - d, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); }
    return t;
}
static bool connect() {                                      // before the game's scripts start: points those calls at us, through a small table near the game's code
    for (auto& a : kAsk) { u8* p = g_base + a.at; if (*p != 0xE8 || p + 5 + *(int*)(p + 1) != g_base + a.was) { say("wheel: the game's code at +%X is not as expected; with many stations the logos may not match the names", a.at); return false; } }
    askNum = (decltype(askNum))(g_base + kAsk[kNum].was); askName = (decltype(askName))(g_base + kAsk[kName].was); askIndex = (decltype(askIndex))(g_base + kAsk[kIndex].was); askCarIndex = (decltype(askCarIndex))(g_base + kAsk[kCarIndex].was); askInfo = (decltype(askInfo))(g_base + kAsk[kInfo].was);
    void* ours[kAsks] = {(void*)myNum, (void*)myName, (void*)myIndex, (void*)myCarIndex, (void*)myInfo};
    u8* t = nearGame();
    if (!t) { say("wheel: no room near the game's code; with many stations the logos may not match the names"); return false; }
    for (int i = 0; i < kAsks; i++) { u8* q = t + i * 16; q[0] = 0xFF; q[1] = 0x25; *(u32*)(q + 2) = 0; *(void**)(q + 6) = ours[i]; }   // jmp to ours
    DWORD o; VirtualProtect(t, 0x1000, PAGE_EXECUTE_READ, &o);
    for (int i = 0; i < kAsks; i++) {
        u8* p = g_base + kAsk[i].at; LONG to = (LONG)(t + i * 16 - (p + 5)); if (!VirtualProtect(p, 5, PAGE_EXECUTE_READWRITE, &o)) { say("wheel: could not change the call at +%X", kAsk[i].at); return false; }
        InterlockedExchange((LONG*)(p + 1), to); DWORD z; VirtualProtect(p, 5, o, &z); FlushInstructionCache(GetCurrentProcess(), p, 5);
    }
    return true;
}
// ---------------------------------------------------------------- the borrowed station's own sound
// A car radio at volume 0 can still be heard a little. So while one of ours plays, the level the game gives all its own radio is held at "silent":
// the two places where the game sets it (from the slider) go through here. The slider and the saved settings stay as they are.
static const u32 kLevelAt[] = {0x5DB8C6, 0x5938397}, kLevelFn = 0x5320C60, kLevelName = 0xC63CEFF9;
static std::atomic<bool> g_hush{false};
static void myLevel(void* levels, u32 name, float quiet) { if (name == kLevelName && g_hush) quiet = 1.f; ((void (*)(void*, u32, float))(g_base + kLevelFn))(levels, name, quiet); }   // 0 = full, 1 = silent
static bool holdLevel() {
    __try {
        for (u32 at : kLevelAt) { u8* p = g_base + at; if (*(p - 5) != 0xBA || *(u32*)(p - 4) != kLevelName || *p != 0xE8 || p + 5 + *(int*)(p + 1) != g_base + kLevelFn) return false; }
        u8* t = nearGame(); if (!t) return false;
        t[0] = 0xFF; t[1] = 0x25; *(u32*)(t + 2) = 0; *(void**)(t + 6) = (void*)myLevel; DWORD o; VirtualProtect(t, 0x1000, PAGE_EXECUTE_READ, &o);
        for (u32 at : kLevelAt) { u8* p = g_base + at; if (!VirtualProtect(p, 5, PAGE_EXECUTE_READWRITE, &o)) return false; InterlockedExchange((LONG*)(p + 1), (LONG)(t - (p + 5))); DWORD z; VirtualProtect(p, 5, o, &z); FlushInstructionCache(GetCurrentProcess(), p, 5); }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}
static std::atomic<int> g_press{0}, g_closed{0}, g_pretend{-1};
extern "C" __declspec(dllexport) void switchRow() { g_press++; }                   // for tests and other mods
extern "C" __declspec(dllexport) void pretendPad(int buttons) { g_pretend = buttons; }
extern "C" __declspec(dllexport) float loudness() { return g_level; }
static const u32 kQuick = 400, kShut = 280, kTuneAfter = 140;                      // ms: longest click; how long the wheel's button stays hidden; when in that time the station changes
static DWORD WINAPI buttons(void*) {
    wchar_t p[MAX_PATH]; GetSystemDirectoryW(p, MAX_PATH); wcscat_s(p, L"\\xinput9_1_0.dll"); HMODULE x = LoadLibraryW(p);     // the PC's own one: the emulator has a file named xinput1_4.dll
    auto pad = x ? (DWORD(WINAPI*)(DWORD, XINPUT_STATE*))GetProcAddress(x, "XInputGetState") : nullptr;
    WORD (*hidden)() = nullptr; void (*hide)(WORD) = nullptr;
    u64 again[4] = {}, since = 0, opened = 0, shut = 0; bool was = true, wasOpen = false, quiet = false; WORD covered = 0;
    auto cover = [&](u32 want) { if (!hide || want == covered) return; hide((WORD)((hidden() & ~covered) | want)); covered = (WORD)want; };
    u32 openPad = 0; u8 openKeys[256] = {};
    for (;; Sleep(10)) {
        if (!hide) { swprintf_s(p, L"%s\\..\\xinput1_4.dll", g_dir); wchar_t full[MAX_PATH]; GetFullPathNameW(p, MAX_PATH, full, nullptr); if (HMODULE v = GetModuleHandleW(full)) { hidden = (decltype(hidden))GetProcAddress(v, "vise_xinput_get_suppress_mask"); hide = hidden ? (decltype(hide))GetProcAddress(v, "vise_xinput_set_suppress_mask") : nullptr; } }
        u64 now = GetTickCount64();
        if (shut && now - shut >= kShut) shut = 0;
        if (!g_split) quiet = false;
        cover((shut ? XINPUT_GAMEPAD_DPAD_LEFT : 0) | (quiet ? g_button.load() : 0));
        if (!g_split) { was = true; continue; }
        DWORD who = 0; GetWindowThreadProcessId(GetForegroundWindow(), &who); bool front = who == GetCurrentProcessId(); u32 held = 0; int pretend = g_pretend;
        if (pretend >= 0) held = pretend;
        else if (front) for (DWORD i = 0; pad && i < 4; i++) if (now >= again[i]) { XINPUT_STATE s = {}; if (pad(i, &s) == ERROR_SUCCESS) held |= s.Gamepad.wButtons; else again[i] = now + 3000; }      // asking for a pad that is not there is slow
        auto key = [&](int k) { return front && pretend < 0 && (GetAsyncKeyState(k) & 0x8000) != 0; };
        if (g_wheelAt != opened) {                           // it opened just now: by what is held down
            opened = g_wheelAt; openPad = held & ~g_button; if (openPad & XINPUT_GAMEPAD_DPAD_LEFT) openPad = XINPUT_GAMEPAD_DPAD_LEFT;
            for (int k = 0; k < 256; k++) openKeys[k] = k > VK_XBUTTON2 && k != (int)g_key && !strchr("WASD ", k) && k != VK_SHIFT && k != VK_LSHIFT && k != VK_CONTROL && k != VK_LCONTROL && key(k);
        }
        bool open = openPad && (held & openPad) == openPad; for (int k = 1; !open && k < 256; k++) open = openKeys[k] && key(k);
        if (!open) { openPad = 0; memset(openKeys, 0, sizeof openKeys); }
        bool down = (held & g_button) != 0 || (g_key && key(g_key));
        if (down && !was) { since = now; wasOpen = open; }
        if (!down && was && since && now - since < kQuick) {   // a short click: Custom Radio uses a held right stick for pause
            if (!wasOpen || !open) g_closed++;
            else { g_press++; if (hide && openPad == XINPUT_GAMEPAD_DPAD_LEFT) shut = now; }
        }
        was = down;
        // The button does something else while driving, so the game does not get to see it while the wheel is open, and until it is let go. Custom Radio does have to see it held.
        quiet = (open || (quiet && (held & g_button))) && !(down && now - since >= kQuick && GetModuleHandleW(L"gta6-custom-radio.asi"));
    }
}

// ---------------------------------------------------------------- natives, through VISE's ViceHook.dll
static void (*vhInit)(u64); static void (*vhPush)(u64); static u64* (*vhCall)(); static void (*vhRegister)(HMODULE, void (*)()); static void (*vhWait)(DWORD);
struct Thing { u64 a, b; bool is() const { return a || b; } bool operator==(const Thing& o) const { return a == o.a && b == o.b; } };
static u64* call(u64 n) { (void)n; return vhCall(); }
static u64 floatBits(float f) { u32 u; memcpy(&u, &f, 4); return u; }
static Thing thing(u64* r) { return r ? Thing{r[0], r[1]} : Thing{}; }
static Thing me() { vhInit(0x6471F11FF69D8A77); return thing(call(0)); }
static Thing carOf(Thing p) { vhInit(0xE5D157829F6B52FE); vhPush(p.a); vhPush(p.b); vhPush(0); return thing(call(0)); }
static bool exists(Thing t) { vhInit(0xD1F0E9882BD42914); vhPush(t.a); vhPush(t.b); u64* r = call(0); return r && (r[0] & 0xFF); }
static bool radioOn(Thing t) { vhInit(0x2D6C7D8A73506B74); vhPush(t.a); vhPush(t.b); vhPush(0); u64* r = call(0); return r && (r[0] & 0xFF); }
static u32 stationOf(Thing t) { vhInit(0x383462BD52AD0E50); vhPush(t.a); vhPush(t.b); u64* r = call(0); return r ? (u32)r[0] : 0; }
static u32 myStation() { vhInit(0x0329D4DB2FC4C2D5); u64* r = call(0); return r ? (u32)r[0] : 0; }
static void gameVolume(Thing t, float v) { vhInit(0x3ABE57D595F9AD3F); vhPush(t.a); vhPush(t.b); vhPush(floatBits(v)); vhPush(0); call(0); }
// The game keeps a list of volume requests for each radio, one per script, and with equal priority the first one counts. Custom Radio asks for
// full volume on a car that was once on its station, so a plain request to be quiet comes second and does nothing. This one asks with a higher
// priority, and steps back to the lowest when the station is left. The steps are those of the game's own volume command.
struct Request { float volume; int time, owner, priority; u8 none, flag; u16 pad; float weight; };
static const struct { u32 at; u8 is[8]; } kSteps[] = {
    {0x4C03A80, {0x56,0x57,0x53,0x48,0x83,0xEC,0x60,0xC5}}, {0x4B40, {0x41,0x57,0x41,0x56,0x56,0x57,0x55,0x53}}, {0x4D9DAB0, {0x48,0x8B,0x01,0xFF,0x49,0x10,0x75,0x2A}}, {0x350170, {0x56,0x48,0x83,0xEC,0x20,0xE8,0x56,0x71}},
    {0x19770A0, {0x56,0x48,0x83,0xEC,0x20,0x48,0x89,0xCE}}, {0x1977810, {0x41,0x57,0x41,0x56,0x41,0x54,0x56,0x57}}, {0x246FE80, {0x41,0x57,0x41,0x56,0x41,0x54,0x56,0x57}}, {0x183B4C0, {0x48,0x85,0xC9,0x74,0x3F,0x0F,0xB6,0x41}},
    {0x14E48F0, {0x48,0x83,0xEC,0x38,0x4C,0x8B,0x42,0x10}},
};
static int g_strong = -1;                                    // can it be asked with a priority? -1 = not looked yet
static bool strongVolume(Thing t, float v, int priority) {
    if (g_strong < 0) { __try { g_strong = 1; for (auto& k : kSteps) if (memcmp(g_base + k.at, k.is, 8)) g_strong = 0; } __except (EXCEPTION_EXECUTE_HANDLER) { g_strong = 0; } say("silencing the borrowed stations: %s", g_strong ? "with priority" : "the plain way (the game's code is not as expected)"); }
    if (!g_strong || !t.is()) return false;
    void* lock = g_base + 0xAAD44E0; bool done = false; ((void (*)(void*))(g_base + 0x4B40))(lock);
    __try {
        u64 id[2] = {t.a, t.b}; void* e = ((void* (*)(u64*))(g_base + 0x350170))(id);
        if (e) {
            int owner = -1; ((void (*)(int*, int, bool))(g_base + 0x19770A0))(&owner, 8, false);
            Request a = {v, -1, owner, priority, 0, 0, 0, 1.f}; alignas(16) u64 many[2] = {};
            if (((bool (*)(void*, u64*))(g_base + 0x1977810))(e, many)) { ((void (*)(u64*, Request*))(g_base + 0x246FE80))(many, &a); done = true; }
            else if (void* radio = ((void* (*)(void*))(g_base + 0x183B4C0))(e)) { ((void (*)(void*, Request*))(g_base + 0x14E48F0))(radio, &a); done = true; }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) { g_strong = 0; say("silencing with priority failed; going on the plain way"); }
    ((void (*)(void*))(g_base + 0x4D9DAB0))(lock); return done;
}
static float loudness(Thing t) { vhInit(0x93D7D93C96518E53); vhPush(t.a); vhPush(t.b); u64* r = call(0); float f = -1; if (r) memcpy(&f, r, 4); return f; }
static void tune(Thing t, u32 h) { vhInit(0xBB4785FF35F169D8); vhPush(t.a); vhPush(t.b); vhPush(h); vhPush(0); vhPush(0); call(0); }
static bool where(Thing t, float* p) { vhInit(0x6C660BB25792A0F9); vhPush(t.a); vhPush(t.b); vhPush(1); u64* r = call(0); if (!r) return false; memcpy(p, r, 12); return true; }

static float gameLevel() {                                   // how loud the player set the radio in the game's own settings
    __try { int radio = ((volatile int*)(g_base + kSliders))[1], master = *(volatile int*)(g_base + kMaster); if (radio >= 0 && radio <= 10 && master >= 0 && master <= 10) return radio * master / 100.f; } __except (EXCEPTION_EXECUTE_HANDLER) {}
    return 1.f;
}
static int mine(u32 h) { if (h) for (int i = 0; i < g_count; i++) if (g_shows[i].station == h) return i; return -1; }
static bool theirs(u32 h) { if (!h || !g_rows) return false; Row* r = nullptr; __try { r = rowOf(*(u8**)(g_base + kManager), h); return r && (r->label == kBeatLabel || r->label == kWestLabel); } __except (EXCEPTION_EXECUTE_HANDLER) { return false; } }
static bool onWheel(u32 h) { __try { int n; u8* m = wheelOf(&n); int k = m ? indexOf(m, h) : -1; return k >= 0 && k < n; } __except (EXCEPTION_EXECUTE_HANDLER) { return false; } }
static u32 firstIn(int row) { __try { int n; u8* m = wheelOf(&n); for (int k = 0; m && k < n; k++) if (setOf(m, k) == row) return *(u32*)(asset(*(u8**)(m + 0x40 + k * 8ull)) + 8); } __except (EXCEPTION_EXECUTE_HANDLER) {} return 0; }
static bool g_connected;
static void script() {                                       // runs as a script inside the game, once per frame
    u64 begun = GetTickCount64(), last = begun, checked = 0, muteAt = 0, mutedAt = 0; bool told = false; Thing muted = {}, car = {}; int was = -1, state = kWait; u32 turn = 0, lastIn[2] = {}; u64 counted = 0; u64 pressedAt = 0; float toldLevel = -1; u64 levelAt = 0; u32 heard = 0;
    say("script running");
    for (;; vhWait(0)) {
        u64 now = GetTickCount64(), dt = std::min<u64>(now - last, 250); last = now; g_beat = now;
        for (int i = 0; i < g_count; i++) if (g_sounding != i) { Show& s = g_shows[i]; s.carry += dt * (double)s.rate / 1000; u64 k = (u64)s.carry; s.carry -= (double)k; s.place = (s.place + k) % s.frames; }     // the shows go on while you listen to something else
        if (now - checked > (state == kNo ? 10000u : state == kAdded ? 50u : 1000u)) {
            checked = now;
            if (state == kWait || state == kNo) {            // other station mods go on the wheel first: they expect the game's own list
                u8* m = *(u8**)(g_base + kManager); bool ok = readable(m, 0x980);
                bool ready = ok && (!GetModuleHandleW(L"gta6-custom-radio.asi") || *(u32*)(m + 0x840) >= 142) && (!GetModuleHandleW(L"TheBeat.asi") || isIn(m, kBeatLabel)) && (!GetModuleHandleW(L"WestCoastClassics.asi") || isIn(m, kWestLabel));
                if ((!ready && now - begun < 90000) || now - begun < 5000) { if (ok && !ready && !told) { told = true; say("waiting for the other station mods to add theirs first"); } continue; }
                u32 have = 0; if (ok && now - begun < 45000) { pick(m, false, &have); if (have < (u32)g_count) continue; }      // the game is still choosing the stations' songs
            }
            int r = ensure(); if (r == kNo && state != kNo) say("could not add the stations; will try again"); state = r;
        }
        if (!g_rows) continue;
        stamp(g_shows[turn++ % g_count]); if (was >= 0) stamp(g_shows[was]);
        Thing ped = me(), in = ped.is() ? carOf(ped) : Thing{}; int play = -1; float level = g_volume;
        if (in.is()) car = in; else if (car.is() && !exists(car)) car = {};
        u32 tuned = !car.is() ? 0 : in.is() ? myStation() : stationOf(car); int idx = mine(tuned); if (tuned) g_lastOn = tuned;
        if (idx >= 0 && radioOn(car)) {                      // not _GET_LOCAL_PLAYER_RADIO_IS_ON: that one says no in a car
            if (in.is()) play = idx;
            else { float a[3], b[3]; if (where(ped, a) && where(car, b)) { float d = sqrtf((a[0]-b[0])*(a[0]-b[0]) + (a[1]-b[1])*(a[1]-b[1]) + (a[2]-b[2])*(a[2]-b[2])), k = std::max(0.f, 1 - d / g_range); level = g_volume * g_outside * k * k; if (level > 0) play = idx; } }
        }
        // own row
        bool split = g_ownRow && g_connected && state != kWait; if (split != g_split) { g_split = split; say("own row: %s", split ? "on" : "off"); }
        if (tuned && in.is()) { bool ours = idx >= 0; if (ours || (split && onWheel(tuned))) lastIn[ours] = tuned; }
        if (g_debug && now - counted >= 1000) {
            LONG c[kAsks]; bool other = false; for (int i = 0; i < kAsks; i++) { c[i] = InterlockedExchange(&g_asked[i], 0); other |= i != kCarIndex && c[i] > 0; }
            if (other) say("wheel asks in 1 s: count %ld, name %ld, index %ld, car index %ld, info %ld; row %d", c[0], c[1], c[2], c[3], c[4], g_row.load());
            counted = now;
        }
        if (g_closed.exchange(0) && g_debug) say("switch clicked with the wheel closed: ignored");
        if (g_press.exchange(0) && !pressedAt) pressedAt = now;
        if (pressedAt && now - pressedAt >= kTuneAfter) {    // the wheel has let go by now, so it cannot put its own station back
            pressedAt = 0; if (!split || !in.is()) continue;
            int to = 1 - g_row; u32 h = lastIn[to] && onWheel(lastIn[to]) ? lastIn[to] : firstIn(to);
            if (h) { g_row = to; if (radioOn(in)) tune(in, h); say("own row: now %s, station %08X", to ? "the imported stations" : "the game's stations", h); }
        }
        // the borrowed station's own sound: off in this car while it is tuned, back on as soon as it is not
        if (muted.is() && (idx < 0 || !(muted == car))) { if (exists(muted) && !strongVolume(muted, 1.f, 0) && !(muted == car && theirs(tuned))) gameVolume(muted, 1.f); muted = {}; mutedAt = 0; }
        if (idx >= 0 && !mutedAt) mutedAt = now;
        if (idx >= 0 && (!muted.is() || now >= muteAt)) { if (!strongVolume(car, 0.f, 9)) gameVolume(car, 0.f); muted = car; muteAt = now + (now - mutedAt < 1000 ? 0 : 250); }     // every frame at first: another station mod turns the volume up when you leave its station
        if (idx < 0) heard = 0; else if (now - mutedAt > 1000 && heard != tuned) { heard = tuned; say("%s: the borrowed station under it is at %.0f%% (0 = silent)", g_shows[idx].id, loudness(car) * 100); }
        float set = gameLevel() * g_wheelVolume; if (set != toldLevel) { if (now - levelAt > 300) { say("volume: the game's radio is at %.0f%%", set * 100); toldLevel = set; } } else levelAt = now;
        g_hush = play >= 0; g_level = level * set; g_muffled = !in.is(); g_want = play;
        if (g_theirs) memcpy(g_note->theirs, g_theirs, g_theirSize);
        if (g_note) for (int i = 0; i < g_count; i++) { Show& s = g_shows[i]; g_note->e[i].station = s.station; g_note->e[i].ms = (u32)(s.place * 1000 / s.rate); g_note->e[i].playing = play == i; }
        if (play != was) {
            if (was >= 0) { Show& s = g_shows[was]; say("%s: stopped at %llu:%02llu", s.id, s.place / s.rate / 60, s.place / s.rate % 60); }
            if (play >= 0) { Show& s = g_shows[play]; say("%s: playing from %llu:%02llu", s.id, s.place / s.rate / 60, s.place / s.rate % 60); }
            was = play;
        }
    }
}

// ---------------------------------------------------------------- start
static bool isGame(u8* b) {
    __try {
        IMAGE_DOS_HEADER* d = (IMAGE_DOS_HEADER*)b; if (d->e_magic != IMAGE_DOS_SIGNATURE) return false;
        IMAGE_NT_HEADERS* n = (IMAGE_NT_HEADERS*)(b + d->e_lfanew);
        if (n->Signature != IMAGE_NT_SIGNATURE || n->FileHeader.TimeDateStamp != kStamp || n->OptionalHeader.SizeOfImage != kImageSize) return false;
        static const u8 lock[] = {0x8B,0x41,0x01,0x41,0x89,0xC0,0x41,0x83,0xE0,0x0C,0x84,0xD2}, sort[] = {0x3B,0xAE,0x64,0x09,0,0,0x75,0x09,0x80,0xBE,0x78,0x09,0,0,1};
        u8* l = b + kLockFn; return !memcmp(l, lock, sizeof lock) && !memcmp(b + kSortFn, sort, sizeof sort) && l + 0x2C + *(int*)(l + 0x28) == b + kManager;   // the code that uses the fields above
    } __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}
static bool find() {
    MEMORY_BASIC_INFORMATION m; u8* p = nullptr;
    while (VirtualQuery(p, &m, sizeof m)) {
        if (m.State == MEM_COMMIT && m.BaseAddress == m.AllocationBase && !(m.Protect & (PAGE_GUARD | PAGE_NOACCESS)) && isGame((u8*)m.BaseAddress)) { g_base = (u8*)m.BaseAddress; return true; }
        u8* q = (u8*)m.BaseAddress + m.RegionSize; if (q <= p) break; p = q;
    }
    return false;
}
static DWORD WINAPI worker(void*) {
    settings(); wheelVolume(); if (!g_enabled) { say("turned off in radio-importer.ini"); return 0; }
    readStations(); if (!g_count) { say("no stations to add"); return 0; }
    places(false); borrowed(false);
    HMODULE vh = nullptr; for (int i = 0; i < 1200 && !(vh = GetModuleHandleW(L"ViceHook.dll")); i++) Sleep(100);
    if (vh) {
        vhInit = (decltype(vhInit))GetProcAddress(vh, "nativeInit"); vhPush = (decltype(vhPush))GetProcAddress(vh, "nativePush64"); vhCall = (decltype(vhCall))GetProcAddress(vh, "nativeCall");
        vhRegister = (decltype(vhRegister))GetProcAddress(vh, "scriptRegister"); vhWait = (decltype(vhWait))GetProcAddress(vh, "scriptWait");
    }
    if (!vhInit || !vhPush || !vhCall || !vhRegister || !vhWait) { say("VISE's ViceHook.dll was not found; nothing changed"); return 0; }
    for (int i = 0; !find() && i < 1200; i++) Sleep(100);
    if (!g_base) { say("game build 1.0.2.1 not found; nothing changed"); return 0; }
    CloseHandle(CreateThread(nullptr, 0, player, nullptr, 0, nullptr));
    { g_connected = connect(); if (g_connected && g_ownRow) CloseHandle(CreateThread(nullptr, 0, buttons, nullptr, 0, nullptr)); }
    say("holding the game's own radio silent under ours: %s", holdLevel() ? "ready" : "not possible (the game's code is not as expected)");
    vhRegister(g_self, script); say("ready");
    for (u32 i = 1;; i++) { Sleep(200); wheelVolume(); if (i % 3 == 0) settings(); if (i % 50 == 0) places(true); if (g_keep.exchange(false)) borrowed(true); }      // files are never touched on the game's own thread
}
BOOL WINAPI DllMain(HINSTANCE self, DWORD why, void*) {
    if (why != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(self); g_self = self;
    GetModuleFileNameW(self, g_dir, MAX_PATH);               // <emulator>\plugins\RadioImporter.asi -> <emulator>\radio-importer
    for (int i = 0; i < 2; i++) if (wchar_t* s = wcsrchr(g_dir, L'\\')) *s = 0;
    wcscat_s(g_dir, L"\\radio-importer");
    wchar_t p[MAX_PATH]; swprintf_s(p, L"%s\\radio-importer.log", g_dir); DeleteFileW(p);
    HMODULE pin; GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCWSTR)&DllMain, &pin);
    CloseHandle(CreateThread(nullptr, 0, logger, nullptr, 0, nullptr));
    CloseHandle(CreateThread(nullptr, 0, worker, nullptr, 0, nullptr));
    return TRUE;
}
