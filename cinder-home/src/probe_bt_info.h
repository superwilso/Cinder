// probe_bt_info.h — --btinfo, --fontchain, --nfc, --btwho, --btscan, --btrx and --nfctap.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once

// ── --btinfo : confirm on device what static analysis says about the container-shaped calls ─────
//
// Three things were recovered by reading the libraries rather than by running them. This mode is the
// device half — each one either prints a plausible value or faults, and a fault here costs a probe
// process rather than the Home app.
//
// 1. `GetConnectInformation` takes TWO out-params, both by reference:
//
//        bool GetConnectInformation(pst::base::vector<uint8_t>& addr, pst::base::string& name)
//
//    Recovered from the stub's prologue (`sl = r1`, `r8 = r2`) plus what each register is then used
//    for: `r8` is handed to `TransactionParam::GetStr`, while `sl` is walked as {begin,end,cap} and
//    grown one byte at a time by a `Get(1)` loop counted by a preceding `Get(4)` — a push_back of a
//    MAC address. Every earlier attempt passed a SINGLE pointer (an int*, then a std::string*), so
//    the push_back wrote through whatever followed it. That is why the fault address was IDENTICAL
//    across two runs: not a bad buffer, a missing second argument.
//
// 2. `pst::base::vector<T>` is libc++ `std::__1::vector<T>` and `pst::base::string` is libc++
//    `std::string` — both typedefs, not distinct classes. Evidence: the mangled forms
//    `N3pst4base6stringE` / `N3pst4base6vectorI…E` appear in NO symbol anywhere in the vendor tree
//    (a real class would mangle as itself), the marshaller's own PLT entry is
//    `TransactionParam::GetStr(std::__1::basic_string<char,…>&)`, and the push_back above touches
//    exactly three pointers at +0/+4/+8, which is libc++'s vector layout. This file compiles against
//    the libc++ 3.9.0 headers matching the device runtime, so real containers are ABI-correct.
//
// 3. `BtLdacSoundQuality`'s numeric values are still unknown. Cinder passes its own UI index
//    (0 Auto, 1 990, 2 660, 3 330); the service logs whatever it receives as `ldac quality:%d`, so
//    this walks 0..3 and the answer comes from logcat.
// Declared here as well as at --bt's own block below: this mode comes first in the file and needs it.
extern "C" void* _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv(void);
extern "C" void* _ZN3pst8services23NfcServiceClientFactory14CreateInstanceEv(void);

// The element of `GetPairedDeviceInfo`'s vector, recovered from the raw dump this mode prints (2
// devices in 96 bytes → a 48-byte stride) and confirmed by both libc++ string forms decoding through
// it. File-scope because --btconnect needs the same declaration; cinder-home carries its own copy.
struct BtPairedDeviceInformation {
    std::vector<unsigned char> addr;    // +0   end-begin == 6 → the MAC
    unsigned                   cod;     // +12  Bluetooth Class of Device (0x240404 = A/V headset)
    std::vector<unsigned char> key;     // +16  16 bytes — link key; the UI never needs it
    std::string                name;    // +28  SSO on one real device, heap on the other
    unsigned char              f0, f1;  // +40  flags — 1,1 on both
    unsigned char              pad[6];  // +42 -> 48
};
// HOST SYNTAX CHECK: this is a fact about the DEVICE's 32-bit libc++ 3.9 layout (vector 12 B,
// string 12 B), so it cannot hold on a 64-bit libstdc++ host, where the same struct is 96 bytes.
// tools/host_syntax_check.sh defines CINDER_HOST_SYNTAX_ONLY to skip it; every real build — which
// is the only one whose answer means anything here — still asserts it.
#ifndef CINDER_HOST_SYNTAX_ONLY
static_assert(sizeof(BtPairedDeviceInformation) == 48, "paired-device stride is not 48");
#endif

// Format a BD address for the log. Empty in → "(none)".
static void mac_str(const std::vector<unsigned char>& a, char* out, size_t cap) {
    if (a.empty()) { std::snprintf(out, cap, "(none)"); return; }
    size_t n = 0;
    for (size_t b = 0; b < a.size() && n + 4 < cap; b++)
        n += std::snprintf(out + n, cap - n, b ? ":%02X" : "%02X", a[b]);
}

enum { BL_GetAvSrc = 3, BL_GetAvrcp = 4, BL_GetConnInfo = 5, BL_RequestConnection = 6,
       BL_RequestLastDeviceConnection = 7, BL_RequestDisconnection = 8,
       BL_RequestStartConnectWait = 10, BL_RequestStopConnectWait = 11,
       BL_SetConnectRetryMode = 27, BL_GetConnectRetryMode = 28 };
enum { BL_GetBtStatus = 3, BL_SetRfOnOff = 4, BL_GetPairedDeviceInfo = 20,
       BL_GetRssi = 25, BL_SetHciLogEnabled = 26,
       BL_CmnAddListener = 30, BL_CmnRemoveListener = 31 };

static double bl_now() {
    struct timeval tv;
    gettimeofday(&tv, nullptr);
    return (double)tv.tv_sec + tv.tv_usec / 1e6;
}

// One line of "where is the link right now", cheap enough to run four times a second.
struct BlState {
    int bt = -1, avsrc = -1, avrcp = -1;
    std::vector<unsigned char> addr;
    std::string name;
    bool linked() const { return !addr.empty(); }
};

static void bl_read(void* x, void* cmn, BlState& s) {
    typedef int (*fn0)(void*);
    typedef int (*fn2)(void*, std::vector<unsigned char>*, std::string*);
    s.addr.clear();
    s.name.clear();
    try {
        if (cmn) s.bt    = ((fn0)vslot(cmn, BL_GetBtStatus))(cmn);
        if (x)   s.avsrc = ((fn0)vslot(x, BL_GetAvSrc))(x);
        if (x)   s.avrcp = ((fn0)vslot(x, BL_GetAvrcp))(x);
        if (x)   ((fn2)vslot(x, BL_GetConnInfo))(x, &s.addr, &s.name);
    } catch (...) { clog_("btlink: a status read threw"); }
}

static void bl_print(const BlState& s, double t0, const char* tag) {
    char mac[24] = "-";
    if (s.addr.size() == 6) mac_str(s.addr, mac, sizeof mac);
    std::fprintf(stderr, "[cinder-probe] btlink: t+%6.2fs  bt=%d avsrc=%d avrcp=%d  %s '%s'  %s\n",
                 bl_now() - t0, s.bt, s.avsrc, s.avrcp, mac, s.name.c_str(), tag ? tag : "");
}

// Poll until a link appears (or `secs` runs out), printing only when something CHANGES — a status
// line every 250 ms is unreadable, and the transitions are the measurement.
static bool bl_wait_link(void* x, void* cmn, double t0, int secs, const char* what) {
    BlState prev;
    bl_read(x, cmn, prev);
    bl_print(prev, t0, "(before)");
    const double deadline = bl_now() + secs;
    while (bl_now() < deadline) {
        usleep(250000);
        BlState s;
        bl_read(x, cmn, s);
        if (s.bt != prev.bt || s.avsrc != prev.avsrc || s.avrcp != prev.avrcp ||
            s.addr != prev.addr) {
            bl_print(s, t0, s.linked() ? "<== LINK" : "");
            prev = s;
            if (s.linked()) {
                std::fprintf(stderr, "[cinder-probe] btlink: *** %s produced a link in %.2f s ***\n",
                             what, bl_now() - t0);
                return true;
            }
        }
    }
    std::fprintf(stderr, "[cinder-probe] btlink: %s — NO link after %d s\n", what, secs);
    return false;
}

// ── --fontchain : what one codepoint costs, on the device, in real memory ──────────────────────
//
// `text::resolve` walks the Sony fallback chain for any codepoint the bundled fonts lack, LOADING
// each font in turn until one covers it. For a codepoint nothing covers, that loads all five —
// including DFPGothicPW5 (10 MB on disk, far more once parsed) — on a 467 MB device. The host
// tests cannot see this: on a desktop it is free.
//
// Written 2026-08-19 chasing "the device crashes on the 3rd page of the welcome screens". That
// page is the only one whose text contains U+25B8 (the "Settings ▸ Theme" arrow), and U+25B8 is in
// NONE of the bundled fonts and NONE of the five Sony fallbacks — the worst case above.
//
// Read-only and self-contained: it renders nothing, touches no service, and prints VmRSS around
// each character so the cost lands on the exact codepoint that caused it.
extern "C" int cinder_font_probe(unsigned cp);

static long fc_rss_kb() {
    FILE* f = std::fopen("/proc/self/status", "r");
    if (!f) return -1;
    char line[256];
    long kb = -1;
    while (std::fgets(line, sizeof line, f))
        if (std::strncmp(line, "VmRSS:", 6) == 0) { kb = std::atol(line + 6); break; }
    std::fclose(f);
    return kb;
}

static int fontchain_probe(int argc, char** argv) {
    struct { unsigned cp; const char* what; } probes[] = {
        { 0x0041, "'A'  ASCII — never walks the chain" },
        { 0x00B7, "'.'  U+00B7 middle dot — bundled" },
        { 0x2014, "'-'  U+2014 em dash — bundled" },
        { 0x25C1, "     U+25C1 white left triangle — JetBrains Mono has it (Controls page)" },
        { 0x25B8, "     U+25B8 black right small triangle — NOTHING has it (Features page)" },
        { 0x65E5, "     U+65E5 CJK 'day' — a real fallback hit" },
    };
    unsigned only = 0;
    if (argc > 2) only = (unsigned)std::strtoul(argv[2], nullptr, 0);

    std::fprintf(stderr, "[cinder-probe] fontchain: VmRSS at start = %ld kB\n", fc_rss_kb());
    for (unsigned i = 0; i < sizeof probes / sizeof probes[0]; i++) {
        if (only && probes[i].cp != only) continue;
        long before = fc_rss_kb();
        int id = cinder_font_probe(probes[i].cp);
        long after = fc_rss_kb();
        std::fprintf(stderr, "[cinder-probe] fontchain: U+%04X %-62s -> font id %3d   "
                     "VmRSS %ld -> %ld kB  (%+ld)\n",
                     probes[i].cp, probes[i].what, id, before, after, after - before);
    }
    std::fprintf(stderr, "[cinder-probe] fontchain: VmRSS at end = %ld kB  "
                 "(font id 255 = nothing covered it and the WHOLE chain was loaded)\n", fc_rss_kb());
    return 0;
}

static int btinfo_probe() {
    install_diagnostics();

    // Framework + pump FIRST, and wait for the looper to actually turn — same invariant as every
    // other mode here. A pst client call made with a dead looper returns uninitialised stack, so a
    // "plausible" answer from an unpumped process is worth nothing.
    clog_("btinfo: Framework::GetReference() + StartForApplication …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btinfo: StartForApplication returned %d\n", sr);
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    std::fprintf(stderr, "[cinder-probe] btinfo: pump running (%u ticks)\n", g_pump_ticks);

    // dlopen(libasound) — the same call cinder-home's LDAC bridge makes. Checked here because
    // cinder-home resolves it LAZILY (deliberately: a DT_NEEDED on the Home app would turn a missing
    // library into a device that boots to nothing), so nothing else proves it can be found.
    {
        const char* cands[] = { "libasound.so.2", "libasound.so", "/lib/libasound.so.2",
                                "/lib/libasound.so", "/system/lib/libasound.so" };
        bool got = false;
        for (const char* c : cands) {
            void* h = dlopen(c, RTLD_NOW | RTLD_LOCAL);
            if (h) {
                std::fprintf(stderr, "[cinder-probe] btinfo: dlopen('%s') OK, snd_pcm_open=%p\n",
                             c, dlsym(h, "snd_pcm_open"));
                got = true;
                break;
            }
        }
        if (!got) clog_("btinfo: dlopen(libasound) FAILED on every candidate — the LDAC bridge "
                        "would report itself unavailable");
    }

    void* xmit = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    void* cmn  = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    std::fprintf(stderr, "[cinder-probe] btinfo: xmit=%p cmn=%p\n", xmit, cmn);

    // (1) GetConnectInformation — the two-out-param call.
    if (xmit) {
        enum { VIDX_GetConnectInformation = 5 };
        typedef int (*fn2)(void*, std::vector<unsigned char>*, std::string*);
        std::vector<unsigned char> addr;
        std::string name;
        int rc = -1;
        wd_arm(12);
        try {
            rc = ((fn2)vslot(xmit, VIDX_GetConnectInformation))(xmit, &addr, &name);
        } catch (...) { clog_("btinfo: GetConnectInformation threw"); }
        wd_disarm();
        char mac[64] = {0};
        for (size_t i = 0; i < addr.size() && i * 3 + 3 < sizeof mac; i++)
            std::snprintf(mac + i * 3, 4, "%02X:", addr[i]);
        size_t l = std::strlen(mac);
        if (l) mac[l - 1] = '\0';
        std::fprintf(stderr, "[cinder-probe] btinfo: GetConnectInformation rc=%d addr=[%s] (%zu bytes) name='%s'\n",
                     rc, mac, addr.size(), name.c_str());
        if (addr.size() == 6)
            clog_("btinfo: *** CONFIRMED — 6-byte MAC via vector<uint8_t>, so the two-out-param "
                  "signature and the libc++ container ABI are both right ***");
    }

    // (2) GetPairedDeviceInfo — the call the pairing screen needs. The ELEMENT type
    // (BtPairedDeviceInformation) is still unrecovered, so this deliberately passes a
    // vector<unsigned char> and reports raw sizes: the service resizes through the vector's own
    // three-pointer header, which is element-type independent, so begin/end tell us the total byte
    // count even though we cannot yet name the fields. That is the next thing to decode, and doing it
    // from real bytes beats guessing.
    if (cmn) {
        enum { VIDX_GetPairedDeviceInfo = 20 };
        typedef int (*fn1)(void*, std::vector<unsigned char>*);
        std::vector<unsigned char> raw;
        int rc = -1;
        wd_arm(12);
        try {
            rc = ((fn1)vslot(cmn, VIDX_GetPairedDeviceInfo))(cmn, &raw);
        } catch (...) { clog_("btinfo: GetPairedDeviceInfo threw"); }
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] btinfo: GetPairedDeviceInfo rc=%d bytes=%zu (=%zu "
                     "devices at the 48-byte stride)\n", rc, raw.size(), raw.size() / 48);
        // Hex the first 128 bytes so the element stride is readable by eye (repeating string
        // headers / MACs stand out).
        char line[3 * 16 + 1];
        for (size_t off = 0; off < raw.size() && off < 128; off += 16) {
            line[0] = 0;
            for (size_t i = 0; i < 16 && off + i < raw.size(); i++)
                std::snprintf(line + i * 3, 4, "%02x ", raw[off + i]);
            std::fprintf(stderr, "[cinder-probe] btinfo:   +%03zu  %s\n", off, line);
        }
    }

    // (2b) The same call again, but TYPED — the payoff. If the layout below is right this prints real
    // MACs and names; if it is wrong it faults here in a throwaway process instead of in the Home app.
    //
    // Recovered from the raw dump above (2 devices, 96 bytes, so a 48-byte stride):
    //   +0   vector<uint8_t> addr    end-begin == 6  -> the MAC
    //   +12  uint32                  0x00240404      -> Bluetooth Class of Device (A/V headset)
    //   +16  vector<uint8_t>         16 bytes        -> link key / UUID (not needed by the UI)
    //   +28  std::string name        first record was SSO ("\x14" = 10 chars, "WH-1000XM4"); the
    //                                second was a LONG string (cap 0x11 has libc++'s long bit set,
    //                                size 0x0e) — both forms present, which is the strongest single
    //                                confirmation that this really is libc++ std::string
    //   +40  two bytes of flags, then padding to 48
    if (cmn) {
        enum { VIDX_GetPairedDeviceInfo = 20 };
        typedef int (*fnv)(void*, std::vector<BtPairedDeviceInformation>*);
        std::vector<BtPairedDeviceInformation> devs;
        int rc = -1;
        wd_arm(12);
        try {
            rc = ((fnv)vslot(cmn, VIDX_GetPairedDeviceInfo))(cmn, &devs);
        } catch (...) { clog_("btinfo: typed GetPairedDeviceInfo threw"); }
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] btinfo: typed rc=%d count=%zu\n", rc, devs.size());
        for (size_t i = 0; i < devs.size(); i++) {
            const BtPairedDeviceInformation& d = devs[i];
            char mac[32] = {0};
            for (size_t b = 0; b < d.addr.size() && b * 3 + 3 < sizeof mac; b++)
                std::snprintf(mac + b * 3, 4, "%02X:", d.addr[b]);
            size_t l = std::strlen(mac);
            if (l) mac[l - 1] = '\0';
            std::fprintf(stderr, "[cinder-probe] btinfo:   [%zu] %s  '%s'  cod=0x%06x key=%zuB "
                         "flags=%u,%u\n", i, mac, d.name.c_str(), d.cod, d.key.size(), d.f0, d.f1);
        }
        if (!devs.empty() && devs[0].addr.size() == 6 && !devs[0].name.empty())
            clog_("btinfo: *** CONFIRMED — paired-device list decodes: 6-byte MAC + non-empty name. "
                  "pst::base::vector/string ARE libc++, and the pairing UI is unblocked ***");
    }

    // (3) LDAC quality enum — walk the values and let the service name them in logcat.
    if (xmit) {
        enum { VIDX_SetLdacSoundQuality = 18 };
        typedef int (*fne)(void*, const unsigned*);
        for (unsigned q = 0; q < 4; q++) {
            std::fprintf(stderr, "[cinder-probe] btinfo: SetLdacSoundQuality(%u) — expect "
                                 "'ldac quality:' in logcat\n", q);
            wd_arm(10);
            try { ((fne)vslot(xmit, VIDX_SetLdacSoundQuality))(xmit, &q); }
            catch (...) { clog_("btinfo: SetLdacSoundQuality threw"); }
            wd_disarm();
            usleep(300000);
        }
        // Put it back to Auto. Walking to 3 and leaving it there would quietly pin the radio at
        // 330 kbps for whoever uses the device next — a probe should not change what it measures.
        unsigned back = 0;
        wd_arm(10);
        try { ((fne)vslot(xmit, VIDX_SetLdacSoundQuality))(xmit, &back); }
        catch (...) {}
        wd_disarm();
        clog_("btinfo: LDAC quality restored to 0 (Auto)");
    }

    g_pump_run = false;
    std::fprintf(stderr, "[cinder-probe] btinfo: done (%u pump ticks)\n", g_pump_ticks);
    std::fflush(nullptr);
    _exit(0);
}

// ── --nfc : tap-to-pair. Does the NFC listener fire, and what does the OOB tag carry? ────────────
//
// Recovered 2026-07-30 the same way as the BT listener (analysis/G_bt_nfc/RE_findings.md round f):
//   * `NfcServiceClient` vtable: 3/4 `Open` (two overloads), 5/6 `Start`, 7 `Stop`, 8 `Close`,
//     9 `GetCurrentMode`, then **10 `AddListener`, 11 `RemoveListener`** — registration sits right
//     after the last service method, exactly as it does on BtCommonServiceClient.
//   * `NfcServiceListener` vtable: 2 `OnBluetoothOob`, 3 `OnUnknownTag`, 4 `OnHostCardEmulation`.
//   * `OnBluetoothOob` takes ONE argument: a pointer to a struct whose first field is the peer's BD
//     address as a `vector<uint8_t>` (+0), followed by a uint32 (+0xC) and strings. Only the prefix is
//     read here — declaring a tail that has not been verified is how you get a crash for no benefit,
//     and the address is the only field tap-to-pair needs.
//
// What this mode CANNOT settle by reading: which `Open`/`Start` overload to call. The alloc histogram
// says `Open` slot 4 and `Stop`/`Close`/`GetCurrentMode` marshal no arguments, while `Start` slot 5
// marshals one and slot 6 marshals two. So it tries the no-argument `Open` first and passes 0 for
// `Start`'s single argument (0 being the likeliest "default mode"), and reports every return code.
// A tap is expensive to arrange — somebody has to physically hold a device against the rear panel
// while this runs — so ONE tap has to answer everything the round-f notes left open, not just
// "did the callback fire". The struct is only known as far as its prefix:
//
//     { vector<uint8_t> addr;  /* +0x00 */  ... uint32 at +0x0C ... strings from +0x10 }
//
// so this dumps the raw bytes as well as the decoded prefix. Reading a fixed 64 bytes off an object
// of unknown size is exactly the kind of thing that belongs in a probe and nowhere near the Home
// app: the fault handler in install_diagnostics() catches it, and the cost of being wrong is this
// process rather than the launcher.
static void nfc_dump_payload(const void* p, const char* what) {
    if (!p) { clog_("nfc: null payload"); return; }
    const unsigned char* b = (const unsigned char*)p;
    for (int row = 0; row < 4; row++) {
        char line[128];
        int n = std::snprintf(line, sizeof line, "[cinder-probe] nfc: %s +%02x:", what, row * 16);
        for (int i = 0; i < 16 && n >= 0 && n < (int)sizeof line; i++)
            n += std::snprintf(line + n, sizeof line - n, " %02x", b[row * 16 + i]);
        std::fprintf(stderr, "%s\n", line);
    }
    unsigned w = 0;
    std::memcpy(&w, b + 0x0c, 4);
    std::fprintf(stderr, "[cinder-probe] nfc: %s +0c = %u (0x%06x) — expected class-of-device\n",
                 what, w, w & 0xffffff);
    // Any libc++ std::string in the tail: SSO keeps (len<<1) in byte 0 and the text inline from
    // byte 1; the long form keeps size at +4 and a heap pointer at +8. Both are checked for sanity
    // before printing, because the whole point is to find out whether these ARE strings.
    for (unsigned off : { 0x10u, 0x1cu, 0x28u }) {
        const unsigned char* s = b + off;
        char out[64] = {0};
        if (!(s[0] & 1)) {
            unsigned len = s[0] >> 1;
            if (len > 0 && len <= 22) { std::memcpy(out, s + 1, len); out[len] = 0; }
        } else {
            unsigned len = 0; const char* ptr = nullptr;
            std::memcpy(&len, s + 4, 4);
            std::memcpy(&ptr, s + 8, 4);
            if (ptr && len > 0 && len < 60) { std::memcpy(out, ptr, len); out[len] = 0; }
        }
        bool printable = out[0] != 0;
        for (const char* q = out; *q && printable; q++) printable = (*q >= 0x20 && *q < 0x7f);
        if (printable)
            std::fprintf(stderr, "[cinder-probe] nfc: %s +%02x looks like a string: '%s'\n",
                         what, off, out);
    }
}

struct ProbeNfcListener {
    virtual ~ProbeNfcListener() {}                                  // slots 0, 1
    virtual void OnBluetoothOob(const void* oob) {                  // slot 2
        taps++;
        if (!oob) { clog_("nfc: OnBluetoothOob with a null payload"); return; }
        // +0 is a libc++ vector<uint8_t>; reading its three pointers is safe whatever follows.
        const std::vector<unsigned char>* addr =
            reinterpret_cast<const std::vector<unsigned char>*>(oob);
        char mac[24];
        mac_str(*addr, mac, sizeof mac);
        std::fprintf(stderr, "[cinder-probe] nfc: *** BLUETOOTH OOB TAG — addr=%s (%zu bytes) ***\n",
                     mac, addr->size());
        nfc_dump_payload(oob, "oob");
        // Kept for --nfctap, which measures tap -> link. The callback runs on the framework looper,
        // so this is written there and read by the main thread; a word-sized flag published last is
        // enough ordering for a probe (cinder-home does the same thing under a mutex).
        try { last_addr = *addr; } catch (...) { last_addr.clear(); }
        t_tap = bl_now();
        tapped = 1;
    }
    virtual void OnUnknownTag(const void* tag) {                    // slot 3
        taps++;
        // Worth as much as the OOB case: headphones that present a non-OOB record land here, and
        // knowing THAT is what says whether tap-to-pair needs a different record parser.
        clog_("nfc: OnUnknownTag — a tag was read but it is not a Bluetooth OOB record");
        nfc_dump_payload(tag, "tag");
    }
    virtual void OnHostCardEmulation(const void*) {                 // slot 4
        taps++;
        clog_("nfc: OnHostCardEmulation");
    }
    int taps = 0;
    std::vector<unsigned char> last_addr;
    double t_tap = 0;
    volatile sig_atomic_t tapped = 0;
};

static int nfc_probe(int secs, unsigned want_mode) {
    start_probe_framework();

    void* nfc = _ZN3pst8services23NfcServiceClientFactory14CreateInstanceEv();
    std::fprintf(stderr, "[cinder-probe] nfc: client=%p\n", nfc);
    if (!nfc) { clog_("nfc: NfcServiceClientFactory returned NULL"); _exit(1); }

    enum { VIDX_Open1 = 3, VIDX_Open2 = 4, VIDX_Start1 = 5, VIDX_Start2 = 6,
           VIDX_Stop = 7, VIDX_Close = 8, VIDX_GetCurrentMode = 9,
           VIDX_AddListener = 10, VIDX_RemoveListener = 11 };
    typedef int (*fn0)(void*);
    typedef int (*fnu)(void*, const unsigned*);
    typedef int (*fnadd)(void*, void*, const std::string*);
    typedef int (*fnrem)(void*, unsigned);

    static ProbeNfcListener listener;   // static: the proxy keeps a RAW pointer
    std::string key("");
    int reg = -1;
    wd_arm(12);
    try { reg = ((fnadd)vslot(nfc, VIDX_AddListener))(nfc, (void*)&listener, &key); }
    catch (...) { clog_("nfc: AddListener THREW"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] nfc: AddListener -> %d (0 = registered, as on BtCommon)\n", reg);

    int mode0 = -1;
    wd_arm(10);
    try { mode0 = ((fn0)vslot(nfc, VIDX_GetCurrentMode))(nfc); } catch (...) {}
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] nfc: GetCurrentMode (before) = %d\n", mode0);

    int rc_open = -1;
    wd_arm(12);
    try { rc_open = ((fn0)vslot(nfc, VIDX_Open2))(nfc); }
    catch (...) { clog_("nfc: Open (slot 4) threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] nfc: Open() slot4 rc=%d\n", rc_open);

    // MODE 0 IS NOT A MODE, and that is why every previous run saw zero taps.
    // `NfcService::Start` (libNfcService.so @0x7a40) reads:
    //
    //     if (state == 3) return 3;                 // already started
    //     ret = 1;                                  // <-- the DEFAULT is failure
    //     if (mode==1) nf=1; else if (mode==2) nf=2; else if (mode==3) nf=0; else goto out;
    //     puts("calling NF_start2()..."); NF_start2(.., nf); state = 2; ret = 0;
    //
    // so the only valid arguments are 1, 2 and 3, the return is 0 for success, and the `rc=1` that
    // the 2026-07-30 round recorded (and read as ambiguous) was a REJECTED call — the reader was
    // never started at all. The NFC controller coming up in logcat that day was `Open`'s
    // NF_initialize, not this.
    //
    // Which of the three is tag-reading is not settled, so sweep: take the first mode that both
    // returns 0 and leaves a nonzero GetCurrentMode. An explicit mode argument overrides.
    int rc_start = -1;
    unsigned used_mode = 0;
    for (unsigned mode = (want_mode ? want_mode : 1);
         mode <= (want_mode ? want_mode : 3); mode++) {
        int rc = -1;
        wd_arm(12);
        try { rc = ((fnu)vslot(nfc, VIDX_Start1))(nfc, &mode); }
        catch (...) { clog_("nfc: Start (slot 5) threw"); }
        wd_disarm();
        int md = -1;
        wd_arm(10);
        try { md = ((fn0)vslot(nfc, VIDX_GetCurrentMode))(nfc); } catch (...) {}
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] nfc: Start(%u) rc=%d%s -> GetCurrentMode=%d\n",
                     mode, rc,
                     rc == 0 ? " (ok)" : rc == 1 ? " (REJECTED — bad mode)"
                                                 : rc == 3 ? " (already started)" : "",
                     md);
        if (rc == 0 || rc == 3) { rc_start = rc; used_mode = mode; break; }
        // A rejected Start changed nothing, so the next mode can be tried on the same handle.
    }
    if (rc_start != 0 && rc_start != 3) {
        clog_("nfc: no Start mode was accepted — nothing below can fire. Check that NFC is enabled "
              "in Sony's settings.");
    } else {
        std::fprintf(stderr, "[cinder-probe] nfc: started in mode %u\n", used_mode);
    }

    std::fprintf(stderr, "[cinder-probe] nfc: TAP A DEVICE ON THE REAR PANEL NOW (%d s) …\n", secs);
    for (int i = 0; i < secs; i++) {
        usleep(1000000);
        if (i % 5 == 4) std::fprintf(stderr, "[cinder-probe] nfc:   t+%ds taps=%d\n", i + 1, listener.taps);
    }

    if (listener.taps == 0)
        clog_("nfc: no tag callbacks. Either Open/Start needs the other overload, the radio is off in "
              "settings, or nothing was tapped — check GetCurrentMode above before blaming the ABI");
    else
        clog_("nfc: *** the NFC listener FIRES — tap-to-pair is reachable ***");

    wd_arm(12);
    try { ((fn0)vslot(nfc, VIDX_Stop))(nfc); ((fn0)vslot(nfc, VIDX_Close))(nfc); } catch (...) {}
    wd_disarm();
    wd_arm(12);
    try { ((fnrem)vslot(nfc, VIDX_RemoveListener))(nfc, (unsigned)(uintptr_t)&listener); } catch (...) {}
    wd_disarm();
    clog_("nfc: stopped + closed + unregistered");

    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// ── --btwho : read-only snapshot of who is connected right now ───────────────────────────────────
//
// Added 2026-07-30 to diagnose "headphones are playing but the Bluetooth screen says nothing is
// connected". Deliberately makes NO setter call of any kind: the user may be listening while this
// runs, and --btinfo's LDAC-quality walk would be audible. Four reads, then out.
//
// The point is to separate two very different causes: `GetConnectInformation` returning false (the
// shell asked correctly and the service said no) versus the shell asking at the wrong moment.
// ── --btscan : the listener ABI, exercised end to end ────────────────────────────────────────────
//
// Recovered 2026-07-30 (analysis/G_bt_nfc/RE_findings.md round b): Cinder does NOT have to implement
// `IBinderObject`. `BtCommonServiceClient::AddListener` (vtable slot 30) allocates the binder proxy
// itself and stores a RAW pointer to our object at proxy+0x24; dispatch is then a plain vtable call.
// So a C++ class with the virtuals in the right order is the whole listener.
//
// Two things this mode is here to settle, both of which would be expensive to discover inside the
// Home app:
//   1. Is the slot order right? Every method logs its own name, so a one-off error shows up as the
//      WRONG name printing rather than as a crash.
//   2. What is `AddListener`'s name argument? The notify side is
//      `NotifyListeners(id, param, bool, const string&, bool(*filter)(const string&, const string&))`,
//      so that string is a FILTER KEY — register the wrong one and the listener never fires while
//      looking perfectly healthy. This tries "" first and a service-name candidate second.
//
// The vtable layout relies on the Itanium ABI: with a virtual destructor declared FIRST, the address
// point is [D1, D0, then the virtuals in declaration order] — which puts OnNotifyBtStatus at 2 and
// OnNotifySearchedDevice at 6, matching the disassembly.
struct ProbeBtListener {
    virtual ~ProbeBtListener() {}                                            // slots 0, 1
    // Only SearchedDevice's signature is recovered; the rest take three word-sized args and are
    // never dereferenced, which is ABI-safe on armhf (surplus registers are simply ignored) and keeps
    // a mis-slotted call from turning into a wild pointer read.
    virtual void OnNotifyBtStatus(const void*, const void*, const void*)            { hit("BtStatus"); }
    virtual void OnNotifyNumericComparison(const void*, const void*, const void*)   { hit("NumericComparison"); }
    virtual void OnNotifyPairingComplete(const void*, const void*, const void*)     { hit("PairingComplete"); }
    virtual void OnNotifyPasskey(const void*, const void*, const void*)             { hit("Passkey"); }
    virtual void OnNotifySearchedDevice(const std::vector<unsigned char>& addr,
                                        const unsigned& cod,
                                        const std::string& name) {
        char mac[24];
        mac_str(addr, mac, sizeof mac);
        std::fprintf(stderr, "[cinder-probe] btscan: *** FOUND %s  '%s'  cod=%#x (%zu addr bytes) ***\n",
                     mac, name.c_str(), cod, addr.size());
        found++;
    }
    virtual void OnNotifyDisconnectEnd(const void*, const void*, const void*)       { hit("DisconnectEnd"); }
    virtual void OnNotifyCoexistenceBtWifiRatio(const void*, const void*, const void*) { hit("CoexistenceBtWifiRatio"); }
    virtual void OnNotifyUpdateSupportProfile(const void*, const void*, const void*){ hit("UpdateSupportProfile"); }
    virtual void OnNotifyUpdateOSInfo(const void*, const void*, const void*)        { hit("UpdateOSInfo"); }
    virtual void OnNotifyRssi(const void*, const void*, const void*)                { hit("Rssi"); }
    virtual void OnNotifyStartSwitchDevice(const void*, const void*, const void*)   { hit("StartSwitchDevice"); }
    virtual void OnNotifyAclStateChanged(const void*, const void*, const void*)     { hit("AclStateChanged"); }
    virtual void OnNotifySspRequest(const void*, const void*, const void*)          { hit("SspRequest"); }
    virtual void OnNotifyServiceUuids(const void*, const void*, const void*)        { hit("ServiceUuids"); }
    virtual void OnNotifyServiceResume(const void*, const void*, const void*)       { hit("ServiceResume"); }
    virtual void OnNotifyError(const void*, const void*, const void*)               { hit("Error"); }

    int found = 0, calls = 0;
    void hit(const char* what) {
        calls++;
        std::fprintf(stderr, "[cinder-probe] btscan: callback %s\n", what);
    }
};

// ── --btrx : Bluetooth RECEIVER mode (Walkman as an A2DP SINK) ───────────────────────────────
// Sony's "other" Bluetooth mode. The transmitter path (BtTransmitterService) sends audio OUT to
// headphones; BtPlayerService is the mirror image — a phone streams TO the Walkman, and the
// CXD3778GF DAC/amp drives whatever is in the 3.5 mm jack. That is a real use for this hardware:
// the amp is the expensive part and a phone has nowhere near it.
//
// Client vtable recovered 2026-08-10 from `_ZTVN3pst8services21BtPlayerServiceClientE` at 0x313dc
// (.data.rel.ro is relocated at load, so the file words are zero — the slot map comes from the
// R_ARM_ABS32 entries covering that range, not from the raw bytes). It confirms the same rule the
// NFC and BtCommon clients follow: AddListener/RemoveListener are the LAST two methods.
//
// This mode is deliberately read-mostly and REVERSIBLE: it enters connect-wait, watches, then
// stops sound, disconnects and leaves connect-wait again. It never touches the transmitter side,
// so headphones that are already playing are unaffected.
struct ProbeRxListener {
    virtual ~ProbeRxListener() {}                                        // slots 0, 1
    // Slot order mirrors the listener names exported by libBtPlayerService.so, in declaration
    // order. Unrecovered signatures take three word-sized args and are never dereferenced —
    // ABI-safe on armhf (surplus registers are ignored) and a mis-slot can't become a wild read.
    virtual void OnNotifyAvSnkConnectionStatus(const void* a, const void*, const void*) { hit("AvSnkConnectionStatus", a); }
    virtual void OnNotifyAvrcpConnectionStatus(const void* a, const void*, const void*) { hit("AvrcpConnectionStatus", a); }
    virtual void OnNotifyConnectInformation(const void*, const void*, const void*)      { hit("ConnectInformation", nullptr); }
    virtual void OnNotifyReceiveMedia(const void*, const void*, const void*)            { hit("ReceiveMedia", nullptr); }
    virtual void OnNotifyPlayStatus(const void* a, const void*, const void*)            { hit("PlayStatus", a); }
    virtual void OnNotifyTrackNumber(const void* a, const void*, const void*)           { hit("TrackNumber", a); }
    virtual void OnNotifyVolumeDown(const void*, const void*, const void*)              { hit("VolumeDown", nullptr); }
    virtual void OnNotifyVolumeUp(const void*, const void*, const void*)                { hit("VolumeUp", nullptr); }
    virtual void OnNotifyChangeVolume(const void* a, const void*, const void*)          { hit("ChangeVolume", a); }
    virtual void OnNotifyRemoteVersion(const void*, const void*, const void*)           { hit("RemoteVersion", nullptr); }
    virtual void OnNotifySoundStatus(const void*, const void*, const void*)             { hit("SoundStatus", nullptr); }
    virtual void OnNotifyBitrate(const void* a, const void*, const void*)               { hit("Bitrate", a); }
    virtual void OnNotifyError(const void* a, const void*, const void*)                 { hit("Error", a); }
    virtual void OnNotifyAudioSetting(const void*, const void*, const void*)            { hit("AudioSetting", nullptr); }
    virtual void OnNotifyReceiveMediaComplete(const void*, const void*, const void*)    { hit("ReceiveMediaComplete", nullptr); }
    virtual void OnNotifyAudioState(const void* a, const void*, const void*)            { hit("AudioState", a); }
    virtual void OnNotifyRegisterForAbsVolume(const void*, const void*, const void*)    { hit("RegisterForAbsVolume", nullptr); }

    int calls = 0;
    // `a` is printed as a WORD, not dereferenced: for the callbacks whose first parameter really is
    // a `const uint32&` this is the value; for the rest it is a pointer we make no claim about.
    void hit(const char* what, const void* a) {
        calls++;
        // The raw argument WORD, never dereferenced: this listener's slot order is read from the
        // exported names, not from a vtable, so a mis-slot must not become a wild read.
        std::fprintf(stderr, "[cinder-probe] btrx: <- On%s  arg0=%p\n", what, a);
        std::fflush(stderr);
    }
};

extern "C" void* _ZN3pst8services28BtPlayerServiceClientFactory14CreateInstanceEv(void);

// ── --nfctap : how long does tap-to-pair actually take, end to end? ────────────────────────────
//
// "Make the tap work and make it faster" needs numbers before it needs code, and cinder-home's own
// path has none — its log has no timestamps. This arms the reader exactly as the Home app does
// (Open, Start(1), listener) and then times the three stages a user experiences as one:
//
//   arm -> OnBluetoothOob        the NFC read itself (hardware + Sony's stack)
//   callback -> RequestConnection  what the app adds
//   RequestConnection -> link      the radio
//
// Safe to run while cinder-home is up: NfcService accepts more than one listener, and a Start on an
// already-started reader returns 3 ("already") rather than disturbing it.
static int nfctap_probe(int secs) {
    start_probe_framework();

    void* nfc = _ZN3pst8services23NfcServiceClientFactory14CreateInstanceEv();
    void* x   = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    void* cmn = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    if (!nfc || !x || !cmn) { clog_("nfctap: a client factory returned NULL"); _exit(1); }

    enum { N_Open = 4, N_Start = 5, N_Stop = 7, N_Close = 8, N_GetMode = 9,
           N_AddListener = 10, N_RemoveListener = 11 };
    typedef int (*fn0)(void*);
    typedef int (*fnu)(void*, const unsigned*);
    typedef int (*fnadd)(void*, void*, const std::string*);
    typedef int (*fnrem)(void*, unsigned);
    typedef int (*fna)(void*, const std::vector<unsigned char>*);
    typedef int (*fnpaired)(void*, std::vector<BtPairedDeviceInformation>*);

    const double t0 = bl_now();
    static ProbeNfcListener listener;   // static: the proxy keeps a RAW pointer
    std::string key("");
    wd_arm(12);
    try { ((fnadd)vslot(nfc, N_AddListener))(nfc, (void*)&listener, &key); }
    catch (...) { clog_("nfctap: AddListener threw"); }
    wd_disarm();
    int rc_open = -1, rc_start = -1, md = -1;
    unsigned mode = 1;
    wd_arm(12);
    try {
        rc_open  = ((fn0)vslot(nfc, N_Open))(nfc);
        rc_start = ((fnu)vslot(nfc, N_Start))(nfc, &mode);
        md       = ((fn0)vslot(nfc, N_GetMode))(nfc);
    } catch (...) { clog_("nfctap: bring-up threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] nfctap: Open rc=%d  Start(1) rc=%d (0 ok / 3 already)  "
                 "mode=%d  armed in %.2f s\n", rc_open, rc_start, md, bl_now() - t0);

    std::vector<BtPairedDeviceInformation> paired;
    try { ((fnpaired)vslot(cmn, BL_GetPairedDeviceInfo))(cmn, &paired); } catch (...) {}

    std::fprintf(stderr, "[cinder-probe] nfctap: TAP THE HEADPHONES ON THE REAR PANEL NOW (%d s)\n", secs);
    const double t_arm = bl_now();
    const double deadline = t_arm + secs;
    while (bl_now() < deadline && !listener.tapped) usleep(50000);

    if (!listener.tapped) {
        std::fprintf(stderr, "[cinder-probe] nfctap: no tag in %d s — nothing to time\n", secs);
    } else {
        std::vector<unsigned char> addr = listener.last_addr;
        char mac[24] = "-";
        mac_str(addr, mac, sizeof mac);
        std::fprintf(stderr, "[cinder-probe] nfctap: TAP  %s  at t+%.2f s (%.2f s after the reader "
                     "was armed)\n", mac, listener.t_tap - t0, listener.t_tap - t_arm);
        bool bonded = false;
        for (size_t i = 0; i < paired.size(); i++) if (paired[i].addr == addr) bonded = true;
        std::fprintf(stderr, "[cinder-probe] nfctap: %s\n",
                     bonded ? "already bonded -> RequestConnection (the common case)"
                            : "NOT bonded -> a real pairing would be needed; only timing the read");
        if (bonded && addr.size() == 6) {
            const double t_req = bl_now();
            int rc = -1;
            wd_arm(12);
            try { rc = ((fna)vslot(x, BL_RequestConnection))(x, &addr); }
            catch (...) { clog_("nfctap: RequestConnection threw"); }
            wd_disarm();
            std::fprintf(stderr, "[cinder-probe] nfctap: RequestConnection rc=%d, %.0f ms after the "
                         "callback\n", rc, (t_req - listener.t_tap) * 1000.0);
            bl_wait_link(x, cmn, listener.t_tap, 30, "tap -> RequestConnection");
        }
    }

    wd_arm(12);
    try {
        // Leave the reader as we found it: if it was already running (rc 3) it belongs to
        // cinder-home, and stopping it would disarm the Home app's tap-to-pair for the rest of the
        // boot.
        if (rc_start == 0) { ((fn0)vslot(nfc, N_Stop))(nfc); ((fn0)vslot(nfc, N_Close))(nfc); }
        ((fnrem)vslot(nfc, N_RemoveListener))(nfc, (unsigned)(uintptr_t)&listener);
    } catch (...) {}
    wd_disarm();

    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

// Defined with --funcmode below. --btrx fm needs them: A2dpSink is FuncMode 2.
// FuncMode, read off libFuncMgrServiceFw.so (funcarch::GetName @0x7e00) — see --funcmode.
enum { FM_MEDIAPLAY = 0, FM_USBDAC = 1, FM_A2DPSINK = 2, FM_FM = 3,
       FM_DIRECTREC = 4, FM_DMR = 5, FM_DMS = 6, FM_INITIAL = 7, FM_INVALID = 9 };
static bool funcmode_enter(int mode);
static void funcmode_report(const char* when);
static void funcmode_recompose_adb(void);

// `fm` = also switch FuncMode to 2 (A2dpSink) for the run, the way Stock's Receiver mode must:
// FuncMgr's EnterFuncMode is what calls PathMgrService::SetPath, the audio route, and nothing else
// does (the USB-DAC lesson, reference: analysis/E_usbdac_ldac round l). The first --btrx never
// switched it. Because EnterFuncMode also re-runs SetUsbFunction, which can bounce adb, the fm run
// detaches first and arms a restore child — the --funcmode pattern.
static int btrx_probe(int secs, bool fm) {
    if (fm) {
        pid_t self = fork();
        if (self != 0) {
            std::fprintf(stderr, "[cinder-probe] btrx: detached (pid %d) — FuncMode 2 (A2dpSink) for %ds; "
                                 "follow the log file, not this shell.\n", (int)self, secs);
            std::fflush(nullptr);
            return 0;
        }
        signal(SIGHUP,  SIG_IGN);
        signal(SIGINT,  SIG_IGN);
        signal(SIGTERM, SIG_IGN);
        setsid();
        // /contents, not /tmp: the first run's log went with the reboot it was needed to explain.
        std::freopen("/contents/cinder-btrx.log", "a", stderr);
        // THE ESCAPE, forked BEFORE this process opens binder. The first run forked it after
        // StartForApplication; when the probe then died, the child still held the probe's binder fd,
        // so the framework kept a client with no mapping, and libpstcore's hang checker (thread
        // "fr_hang") rebooted the player on the next missed call (last_kmsg, 2026-09-29).
        pid_t kid = fork();
        if (kid == 0) {
            sleep((unsigned)(secs + 60));
            pst::core::Framework& cfw = pst::core::Framework::GetReference();
            cfw.StartForApplication(std::function<void()>(&pump_finish), true);
            funcmode_enter(FM_MEDIAPLAY);
            funcmode_recompose_adb();
            _exit(0);
        }
        std::fprintf(stderr, "[cinder-probe] btrx: restore child pid=%d — MediaPlay in %ds\n",
                     (int)kid, secs + 60);
    }
    start_probe_framework();

    if (fm) {
        funcmode_report("before");
        funcmode_enter(FM_A2DPSINK);
        sleep(3);
        funcmode_report("after EnterFuncMode(A2dpSink)");
        funcmode_recompose_adb();
    }

    void* rx  = _ZN3pst8services28BtPlayerServiceClientFactory14CreateInstanceEv();
    void* cmn = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    if (!rx) { clog_("btrx: no BtPlayerServiceClient"); _exit(1); }
    std::fprintf(stderr, "[cinder-probe] btrx: client=%p\n", rx);

    // Indices FROM THE VPTR (what vslot takes). The round-g table counted words from the vtable
    // SYMBOL, which starts with offset-to-top and the RTTI pointer — every entry 2 too high. The
    // first two --btrx runs therefore called GetConnectInformation(no args) for
    // GetAvSnkConnectionStatus and crashed in TransactionParam::GetStr (2026-09-29).
    enum { RX_GetAvSnkConnectionStatus = 3, RX_GetAvrcpConnectionStatus = 4,
           RX_RequestDisconnection = 9, RX_RequestStartConnectWait = 11,
           RX_RequestStopConnectWait = 12, RX_StartSound = 13, RX_StopSound = 14,
           RX_GetPlayStatus = 17, RX_GetTrackCodec = 24, RX_GetTrackFreq = 25,
           RX_GetTrackChannel = 26, RX_GetTrackScmst = 27, RX_GetBitrate = 28,
           RX_AddListener = 29, RX_RemoveListener = 30 };
    enum { VIDX_GetBtStatus = 3, VIDX_SetRfOnOff = 4, VIDX_SetDiscoverableMode = 6 };
    typedef int  (*fn0)(void*);
    typedef void (*fnb)(void*, const bool*);
    typedef int  (*fnadd)(void*, void*, const std::string*);
    typedef int  (*fnrem)(void*, unsigned);

    // Radio up if it is not already. Restored at the end only if WE powered it.
    int st = -1;
    try { if (cmn) st = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); } catch (...) {}
    bool we_powered = false;
    if (cmn && st != 2 && st != 3) {
        bool on = true;
        wd_arm(10);
        try { ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &on); we_powered = true; } catch (...) {}
        wd_disarm();
        for (int i = 0; i < 20; i++) { usleep(200000);
            try { st = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); } catch (...) {}
            if (st == 2 || st == 3) break; }
    }
    std::fprintf(stderr, "[cinder-probe] btrx: radio status=%d%s\n", st, we_powered ? " (we powered it)" : "");

    static ProbeRxListener listener;   // STATIC: the proxy keeps a RAW pointer to it
    std::string key("");
    int add = -1;
    wd_arm(12);
    try { add = ((fnadd)vslot(rx, RX_AddListener))(rx, (void*)&listener, &key); }
    catch (...) { clog_("btrx: AddListener THREW"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btrx: AddListener -> %d (0 = registered, as on BtCommon)\n", add);

    int snk0 = -1, avrcp0 = -1;
    try { snk0   = ((fn0)vslot(rx, RX_GetAvSnkConnectionStatus))(rx); } catch (...) {}
    try { avrcp0 = ((fn0)vslot(rx, RX_GetAvrcpConnectionStatus))(rx); } catch (...) {}
    std::fprintf(stderr, "[cinder-probe] btrx: before: AvSnk=%d Avrcp=%d\n", snk0, avrcp0);

    // Become connectable AND discoverable, then wait. RequestStartConnectWait is the sink-side
    // "listen for a phone"; SetDiscoverableMode is what makes the Walkman show up in the phone's
    // Bluetooth list at all if it has never been paired as a sink.
    int rcw = -1;
    wd_arm(10);
    try { rcw = ((fn0)vslot(rx, RX_RequestStartConnectWait))(rx); } catch (...) { clog_("btrx: StartConnectWait threw"); }
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] btrx: RequestStartConnectWait() rc=%d\n", rcw);
    if (cmn) {
        bool disc = true;
        wd_arm(8);
        try { ((fnb)vslot(cmn, VIDX_SetDiscoverableMode))(cmn, &disc); } catch (...) {}
        wd_disarm();
        clog_("btrx: SetDiscoverableMode(true) — pair the Walkman from your PHONE now");
    }

    std::fprintf(stderr, "[cinder-probe] btrx: waiting %ds — connect from a phone and PLAY something\n", secs);
    int last_snk = snk0, last_play = -1;
    for (int i = 0; i < secs * 4; i++) {
        usleep(250000);
        if (i % 8 != 7) continue;                       // report ~2 s apart
        int snk = -1, codec = -1, freq = -1, chan = -1, rate = -1, play = -1;
        try { snk   = ((fn0)vslot(rx, RX_GetAvSnkConnectionStatus))(rx); } catch (...) {}
        if (snk == snk0 && listener.calls == 0) continue;   // nothing has changed yet
        try { play  = ((fn0)vslot(rx, RX_GetPlayStatus))(rx);  } catch (...) {}
        try { codec = ((fn0)vslot(rx, RX_GetTrackCodec))(rx);  } catch (...) {}
        try { freq  = ((fn0)vslot(rx, RX_GetTrackFreq))(rx);   } catch (...) {}
        try { chan  = ((fn0)vslot(rx, RX_GetTrackChannel))(rx);} catch (...) {}
        try { rate  = ((fn0)vslot(rx, RX_GetBitrate))(rx);     } catch (...) {}
        // Raw values on purpose: the enumerators are NOT recovered, and this run is how the map
        // gets built. The service's own log prints codec/channel/frequency as 0x%02x.
        std::fprintf(stderr, "[cinder-probe] btrx: AvSnk=%d play=%d codec=0x%02x freq=0x%02x chan=0x%02x bitrate=%d\n",
                     snk, play, codec, freq, chan, rate);
        // StartSound is the sink's "open the audio track" — Sony's app would call it once a phone
        // is attached. Called each time the link or play status moves, logged, never assumed.
        if (snk != last_snk || play != last_play) {
            int rs = -1;
            wd_arm(10);
            try { rs = ((fn0)vslot(rx, RX_StartSound))(rx); } catch (...) { clog_("btrx: StartSound threw"); }
            wd_disarm();
            std::fprintf(stderr, "[cinder-probe] btrx: StartSound() rc=%d (link %d, play %d)\n", rs, snk, play);
            last_snk = snk;
            last_play = play;
        }
    }

    // Put everything back. StopSound before StopConnectWait, and disconnect whatever attached, so
    // the device is not left silently discoverable or holding a sink link.
    wd_arm(12);
    try { ((fn0)vslot(rx, RX_StopSound))(rx); } catch (...) {}
    try { ((fn0)vslot(rx, RX_RequestDisconnection))(rx); } catch (...) {}
    try { ((fn0)vslot(rx, RX_RequestStopConnectWait))(rx); } catch (...) {}
    if (cmn) { bool off = false; try { ((fnb)vslot(cmn, VIDX_SetDiscoverableMode))(cmn, &off); } catch (...) {} }
    try { ((fnrem)vslot(rx, RX_RemoveListener))(rx, (unsigned)(uintptr_t)&listener); } catch (...) {}
    if (we_powered && cmn) { bool off = false; try { ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &off); } catch (...) {} }
    wd_disarm();

    std::fprintf(stderr, "[cinder-probe] btrx: %d listener callback(s) total%s\n", listener.calls,
                 listener.calls ? "" : "  <== nothing arrived: either no phone connected, or the sink path is not live");
    clog_("btrx: restored (sound stopped, disconnected, connect-wait off, discoverable off)");
    if (fm) {
        funcmode_enter(FM_MEDIAPLAY);    // don't make the user wait out the restore child
        sleep(2);
        funcmode_report("restored");
        funcmode_recompose_adb();
    }
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}

static int btscan_probe(int secs) {
    start_probe_framework();

    void* cmn = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    if (!cmn) { clog_("btscan: no BtCommonServiceClient"); _exit(1); }

    enum { VIDX_GetBtStatus = 3, VIDX_SetRfOnOff = 4, VIDX_SetSearchMode = 14,
           VIDX_AddListener = 30, VIDX_RemoveListener = 31 };
    typedef int  (*fn0)(void*);
    typedef void (*fnb)(void*, const bool*);
    typedef int  (*fnadd)(void*, void*, const std::string*);
    typedef int  (*fnrem)(void*, unsigned);
    typedef int  (*fnsearch)(void*, const bool*, const unsigned short*);

    // Radio up, restored at the end if we powered it.
    int st = -1;
    try { st = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); } catch (...) {}
    bool we_powered = false;
    if (st != 2 && st != 3) {
        bool on = true;
        wd_arm(10);
        try { ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &on); we_powered = true; } catch (...) {}
        wd_disarm();
        for (int i = 0; i < 20; i++) { usleep(200000);
            try { st = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); } catch (...) {}
            if (st == 2 || st == 3) break; }
    }
    std::fprintf(stderr, "[cinder-probe] btscan: radio status=%d\n", st);

    static ProbeBtListener listener;   // must outlive the registration — the proxy keeps a RAW pointer
    const char* keys[] = { "", "BtCommonService" };
    int total = 0;
    for (int k = 0; k < 2 && total == 0; k++) {
        std::string key(keys[k]);
        int id = -1;
        wd_arm(12);
        try { id = ((fnadd)vslot(cmn, VIDX_AddListener))(cmn, (void*)&listener, &key); }
        catch (...) { clog_("btscan: AddListener THREW"); }
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] btscan: AddListener(key='%s') -> %d  "
                     "(1 = bad arg, 4 = no service; 0 is either failure or an OK-status)\n", keys[k], id);
        if (id == 1 || id == 4) continue;   // documented failures; anything else, carry on and MEASURE
        // Whether 0 means "registered" is exactly what the disassembly could not settle, so ask the
        // radio for something that answers over a NOTIFICATION rather than a return value. `GetRssi()`
        // (slot 25) is the ideal probe: it returns bool and its actual answer arrives as
        // OnNotifyRssi, so one callback proves the whole path without needing a discoverable device
        // in the room — and unlike a scan it cannot disturb audio that is already playing.
        {
            enum { VIDX_GetRssi = 25 };
            int rr = -1;
            wd_arm(10);
            try { rr = ((fn0)vslot(cmn, VIDX_GetRssi))(cmn); } catch (...) { clog_("btscan: GetRssi threw"); }
            wd_disarm();
            std::fprintf(stderr, "[cinder-probe] btscan: GetRssi() rc=%d — expecting OnNotifyRssi\n", rr);
            for (int i = 0; i < 20 && listener.calls == 0; i++) usleep(100000);
            std::fprintf(stderr, "[cinder-probe] btscan: after GetRssi: %d callback(s)%s\n",
                         listener.calls,
                         listener.calls ? "  <== REGISTRATION WORKS" : "  (no callback yet)");
        }

        bool on = true;
        unsigned short dur = (unsigned short)secs;
        int rc = -1;
        wd_arm(12);
        try { rc = ((fnsearch)vslot(cmn, VIDX_SetSearchMode))(cmn, &on, &dur); }
        catch (...) { clog_("btscan: SetSearchMode THREW"); }
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] btscan: SetSearchMode(true, %u) rc=%d — put a device in "
                     "pairing mode NOW\n", dur, rc);

        for (int i = 0; i < secs; i++) {
            usleep(1000000);
            if (i % 5 == 4) std::fprintf(stderr, "[cinder-probe] btscan:   t+%ds callbacks=%d found=%d\n",
                                         i + 1, listener.calls, listener.found);
        }
        bool off = false;
        wd_arm(12);
        try { ((fnsearch)vslot(cmn, VIDX_SetSearchMode))(cmn, &off, &dur); } catch (...) {}
        wd_disarm();
        total = listener.calls + listener.found;
        std::fprintf(stderr, "[cinder-probe] btscan: key='%s' -> %d callbacks, %d devices\n",
                     keys[k], listener.calls, listener.found);

        // UNREGISTRATION, and it matters more than it looks: the proxy holds a RAW pointer to our
        // object, so a listener that outlives its registration is a use-after-free in the Home app
        // the moment a notification arrives.
        //
        // AddListener hands back no id (0 = OK), yet the client's RemoveListener takes an `unsigned`
        // and rejects 0 with rc 1 — so that argument can only be the LISTENER POINTER itself. Test it
        // instead of assuming: remove, then toggle the scan again (which reliably produced an
        // OnNotifyBtStatus above) and require the callback count to stop moving.
        {
            unsigned handle = (unsigned)(uintptr_t)&listener;
            int rrc = -1;
            wd_arm(12);
            try { rrc = ((fnrem)vslot(cmn, VIDX_RemoveListener))(cmn, handle); }
            catch (...) { clog_("btscan: RemoveListener threw"); }
            wd_disarm();
            std::fprintf(stderr, "[cinder-probe] btscan: RemoveListener(%#x /* &listener */) rc=%d\n",
                         handle, rrc);
            int before = listener.calls + listener.found;
            bool on2 = true, off2 = false;
            unsigned short d2 = 2;
            wd_arm(12);
            try {
                ((fnsearch)vslot(cmn, VIDX_SetSearchMode))(cmn, &on2, &d2);
                usleep(1500000);
                ((fnsearch)vslot(cmn, VIDX_SetSearchMode))(cmn, &off2, &d2);
            } catch (...) {}
            wd_disarm();
            usleep(500000);
            int after = listener.calls + listener.found;
            std::fprintf(stderr, "[cinder-probe] btscan: post-remove callbacks %d -> %d\n", before, after);

            // NEGATIVE CONTROL. Silence after a remove proves nothing unless the same stimulus DOES
            // produce a callback while registered — otherwise "no callbacks" might just mean the
            // toggle changed no state. Re-register and repeat the identical toggle.
            std::string k2("");
            int id2 = -1;
            wd_arm(12);
            try { id2 = ((fnadd)vslot(cmn, VIDX_AddListener))(cmn, (void*)&listener, &k2); } catch (...) {}
            wd_disarm();
            int mid = listener.calls + listener.found;
            wd_arm(12);
            try {
                ((fnsearch)vslot(cmn, VIDX_SetSearchMode))(cmn, &on2, &d2);
                usleep(1500000);
                ((fnsearch)vslot(cmn, VIDX_SetSearchMode))(cmn, &off2, &d2);
            } catch (...) {}
            wd_disarm();
            usleep(500000);
            int again = listener.calls + listener.found;
            std::fprintf(stderr, "[cinder-probe] btscan: re-registered (rc=%d) same toggle: %d -> %d\n",
                         id2, mid, again);
            if (again > mid && after == before)
                clog_("btscan: *** RemoveListener CONFIRMED — the unsigned IS the listener pointer: "
                      "identical stimulus fired while registered and was silent while removed ***");
            else if (after > before)
                clog_("btscan: RemoveListener did NOT unregister — that argument is not the pointer");
            else
                clog_("btscan: inconclusive — the toggle produced no callback even while registered, "
                      "so the earlier silence proves nothing. Needs a different stimulus.");
            wd_arm(12);
            try { ((fnrem)vslot(cmn, VIDX_RemoveListener))(cmn, handle); } catch (...) {}
            wd_disarm();
        }
    }

    if (total == 0)
        clog_("btscan: NO callbacks on either key. Either the filter key is something else again, or "
              "nothing was discoverable nearby — rerun with a phone in pairing mode before blaming "
              "the ABI");
    else
        clog_("btscan: *** the listener ABI WORKS — raw pointer + vtable slots, no IBinderObject ***");

    if (we_powered) {
        bool off = false;
        wd_arm(10);
        try { ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &off); } catch (...) {}
        wd_disarm();
        clog_("btscan: radio powered back OFF (it was off when this started)");
    }
    g_pump_run = false;
    std::fflush(nullptr);
    _exit(0);
}
