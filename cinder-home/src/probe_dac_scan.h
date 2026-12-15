// probe_dac_scan.h — the bt, dac, FM-over-BT capture, FM regmon, scan, storage, gain, volume-curve, power and codec probes, and a2dp_listen.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once

// ── --bt : reconnect the last paired Bluetooth device ────────────────────────────────────────
//
// Headphones paired under stock stay paired under Cinder — the link key belongs to Sony's BT
// service, not to whichever app is foreground. What does NOT happen is the CONNECT: stock calls it
// at boot and Cinder calls nothing, so they sit paired and silent.
//
// `RequestLastDeviceConnection` (transmitter vtable slot 7) takes NO arguments — decompiled
// 2026-07-29, `void(this)`. So this needs no device address, no pairing UI and no
// BtCommonServiceClient. Same client the --ldac probe already proved constructs and responds.
//
// 2026-07-29 run 2: that connect returned quietly and the status never moved off 0. The pump was
// turning and the radio read ON, so the call was delivered and declined. First candidate for why:
// the --ldac path calls `SetCurrentSource(true)` and this one did not — the transmitter plausibly
// refuses to connect while it is not the current source. One extra call to test it.
//
// `GetConnectInformation(this, int*)` (slot 5, decompiled) is read-only and tells us whether a
// "last device" record exists at all; if SetCurrentSource does not fix it, that number is the
// evidence for the addressed-connect fallback (GetPairedDeviceInfo -> RequestConnection).
enum { VIDX_GetAvSrcConnectionStatus = 3, VIDX_GetConnectInformation = 5,
       VIDX_RequestLastDeviceConnection = 7, VIDX_RequestDisconnection = 8,
       VIDX_SetCurrentSourceBt = 12 };
// BtCommonServiceClient — the RADIO, which is a different service from the transmitter. Cinder's
// on/off toggle has always been UI-only (`SetRfOnOff` is never called), so the radio is in
// whatever state something else left it, and a connect against a powered-down radio would look
// exactly like the connect not working.
extern "C" void* _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv(void);
enum { VIDX_GetBtStatus = 3, VIDX_SetRfOnOff = 4 };

static int bt_probe(bool disconnect, bool cycle) {
    install_diagnostics();
    clog_("bt: Framework::GetReference() + StartForApplication …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] bt: StartForApplication returned %d\n", sr);
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    std::fprintf(stderr, "[cinder-probe] bt: pump running (%u ticks)\n", g_pump_ticks);

    clog_("bt: BtTransmitterServiceClientFactory::CreateInstance() …");
    wd_arm(12);
    void* bt = _ZN3pst8services33BtTransmitterServiceClientFactory14CreateInstanceEv();
    wd_disarm();
    if (!bt) { clog_("bt: CreateInstance returned NULL — STOP"); return 1; }

    typedef int (*fn0)(void*);
    typedef void (*fnb)(void*, const bool*);

    // Radio first. Everything below is meaningless against a powered-down radio.
    clog_("bt: BtCommonServiceClientFactory::CreateInstance() …");
    wd_arm(12);
    void* cmn = _ZN3pst8services28BtCommonServiceClientFactory14CreateInstanceEv();
    wd_disarm();
    int rf = -1;
    if (cmn) {
        wd_arm(10); rf = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); wd_disarm();
        std::fprintf(stderr, "[cinder-probe] bt: GetBtStatus = %d\n", rf);
        if (rf == 0) {
            clog_("bt: radio reads OFF — SetRfOnOff(true) …");
            bool on = true;
            wd_arm(15); ((fnb)vslot(cmn, VIDX_SetRfOnOff))(cmn, &on); wd_disarm();
            for (int i = 0; i < 10; i++) {
                usleep(500000);
                wd_arm(10); rf = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); wd_disarm();
                if (rf != 0) break;
            }
            std::fprintf(stderr, "[cinder-probe] bt: GetBtStatus after power-on = %d\n", rf);
        }
    } else {
        clog_("bt: BtCommonServiceClient CreateInstance returned NULL");
    }

    // `cycle` exists to answer ONE question: is the BT middleware alive and acting on what we send
    // it? The connect path is silent all the way down — the service logs "last device found" and
    // then nothing, and MTK's stack (mtkbt + libBtMw, not BlueZ) logs nothing to any logcat buffer.
    // So a declined connect and a dead middleware look identical from outside.
    //
    // Powering the radio down and back up is the strongest liveness test available WITHOUT guessing
    // a new vtable signature: it reuses SetRfOnOff (slot 4) and GetBtStatus (slot 3), both already
    // exercised. If GetBtStatus moves 7 -> 0 -> 7 the middleware is provably responsive and the
    // connect failure lies with the peer or the profile, not with our call. If it does not move,
    // the stack is wedged and that is the bug.
    if (cycle && cmn) {
        typedef void (*fnb2)(void*, const bool*);
        bool off = false, on = true;
        clog_("bt: cycle: SetRfOnOff(false) …");
        wd_arm(15); ((fnb2)vslot(cmn, VIDX_SetRfOnOff))(cmn, &off); wd_disarm();
        int low = rf;
        for (int i = 0; i < 20; i++) {
            usleep(500000);
            wd_arm(10); low = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); wd_disarm();
            if (low != rf) break;
        }
        std::fprintf(stderr, "[cinder-probe] bt: cycle: status after off = %d%s\n", low,
                     low == rf ? "   <-- UNCHANGED: radio ignored the request" : "");
        clog_("bt: cycle: SetRfOnOff(true) …");
        wd_arm(15); ((fnb2)vslot(cmn, VIDX_SetRfOnOff))(cmn, &on); wd_disarm();
        int back = low;
        for (int i = 0; i < 30; i++) {
            usleep(500000);
            wd_arm(10); back = ((fn0)vslot(cmn, VIDX_GetBtStatus))(cmn); wd_disarm();
            if (back != low) break;
        }
        std::fprintf(stderr, "[cinder-probe] bt: cycle: status after on = %d%s\n", back,
                     back == low ? "   <-- STUCK: radio did not come back" : "");
        sleep(2);
    }

    wd_arm(10);
    int before = ((fn0)vslot(bt, VIDX_GetAvSrcConnectionStatus))(bt);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] bt: AvSrc status before = %d\n", before);

    if (!disconnect) {
        // Candidate 1: become the current source before asking for a connection.
        clog_("bt: SetCurrentSource(true) …");
        bool t = true;
        wd_arm(15); ((fnb)vslot(bt, VIDX_SetCurrentSourceBt))(bt, &t); wd_disarm();
        usleep(500000);
    }

    if (disconnect) {
        clog_("bt: RequestDisconnection() …");
        wd_arm(15); ((fn0)vslot(bt, VIDX_RequestDisconnection))(bt); wd_disarm();
    } else {
        clog_("bt: RequestLastDeviceConnection() …");
        wd_arm(20); ((fn0)vslot(bt, VIDX_RequestLastDeviceConnection))(bt); wd_disarm();
    }
    // The connect is asynchronous — the reply and the state change both arrive on the looper, so
    // poll the status rather than reading it once and calling it a failure.
    for (int i = 0; i < 12; i++) {
        usleep(1000000);
        wd_arm(10);
        int now = ((fn0)vslot(bt, VIDX_GetAvSrcConnectionStatus))(bt);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] bt: +%2ds status = %d%s\n", i + 1, now,
                     now != before ? "   <-- CHANGED" : "");
        if (now != before) break;
    }

    // NOT calling GetConnectInformation (slot 5). Two attempts crashed at a byte-identical fault
    // address inside `TransactionParam::GetStr(std::string&)`, which is what a *wrong out-param
    // shape* looks like, not a wrong slot. Reading the stub's marshalling settled it: 0xf7b0 makes
    // no `TransactionParam::Set*` call before the send (so it takes no input), and unpacks the
    // reply as Get, Get, GetStr, Get, Get — i.e. it fills a STRUCT containing a std::string at an
    // offset we have not recovered. Passing an `int*` or a bare `std::string*` lands the GetStr
    // write at a garbage offset inside that struct. Recover the layout before calling it again.
    //
    // It is not needed for the connect question anyway: logcat already proves the record exists —
    // `BtTransmitterService.cc:257  last device found [00:00:5E:00:53:01]`.

    g_pump_run = false;
    std::fprintf(stderr, "[cinder-probe] bt: done (%u pump ticks)\n", g_pump_ticks);
    std::fflush(nullptr);
    _exit(0);
}

// ── --dac : make the USB-DAC actually audible ────────────────────────────────────────────────
//
// The gadget half already works: `cinder-msc dac-on` flips `sys.sony.config` to `uac` and the PC
// enumerates a sound card. But nothing comes out of the 3.5 mm jack, because enumerating a gadget
// is not the same as playing through it — something has to tell Sony's player service to open the
// render path, and Cinder never did.
//
// That is `UsbDeviceAudioPlayerServiceClient::Start` (vtable slot 4). Its service-side signature is
// exported in full, which is a rare luxury here:
//
//   UsbDeviceAudioPlayerService::Start(IUsbDeviceAudioPlayerService::stream_info_t&)
//   UsbDeviceAudioPlayerService::GetStatus(IUsbDeviceAudioPlayerService::stream_info_t&)
//
// The ref is NON-const on both, so `stream_info_t` is an OUT param the service fills in. The client
// stub at 0x235a4 unpacks the reply with six plain `TransactionParam::Get` calls and NO `GetStr`,
// so every field is a scalar and a zeroed buffer is safe to hand it. (That distinction is not
// pedantry: it is exactly what made `BtTransmitterServiceClient::GetConnectInformation` crash —
// that one DOES contain a std::string, so a zeroed buffer put the GetStr write at a garbage
// offset. Check for GetStr before trusting a buffer to any out-param on this platform.)
extern "C" void* _ZN3pst8services40UsbDeviceAudioPlayerServiceClientFactory14CreateInstanceEv(void);
enum { VIDX_UacGetStatus = 3, VIDX_UacStart = 4, VIDX_UacStop = 5 };

static void dump_stream_info(const char* tag, const unsigned* si) {
    std::fprintf(stderr,
                 "[cinder-probe] dac: %s stream_info = %u %u %u %u %u %u  (%08x %08x %08x)\n",
                 tag, si[0], si[1], si[2], si[3], si[4], si[5], si[0], si[1], si[2]);
}

static int dac_probe(bool stop) {
    install_diagnostics();
    clog_("dac: Framework::GetReference() + StartForApplication …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] dac: StartForApplication returned %d\n", sr);
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    std::fprintf(stderr, "[cinder-probe] dac: pump running (%u ticks)\n", g_pump_ticks);
    if (g_pump_ticks == 0) {
        clog_("dac: pump never ticked — NOTHING below this line is trustworthy");
    }

    clog_("dac: UsbDeviceAudioPlayerServiceClientFactory::CreateInstance() …");
    wd_arm(12);
    void* uac = _ZN3pst8services40UsbDeviceAudioPlayerServiceClientFactory14CreateInstanceEv();
    wd_disarm();
    if (!uac) { clog_("dac: CreateInstance returned NULL — STOP"); return 1; }

    typedef void (*fnp)(void*, void*);
    // Oversized and zeroed: we know the field COUNT (six reads) but not the struct's true size,
    // and over-allocating an out-param buffer is free while under-allocating corrupts the stack.
    unsigned si[32];

    std::memset(si, 0, sizeof si);
    wd_arm(10); ((fnp)vslot(uac, VIDX_UacGetStatus))(uac, si); wd_disarm();
    dump_stream_info("before ", si);

    if (stop) {
        clog_("dac: Stop() …");
        std::memset(si, 0, sizeof si);
        wd_arm(15); ((fnp)vslot(uac, VIDX_UacStop))(uac, si); wd_disarm();
    } else {
        clog_("dac: Start() …");
        std::memset(si, 0, sizeof si);
        wd_arm(15); ((fnp)vslot(uac, VIDX_UacStart))(uac, si); wd_disarm();
        dump_stream_info("at Start", si);
    }

    for (int i = 0; i < 8; i++) {
        usleep(1000000);
        std::memset(si, 0, sizeof si);
        wd_arm(10); ((fnp)vslot(uac, VIDX_UacGetStatus))(uac, si); wd_disarm();
        std::fprintf(stderr, "[cinder-probe] dac: +%ds status = %u %u %u %u %u %u\n",
                     i + 1, si[0], si[1], si[2], si[3], si[4], si[5]);
    }

    g_pump_run = false;
    std::fprintf(stderr, "[cinder-probe] dac: done (%u pump ticks)\n", g_pump_ticks);
    std::fflush(nullptr);
    _exit(0);
}

static long fm_now_ms() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

// --fm btcap [kHz] : prove the Bluetooth bridge has a real source.
//
// The FM screen has a BT OUT button whose whole premise is that FM becomes PCM on hw:0,1, and that
// premise had never been tested — it was reasoned from the codec's `analog input device` mux having
// a `tuner` item. This is the controlled version: capture with the mux routed to the tuner, then
// with it OFF as a control, then routed again. If the route is what makes the difference, the
// middle number collapses. If all three are the same, the bridge would be transmitting whatever is
// on that ADC regardless of the radio, which is not the feature.
static int fm_btcap(int khz) {
    char m[224];
    int rc = cinder_tuner_start(khz);
    std::snprintf(m, sizeof m, "fm-btcap: start(%d kHz) rc=%d signal=%d", khz, rc,
                  cinder_tuner_signal());
    clog_(m);
    usleep(400000);

    int on1 = cinder_tuner_capture_rms(500);
    std::system("amixer -c0 cset numid=26 0 >/dev/null 2>&1");   // control: ADC source OFF
    usleep(300000);
    int off = cinder_tuner_capture_rms(500);
    std::system("amixer -c0 cset numid=26 1 >/dev/null 2>&1");   // routed again
    usleep(300000);
    int on2 = cinder_tuner_capture_rms(500);

    std::snprintf(m, sizeof m,
                  "fm-btcap: RMS  routed=%d  MUX-OFF(control)=%d  routed-again=%d", on1, off, on2);
    clog_(m);
    if (on1 > 0 && off >= 0 && on1 > off * 2 && on2 > off * 2)
        clog_("fm-btcap: VERDICT — the route is what carries it; hw:0,1 is a real FM source");
    else if (on1 <= 0)
        clog_("fm-btcap: VERDICT — capture failed to open; BT out cannot work");
    else
        clog_("fm-btcap: VERDICT — INCONCLUSIVE, control did not separate (see numbers above)");

    cinder_tuner_stop();
    return 0;
}

static int fm_regmon() {
    char m[256];
    std::snprintf(m, sizeof m, "fm-regmon: cinder_tuner_hw()=%d (1 = chip registers reachable)",
                  cinder_tuner_hw());
    clog_(m);
    if (!cinder_tuner_hw()) {
        clog_("fm-regmon: no register path — run /system/vendor/cinder/bin/cinder-fm first");
        return 1;
    }

    // The chip has to be powered for its registers to describe anything, and Sony's Open() owns
    // that sequence — same reason cinder_tuner_scan brings the service up around a cold sweep.
    int rc = cinder_tuner_start(97300);
    std::snprintf(m, sizeof m, "fm-regmon: start rc=%d  freq=%d kHz  signal=%d  stereo=%d",
                  rc, cinder_tuner_get_khz(), cinder_tuner_signal(), cinder_tuner_stereo());
    clog_(m);

    int found[8] = {0};
    long t0 = fm_now_ms();
    int n = cinder_tuner_scan(87500, 108000, found, 8);
    long dt = fm_now_ms() - t0;
    std::snprintf(m, sizeof m, "fm-regmon: scan found %d station(s) in %ld ms", n, dt);
    clog_(m);
    for (int i = 0; i < n; i++) {
        cinder_tuner_set_khz(found[i]);
        usleep(120000);
        std::snprintf(m, sizeof m, "fm-regmon:   %6.1f MHz  signal=%2d  stereo=%d",
                      found[i] / 1000.0, cinder_tuner_signal(), cinder_tuner_stereo());
        clog_(m);
    }

    cinder_tuner_set_khz(87500);
    t0 = fm_now_ms();
    int hit = cinder_tuner_seek(87500, +1, nullptr);
    dt = fm_now_ms() - t0;
    std::snprintf(m, sizeof m, "fm-regmon: hw seek up from 87.5 -> %.1f MHz in %ld ms (0 = nothing)",
                  hit / 1000.0, dt);
    clog_(m);

    cinder_tuner_stop();
    clog_("fm-regmon: done (tuner stopped, chip left as the driver had it)");
    return 0;
}

// ── --scan : ask Sony's MediaStore to RE-SCAN the library ────────────────────────────────────
//
// WHY THIS EXISTS. `/db/MTPDB.dat` is written by Sony's MediaStoreService, and the thing that used
// to ASK it to rescan after music arrived was the stock Qt app that Cinder replaces. Cinder reads
// that SQLite file and has never called MediaStore at all, so music copied over USB-MSC stays
// invisible and deleted music stays listed. Measured 2026-08-26: 7 albums / 68 tracks pushed that
// evening were absent from a DB frozen at 16:49 the previous day, and 84 rows pointed at files
// that no longer existed. Both symptoms, one missing call.
//
// WHY IT IS SAFE TO TRY. Checklist rule 4 — never guess a vtable slot into a core Sony service —
// is satisfied outright here, because NOTHING below is guessed. `libMediaStoreServiceClient.so`
// exports the scanner as a CONCRETE class, so every entry point is a real dynamic symbol, taken
// verbatim from `nm -D`:
//
//   _ZN3pst8services10mediastore17MediaStoreService11GetInstanceEv
//   _ZN3pst8services12mediascanner12MediaScannerC1EP18IMediaStoreService
//   _ZN3pst8services12mediascanner12MediaScanner4ScanEPNS1_21IMediaScannerListenerENS_12mediascanner10language_tE
//   _ZN3pst8services12mediascanner12MediaScanner8ScanFileEPNS1_21IMediaScannerListenerERKNSt3__112basic_stringIcNS5_11char_traitsIcEENS5_9allocatorIcEEEENS_12mediascanner10language_tE
//   _ZN3pst8services12mediascanner12MediaScanner6CancelEv
//   _ZN3pst8services12mediascanner12MediaScannerD1Ev
//
// They are bound by `asm()` label rather than by re-declaring Sony's classes, deliberately: a
// hand-written class declaration has to reproduce the object LAYOUT correctly as well as the
// name, and getting that subtly wrong is how you corrupt a service's memory while every symbol
// still resolves. Binding the mangled name directly means the only thing that has to be right is
// the argument list, which the mangling states explicitly.
//
// THE ONE PIECE OF ABI THAT IS INFERRED, AND HOW IT WAS READ RATHER THAN GUESSED. A listener is
// an interface WE implement, so its vtable order is on us. It was read straight off the two call
// sites in the shipped library (objdump, addresses as-is in the 08-26 firmware):
//
//   MediaScanner::OnFinished  fed8: ldr r0,[r0,#8]   feda: cbz r0,...  fee4: ldr ip,[r2,#8]
//   MediaScanner::OnProgress  ff2c: ldr r0,[r0,#12]  ff2e: cbz r0,...  ff32: ldr ip,[r3,#12]
//
// so the user listener lives at MediaScanner+8 (finished) and +12 (progress), and is called
// through vtable byte offsets 8 and 12 — slots 2 and 3. With the standard Itanium two-slot
// destructor at 0 and 1, a class declared as { virtual ~L(); virtual OnFinished; virtual
// OnProgress; } lands exactly there, which is what Listener below is.
//
// AND THE SAFETY NET UNDER THAT: both call sites `cbz` the listener first. A NULL listener is
// explicitly handled by Sony's code, so `--scan go` can be run with no listener at all
// (`--scan go nolisten`) and the scan still happens, just silently. That is the fallback if the
// listener shape ever turns out to be wrong on another firmware.
//
// STAGING. Bare `--scan` INSPECTS ONLY: it brings the framework up, takes the singleton, and
// prints what it found without scanning anything. `--scan go` is the one that acts.
//
//   cinder-probe --scan                    inspect: singleton + inner proxy, no scan
//   cinder-probe --scan go [lang=N] [secs=N]  full library scan (default lang 0, watch 120 s)
//   cinder-probe --scan go nolisten         same, with a NULL listener (no progress output)
//   cinder-probe --scan file <path> [lang=N] rescan ONE file
//
// Cancel() is called on the way out of every path that started a scan, including the watchdog.

class IMediaStoreService;  // opaque: `P18IMediaStoreService` in the mangling is a GLOBAL-scope class

extern "C" {
void* ms_get_instance()
    asm("_ZN3pst8services10mediastore17MediaStoreService11GetInstanceEv");
void* msc_ctor(void* self, void* store)
    asm("_ZN3pst8services12mediascanner12MediaScannerC1EP18IMediaStoreService");
void  msc_dtor(void* self)
    asm("_ZN3pst8services12mediascanner12MediaScannerD1Ev");
int   msc_scan(void* self, void* listener, int lang)
    asm("_ZN3pst8services12mediascanner12MediaScanner4ScanEPNS1_21IMediaScannerListenerENS_12mediascanner10language_tE");
int   msc_scan_file(void* self, void* listener, const void* path_std_string, int lang)
    asm("_ZN3pst8services12mediascanner12MediaScanner8ScanFileEPNS1_21IMediaScannerListenerERKNSt3__112basic_stringIcNS5_11char_traitsIcEENS5_9allocatorIcEEEENS_12mediascanner10language_tE");
int   msc_cancel(void* self)
    asm("_ZN3pst8services12mediascanner12MediaScanner6CancelEv");
// Scan() itself passes an EMPTY root string to the service (the PC-relative literal at fdaa
// resolves to ""), so WHERE it scans has to come from the service's own configuration. The
// three-string GetConfig is the cheapest window onto that: all three are plain std::string
// out-params, so it can be called without modelling Sony's Config struct.
void  mss_get_config3(void* self, void* a, void* b, void* c)
    asm("_ZN3pst8services10mediastore17MediaStoreService9GetConfigERNSt3__112basic_stringIcNS3_11char_traitsIcEENS3_9allocatorIcEEEESA_SA_");
// The 3-string + category-dirs overload. Used in preference to SetConfig(Config const&) — which is
// what the stock app calls — because `Config` is an opaque struct whose layout would have to be
// reproduced exactly, and getting a member offset wrong writes through a core service's memory
// while every symbol still resolves. This overload takes the same fields as plain arguments, so
// the only thing that has to be right is the argument list, which the mangling states outright.
void  mss_set_config3(void* self, const void* a, const void* b, const void* c, const void* dirs)
    asm("_ZN3pst8services10mediastore17MediaStoreService9SetConfigERKNSt3__112basic_stringIcNS3_11char_traitsIcEENS3_9allocatorIcEEEESB_SB_RKNS3_6vectorIS9_NS7_IS9_EEEE");
}

// The user-side listener. Slot order is fixed by the two call sites quoted above; do not reorder.
namespace {
class ScanListener {
public:
    virtual ~ScanListener() {}
    virtual void OnFinished(int status) {          // vtable slot 2  (MediaScanner+8)
        std::fprintf(stderr, "[cinder-probe] scan: *** OnFinished(status=%d) ***\n", status);
        std::fflush(stderr);
        finished = true; last_status = status;
    }
    virtual void OnProgress(int done, int total) { // vtable slot 3  (MediaScanner+12)
        // Throttled to one line a second: a 3,400-track scan would otherwise emit thousands of
        // lines through a serial-speed stderr and slow down the very thing being measured.
        static long last_ms = 0;
        long now = fm_now_ms();
        ++progress_calls;
        if (now - last_ms < 1000 && done != total) return;
        last_ms = now;
        std::fprintf(stderr, "[cinder-probe] scan: progress %d/%d (%u callbacks so far)\n",
                     done, total, progress_calls);
        std::fflush(stderr);
    }
    volatile bool finished = false;
    volatile int  last_status = -1;
    volatile unsigned progress_calls = 0;
};
} // namespace

// The DB's whole observable state, so a scan that commits through a write-ahead log and leaves
// the main file's 2-second-granularity vfat mtime untouched is still seen as a change. Same
// reasoning (and the same failure) as main.cpp's db_signature().
static void scan_db_stat(const char* tag) {
    struct { const char* p; } files[] = {
        {"/db/MTPDB.dat"}, {"/db/MTPDB.dat-wal"}, {"/db/MTPDB.dat-journal"},
    };
    for (unsigned i = 0; i < sizeof files / sizeof files[0]; ++i) {
        struct stat st;
        if (::stat(files[i].p, &st) != 0) {
            if (i == 0) std::fprintf(stderr, "[cinder-probe] scan: %s %s ABSENT\n", tag, files[i].p);
            continue;
        }
        std::fprintf(stderr, "[cinder-probe] scan: %s %-22s size=%lld mtime=%ld ino=%lu\n",
                     tag, files[i].p, (long long)st.st_size, (long)st.st_mtime,
                     (unsigned long)st.st_ino);
    }
    std::fflush(stderr);
}

// --scan config: candidate MediaStore configuration to install before anything is scanned.
// SetConfig ON ITS OWN NEVER TOUCHES THE DATABASE — only Scan/ScanFile write. That is what makes
// guessing here safe to iterate: install a candidate, read it straight back with GetConfig, and
// judge it on the readback and on whether Scan stops returning 20. Nothing is scanned unless the
// command line also says `go`.
static const char* g_cfg_a = nullptr;
static const char* g_cfg_b = nullptr;
static const char* g_cfg_c = nullptr;
static const char* g_cfg_dirs = nullptr;   // comma-separated category directories
static bool g_cfg_set = false;

static int  g_scan_mode = 0;      // 0 = inspect only, 1 = full scan, 2 = single file
static int  g_scan_lang = 0;
static int  g_scan_secs = 120;
static bool g_scan_listen = true;
static const char* g_scan_path = nullptr;

static void scan_job_entry() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] scan: job running (fw=%p) — starting Pump() thread\n",
                 (void*)&fw);
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) {
        clog_("scan: pthread_create FAILED"); _exit(1);
    }
    usleep(300000);
    std::fprintf(stderr, "[cinder-probe] scan: %u pump ticks before GetInstance\n", g_pump_ticks);

    scan_db_stat("before ");

    // MediaStoreService::GetInstance() is a lazy singleton: `new(28)` + ctor on first call, then
    // the cached pointer. It cannot fail without crashing inside Sony's code, so a null here means
    // the library did not load, not that the service is down.
    wd_arm(12);
    void* svc = ms_get_instance();
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] scan: MediaStoreService::GetInstance() = %p  "
                 "BinderLastError=%d\n", svc, pst::core::Framework::GetBinderLastError());
    if (!svc) { clog_("scan: no singleton — libMediaStoreServiceClient did not initialise"); _exit(2); }

    // MediaScanner's ctor takes the INNER binder proxy, not the singleton. Read off the singleton
    // at +4, which is where both GetMediaScanner (b842: ldr r0,[r5,#4]) and Scan itself
    // (fdd4: ldr r0,[r5,#4]) fetch the object they make the IPC call through. Taking it directly
    // avoids modelling GetMediaScanner()'s by-value (sret) return type, which the mangling does
    // not state and which would have to be guessed.
    void* proxy = *reinterpret_cast<void**>(reinterpret_cast<char*>(svc) + 4);
    std::fprintf(stderr, "[cinder-probe] scan: inner IMediaStoreService* (singleton+4) = %p\n", proxy);
    if (!proxy) { clog_("scan: inner proxy is NULL — the service side is not up"); _exit(3); }
    void* proxy_vptr = *reinterpret_cast<void**>(proxy);
    std::fprintf(stderr, "[cinder-probe] scan: proxy vptr = %p (non-null means a live C++ object)\n",
                 proxy_vptr);

    if (g_cfg_set) {
        std::string a(g_cfg_a ? g_cfg_a : ""), b(g_cfg_b ? g_cfg_b : ""), c(g_cfg_c ? g_cfg_c : "");
        std::vector<std::string> dirs;
        if (g_cfg_dirs) {
            const char* p = g_cfg_dirs;
            while (*p) {
                const char* comma = std::strchr(p, ',');
                if (comma) { dirs.push_back(std::string(p, (size_t)(comma - p))); p = comma + 1; }
                else { dirs.push_back(std::string(p)); break; }
            }
        }
        std::fprintf(stderr, "[cinder-probe] scan: SetConfig(\"%s\", \"%s\", \"%s\", %u dir(s):",
                     a.c_str(), b.c_str(), c.c_str(), (unsigned)dirs.size());
        for (size_t i = 0; i < dirs.size(); ++i) std::fprintf(stderr, " \"%s\"", dirs[i].c_str());
        std::fprintf(stderr, ") …\n");
        std::fflush(stderr);
        wd_arm(15);
        mss_set_config3(svc, &a, &b, &c, &dirs);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] scan: SetConfig returned (void)  BinderLastError=%d\n",
                     pst::core::Framework::GetBinderLastError());
    }

    // What does the service think it is scanning? Scan() supplies no path of its own, so if these
    // come back empty the answer to "why did Scan return 20" is that nothing told MediaStore where
    // the music lives — which is a SetConfig problem, not a scanner problem.
    {
        std::string a, b, c;
        wd_arm(12);
        mss_get_config3(svc, &a, &b, &c);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] scan: GetConfig -> [1]=\"%s\" [2]=\"%s\" [3]=\"%s\"\n",
                     a.c_str(), b.c_str(), c.c_str());
        std::fflush(stderr);
    }

    if (g_scan_mode == 0) {
        clog_("scan: INSPECT ONLY — nothing was scanned. Re-run with `--scan go` to actually scan.");
        _exit(0);
    }

    // 64 bytes for a 16-byte object (vptr, store, listener, listener — read from the ctor at
    // fd06/fd0e). Oversized on purpose and zeroed first: if a different firmware's MediaScanner
    // carries more state, it writes into slack instead of off the end of the buffer.
    static unsigned long long scanner_buf[8];
    std::memset(scanner_buf, 0, sizeof scanner_buf);
    void* scanner = scanner_buf;
    wd_arm(12);
    msc_ctor(scanner, proxy);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] scan: MediaScanner constructed at %p (vptr=%p store=%p)\n",
                 scanner, ((void**)scanner)[0], ((void**)scanner)[1]);

    static ScanListener listener;
    void* lp = g_scan_listen ? static_cast<void*>(&listener) : nullptr;
    std::fprintf(stderr, "[cinder-probe] scan: listener = %p%s\n", lp,
                 lp ? "" : " (NULL — Sony's OnFinished/OnProgress cbz it, so this is handled)");

    int rc;
    if (g_scan_mode == 2) {
        std::string path(g_scan_path);
        std::fprintf(stderr, "[cinder-probe] scan: ScanFile(\"%s\", lang=%d) …\n",
                     path.c_str(), g_scan_lang);
        wd_arm(30);
        rc = msc_scan_file(scanner, lp, &path, g_scan_lang);
        wd_disarm();
    } else {
        std::fprintf(stderr, "[cinder-probe] scan: Scan(lang=%d) …\n", g_scan_lang);
        wd_arm(30);
        rc = msc_scan(scanner, lp, g_scan_lang);
        wd_disarm();
    }
    std::fprintf(stderr, "[cinder-probe] scan: call returned %d  BinderLastError=%d\n",
                 rc, pst::core::Framework::GetBinderLastError());

    // Watch. The call is ASYNC — it returns as soon as the request is queued, and the work lands
    // via the callbacks (or, with no listener, only in the DB). So poll the store's signature as
    // well: that is the evidence that does not depend on the listener ABI being right.
    for (int i = 1; i <= g_scan_secs && !listener.finished; ++i) {
        sleep(1);
        if (i % 10 == 0 || i == 1) {
            char tag[32];
            std::snprintf(tag, sizeof tag, "t+%-4d", i);
            scan_db_stat(tag);
            std::fprintf(stderr, "[cinder-probe] scan: t+%ds ticks=%u progress_calls=%u\n",
                         i, g_pump_ticks, listener.progress_calls);
        }
    }
    if (listener.finished)
        std::fprintf(stderr, "[cinder-probe] scan: FINISHED with status %d\n", listener.last_status);
    else
        std::fprintf(stderr, "[cinder-probe] scan: watch window (%d s) elapsed without OnFinished — "
                     "compare the signatures above to see whether the DB moved anyway\n", g_scan_secs);

    scan_db_stat("after  ");
    // Always Cancel: leaving a scan running in a core service after the probe exits is exactly the
    // kind of orphaned state that makes the NEXT test lie.
    wd_arm(10);
    msc_cancel(scanner);
    wd_disarm();
    clog_("scan: Cancel() sent; done");
    msc_dtor(scanner);
    _exit(listener.finished && listener.last_status == 0 ? 0 : 1);
}

static int scan_probe() {
    install_diagnostics();
    clog_("scan: Framework::GetReference() …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] scan: got Framework=%p BinderLastError=%d\n",
                 (void*)&fw, pst::core::Framework::GetBinderLastError());
    clog_("scan: StartForApplication(finish_job, true) …");
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    std::fprintf(stderr, "[cinder-probe] scan: StartForApplication returned %d\n", sr);
    scan_job_entry();
    return 0; // unreachable: scan_job_entry() _exit()s with the real status
}


// Print what is mounted where, plus what the USB gadget is holding. Both halves matter: the card
// being absent from /proc/mounts is only half the story, because the reason it is absent is that
// lun1 has the raw block device. Reading both together is what makes the cause obvious.
static void storage_dump_mounts() {
    std::FILE* f = std::fopen("/proc/mounts", "r");
    if (f) {
        char line[512];
        bool any = false;
        while (std::fgets(line, sizeof line, f)) {
            if (std::strstr(line, "contents")) {
                std::fprintf(stderr, "[cinder-probe] storage: mount  %s", line);
                any = true;
            }
        }
        std::fclose(f);
        if (!any) clog_("storage: no /contents* mounts at all (unexpected)");
    }
    static const char* kLuns[] = {
        "/sys/devices/platform/mt_usb/musb-hdrc.0/gadget/lun0/file",
        "/sys/devices/platform/mt_usb/musb-hdrc.0/gadget/lun1/file",
    };
    for (unsigned i = 0; i < sizeof kLuns / sizeof kLuns[0]; ++i) {
        std::FILE* g = std::fopen(kLuns[i], "r");
        char v[256] = {0};
        if (g) { if (!std::fgets(v, sizeof v, g)) v[0] = 0; std::fclose(g); }
        std::fprintf(stderr, "[cinder-probe] storage: lun%u   = %s\n",
                     i, v[0] ? v : "(empty)\n");
    }
}


// --storage — read (and optionally change) the storage manager's auto-export setting, and mount
// the microSD on demand. This is the device-side test for storage_shim.cpp / storage_abi.hpp.
//
// WHY IT EXISTS. Connecting USB makes Sony unmount the card and hand it to the mass-storage
// gadget; a media scan in flight at that moment is discarded whole. Measured 2026-09-03: the card
// scan had reached 637 of 1130 tracks (checkpoint left in /db/MTPDB.dat.scanning2) and MTPDB.dat
// came back with zero external rows. Clearing AutoExportAsMsc stops the handover.
//
// Bare `--storage` is READ-ONLY and always safe. `on`/`off` change the setting; `mount` mounts
// External0 now. Unlike most probes here this one does not restore itself on exit — the whole
// point is to leave the setting changed — but do not assume the change outlives a reboot: it was
// measured back ON after one. cinder-home re-applies it at startup.
static int storage_probe(const char* verb) {
    // The client's replies arrive on the pump, so do not ask it anything until the pump is
    // demonstrably turning (start_probe_framework waits for it). Without this every call below
    // reads uninitialised stack and reports a confident wrong answer instead of failing.
    start_probe_framework();
    std::fprintf(stderr, "[cinder-probe] storage: pump ticks=%u\n", g_pump_ticks);

    wd_arm(10);
    int before = cinder_storage_get_auto_export();
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] storage: AutoExportAsMsc = %s\n",
                 before < 0 ? "UNAVAILABLE (service down, or the library did not resolve)"
                            : (before ? "1 (on — a USB cable takes the card away)"
                                      : "0 (off — the card stays mounted on USB)"));
    storage_dump_mounts();

    if (!verb) {
        clog_("storage: read-only. Re-run as --storage off to stop USB taking the card, "
              "--storage on to restore stock behaviour, or --storage mount to mount it now.");
        g_pump_run = false;
        std::fflush(nullptr);
        _exit(before < 0 ? 1 : 0);
    }

    int rc = -1;
    if (std::strcmp(verb, "mount") == 0) {
        wd_arm(20);
        rc = cinder_storage_mount(CINDER_STORAGE_EXTERNAL0);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] storage: Mount(External0) -> %d\n", rc);
        // The mount is asynchronous behind the API too: StorageMgr walks Checking -> Mounting ->
        // Mounted. Give it a moment before looking, or the mount table below is a snapshot of the
        // state we were trying to leave.
        sleep(3);
        storage_dump_mounts();
    } else if (std::strcmp(verb, "on") == 0 || std::strcmp(verb, "off") == 0) {
        int want = (std::strcmp(verb, "on") == 0);
        wd_arm(10);
        rc = cinder_storage_set_auto_export(want);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] storage: SetSettingAutoExportAsMsc(%d) -> %d\n",
                     want, rc);
        // Read it back through the same path. A setter that reports success and does not stick is
        // the failure this whole file exists to catch, and it costs one more round trip to rule out.
        wd_arm(10);
        int after = cinder_storage_get_auto_export();
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] storage: AutoExportAsMsc now = %d (wanted %d) %s\n",
                     after, want, after == want ? "OK" : "*** DID NOT STICK ***");
        if (after != want) rc = -1;
        clog_("storage: do NOT assume this survives a reboot — it was measured back ON after one. "
              "cinder-home re-applies it at startup, which is what makes it stick. Unplug and "
              "replug the cable to see the effect; the card should stay mounted, and hagodaemon "
              "should log 'ApiId: [Export] to storage: [External0] is disabled'.");
    } else {
        std::fprintf(stderr, "[cinder-probe] storage: unknown verb '%s' "
                             "(expected on | off | mount)\n", verb);
    }

    g_pump_run = false;
    std::fflush(nullptr);
    _exit(rc == 0 ? 0 : 1);
}


// --codec — is the DAC/amp asleep when nothing is playing? Read-only unless given a verb.
//
// Measured 2026-09-03 idle (screen off, BT off, nothing in the jack, no PCM open anywhere): the
// CXD3778GF was fully awake. `standby off`, blocks on, clocks running, charge pump up, S-Master SE
// selected — the headphone amplifier powered to drive an empty jack. Sony's driver implements
// standby properly (the chip drops off the I2C bus entirely) and the audio path clears it by itself
// when a PCM opens. Nothing ever puts it back, and the kernel early-suspend hook the driver also
// registers never fires on this system because nothing drives that chain.
//
// The register readback is the point of this probe: `standby` reporting "on" is a flag, whereas
// regmon failing to read DEVICE_ID is the chip actually being powered down. Verify by the second.
// Read one codec register through regmon. Selecting a register by writing `target` is a READ;
// this never writes `value` — see SECURITY.md, where writing a codec register from userspace is
// ruled out standing. `out` is left empty if the register could not be read, which for the standby
// probe is the SUCCESS case (the chip has left the I2C bus).
static void codec_read_reg(const char* reg, char* out, size_t n) {
    out[0] = 0;
    std::FILE* t = std::fopen("/proc/regmon/cxd3778gf/target", "w");
    if (t) { std::fputs(reg, t); std::fclose(t); }
    std::FILE* v = std::fopen("/proc/regmon/cxd3778gf/value", "r");
    if (v) { if (!std::fgets(out, (int)n, v)) out[0] = 0; std::fclose(v); }
    char* nl = std::strchr(out, '\n'); if (nl) *nl = 0;
}

static void codec_dump_regs(const char* tag) {
    static const struct { const char* reg; const char* name; } kRegs[] = {
        {"0x00", "DEVICE_ID"}, {"0x12", "BLK_ON0"},  {"0x14", "CLK_EN0"},
        {"0x15", "CLK_EN1"},   {"0x16", "CLK_EN2"},  {"0x30", "CODEC_EN"},
        {"0x51", "CPCTL1"},    {"0x63", "DAMP_REF"}, {"0x67", "HPOUT2_CTRL1"},
    };
    std::fprintf(stderr, "[cinder-probe] codec: %-9s ", tag);
    for (unsigned i = 0; i < sizeof kRegs / sizeof kRegs[0]; ++i) {
        char buf[64] = {0};
        codec_read_reg(kRegs[i].reg, buf, sizeof buf);
        std::fprintf(stderr, "%s=%s ", kRegs[i].name, buf[0] ? buf : "UNREADABLE");
    }
    std::fputc('\n', stderr);
}

// --gain — the S-Master high-gain output mode Sony ships disabled and never touches.
//
// The amplifier has a high-gain setting; the firmware selects `normal` on every code path, so the
// extra output has never been reachable on this model. It is what drives higher-impedance
// headphones to a usable level.
//
// THE CONTROL IS NOT THE OBVIOUS ONE. Sony's driver registers three similarly named controls and
// mis-wires one: in `cxd3778gf_snd_controls` @0xc0851ac4, both `headphone smaster gain mode`
// (numid 28) and `headphone smaster btl gain mode` (numid 30) resolve to the BTL handler. BTL is
// the balanced output, which this model does not have wired (`HPOUT3_*` reads all zeros). Only
// `headphone smaster se gain mode` reaches the 3.5 mm jack.
//
// THE INTERLOCK IS THE POINT OF THIS PROBE. Raising gain while headphones are on somebody's head
// makes the next sound louder than they set it, so this refuses to raise gain with anything in the
// jack. `force` overrides it, deliberately spelled out rather than a flag character.
static int gain_probe(const char* verb, bool force) {
    install_diagnostics();
    const int cur  = cinder_codec_get_gain_mode();
    const int lat  = cinder_codec_get_playback_latency();
    const int jack = cinder_codec_get_jack_se();
    std::fprintf(stderr, "[cinder-probe] gain: se gain mode = %s\n",
                 cur < 0 ? "UNAVAILABLE (no control device / no such control)"
                         : (cur ? "1 (HIGH)" : "0 (normal — Sony's shipped value)"));
    std::fprintf(stderr, "[cinder-probe] gain: playback latency = %s\n",
                 lat < 0 ? "UNAVAILABLE" : (lat ? "1 (low)" : "0 (normal)"));
    std::fprintf(stderr, "[cinder-probe] gain: jack status se = %s\n",
                 jack < 0 ? "UNAVAILABLE" : (jack ? "OCCUPIED (something is plugged in)" : "0 (empty)"));

    if (!verb) {
        clog_("gain: read-only. --gain high | normal sets the SE gain mode. Raising it makes every "
              "later playback louder at the same volume setting and it PERSISTS — with headphones "
              "in the jack this refuses unless you add 'force'.");
        return cur < 0 ? 1 : 0;
    }
    const bool want_high = std::strcmp(verb, "high") == 0;
    if (!want_high && std::strcmp(verb, "normal") != 0) {
        std::fprintf(stderr, "[cinder-probe] gain: unknown verb '%s' (expected high | normal)\n", verb);
        return 1;
    }
    // Only the raise is interlocked. Going back to `normal` is always allowed and always safe —
    // it can only make the output quieter, so blocking it would be the wrong way round.
    if (want_high && jack > 0 && !force) {
        clog_("gain: REFUSED — something is in the headphone jack. Raising gain now would make the "
              "next sound louder than whoever is wearing them set it. Unplug, or pass 'force' if "
              "you are certain nothing is on a head.");
        return 1;
    }
    const int rc = cinder_codec_set_gain_mode(want_high ? 1 : 0);
    std::fprintf(stderr, "[cinder-probe] gain: set_gain_mode(%d) -> %d\n", want_high ? 1 : 0, rc);
    const int now = cinder_codec_get_gain_mode();
    std::fprintf(stderr, "[cinder-probe] gain: se gain mode now = %d (wanted %d) %s\n",
                 now, want_high ? 1 : 0, now == (want_high ? 1 : 0) ? "OK" : "MISMATCH");
    if (want_high && now == 1)
        clog_("gain: HIGH GAIN IS NOW ACTIVE and stays that way until something sets it back. "
              "Turn the volume down before putting headphones on. '--gain normal' restores stock.");
    return now == (want_high ? 1 : 0) ? 0 : 1;
}

// --volcurve — measure the output volume table by reading the analogue attenuator at each step.
//
// The wired volume curve is a table the codec driver loads at boot (`ov_*.tbl` into
// /proc/icx_audio_cxd3778gf_data/ovt). Every volume step moves the CXD3778GF's analogue headphone
// attenuator directly — `0x49 PHV_L` / `0x4B PHV_R` — so reading PHV back across the range IS the
// curve, objectively, with nothing playing and nothing to listen to.
//
// WHAT IT IS FOR. Sony ships each model's volume table twice, plain and `_cew`, and picks between
// them from the NVP region flag. The `_cew` file is uniformly the quieter of the two. Which one
// this device actually boots with is NOT established — the proc node is write-only, so it cannot
// simply be read back. This is the instrument that settles it: sweep, apply the other table with
// `cinder-voltable`, sweep again, compare. It is also how the WM1A curve was shown to have no dead
// zones (analysis/RE_volume_pop.md).
//
// It WRITES the volume while it runs, and puts the original back. Nothing plays, so a bare jack is
// silent — but if headphones are connected and something else starts a stream mid-sweep it would
// be loud, so the sweep refuses on an occupied jack unless forced.
static int volcurve_probe(int step, bool force) {
    install_diagnostics();
    if (step < 1) step = 10;
    const int jack = cinder_codec_get_jack_se();
    const int saved = cinder_codec_get_master_volume();
    if (saved < 0) { clog_("volcurve: master volume control unavailable"); return 1; }
    if (jack > 0 && !force) {
        clog_("volcurve: REFUSED — something is in the headphone jack. This sweeps the volume to "
              "maximum. Unplug, or pass 'force' if you are certain nothing is on a head.");
        return 1;
    }
    // A codec in standby is off the I2C bus, and every PHV read comes back empty — the sweep used to
    // print a column of "?" and look like a broken table (device, 2026-09-14: cinder-home parks the
    // codec 30 s after boot). Wake it for the sweep, silently — no PCM is opened — and put it back.
    const bool was_asleep = cinder_codec_get_standby() == 1;
    if (was_asleep) {
        std::fprintf(stderr, "[cinder-probe] volcurve: codec in standby — waking it for the sweep "
                             "(set_standby(0) -> %d; it goes back to sleep at the end)\n",
                     cinder_codec_set_standby(0));
        sleep(2);
    }
    std::fprintf(stderr, "[cinder-probe] volcurve: saved master volume = %d (restored at the end)\n", saved);
    std::fprintf(stderr, "[cinder-probe] volcurve: %4s %6s %6s\n", "vol", "PHV_L", "PHV_R");

    int rc = 0;
    for (int v = 0; v <= 120; v += step) {
        if (cinder_codec_set_master_volume(v) != 0) { rc = 1; break; }
        // The driver writes PHV synchronously from the control put, but give the I2C write room
        // rather than racing it — a wrong number here would be read as a dead zone in the table.
        usleep(40000);
        char l[64] = {0}, r[64] = {0};
        codec_read_reg("0x49", l, sizeof l);
        codec_read_reg("0x4b", r, sizeof r);
        std::fprintf(stderr, "[cinder-probe] volcurve: %4d %6s %6s\n", v, l[0] ? l : "?", r[0] ? r : "?");
    }
    cinder_codec_set_master_volume(saved);
    const int back = cinder_codec_get_master_volume();
    std::fprintf(stderr, "[cinder-probe] volcurve: restored master volume = %d %s\n",
                 back, back == saved ? "OK" : "MISMATCH — SET IT YOURSELF");
    if (was_asleep)
        std::fprintf(stderr, "[cinder-probe] volcurve: codec back to standby (set_standby(1) -> %d)\n",
                     cinder_codec_set_standby(1));
    clog_("volcurve: a flat run of PHV across several steps is a DEAD ZONE (stock has two). "
          "Compare tables with: cinder-voltable eu|stock|wm1a, then sweep again.");
    return rc;
}

// --pm — what happened across the last suspend, read-only.
//
// Sony ships an instrumentation node at /sys/devices/platform/icx_pm_helper that MTK does not:
// it latches the SPM wake-source bitmask, the EINT status, and the timing of the last
// suspend/resume. That is exactly the post-mortem the 2026-09-04 early-suspend experiment did not
// have — it wedged the device, and the forced reboot destroyed the only counters being watched.
//
// Nothing here writes anything. `resume_count` is the number that matters: it was 0 on every read
// so far, i.e. this unit has never completed a suspend/resume, which makes any non-zero reading
// afterwards unambiguously the result of whatever test produced it.
static void pm_bit_names(unsigned v) {
    // R12 bit order, from the argument run of the kernel's own `[SPM] wake up by %s` printk.
    static const char* kSrc[] = {
        "CPU", "PCM_TIMER", "TWAM", "TS", "KP", "GPT", "EINT", "CONN_WDT", "CEC", "IRRX",
        "LOW_BAT", "CONN", "PCM_WDT", "USB_CD", "USB_PDN", "DBGSYS", "UART0", "AFE", "THERM",
        "CIRQ", "CM4", "SYSPWREQ", "ETHERNET", "CPU0_IRQ", "CPU1_IRQ", "CPU2_IRQ", "CPU3_IRQ",
    };
    const unsigned n = sizeof kSrc / sizeof kSrc[0];
    if (!v) { std::fprintf(stderr, "(none)"); return; }
    bool first = true;
    for (unsigned i = 0; i < n; ++i)
        if (v >> i & 1u) { std::fprintf(stderr, "%s%s", first ? "" : " ", kSrc[i]); first = false; }
    // A bit above the known run means the table is short for this SoC — say so rather than drop it.
    if (v >> n) std::fprintf(stderr, " +unknown(%#x)", v >> n);
}

static int pm_probe(void) {
    install_diagnostics();
    static const char* kPm = "/sys/devices/platform/icx_pm_helper";
    static const char* kNodes[] = {
        "resume_count", "suspend_ts", "resume_ts", "suspend_prepare_ts", "post_suspend_ts",
        "spm_r12", "spm_r13", "spm_raw_sta", "spm_isr", "spm_event_reg", "spm_debug_reg",
        "spm_timer_out", "spm_cpu_wake", "eint_sta", "resume_lock_ms", "resume_lock_cancel",
        "boot_powerkey", "boot_reboot", "boot_wdt", "boot_thermal", "boot_deadbat", "boot_reset",
        "boot_option",
    };
    char path[256], val[256];
    for (unsigned i = 0; i < sizeof kNodes / sizeof kNodes[0]; ++i) {
        std::snprintf(path, sizeof path, "%s/%s", kPm, kNodes[i]);
        slurp_(path, val, sizeof val);
        std::fprintf(stderr, "[cinder-probe] pm: %-20s = %s\n", kNodes[i], val);
    }

    // The wake source of the last suspend, decoded. Zero here means no suspend has happened —
    // it is NOT "woken by CPU".
    std::snprintf(path, sizeof path, "%s/spm_r12", kPm);
    slurp_(path, val, sizeof val);
    const unsigned r12 = (unsigned)std::strtoul(val, nullptr, 0);
    std::fprintf(stderr, "[cinder-probe] pm: spm_r12 decoded  = ");
    if (!r12) std::fprintf(stderr, "0x0 — no suspend has completed this boot");
    else pm_bit_names(r12);
    std::fputc('\n', stderr);

    // What the SoC is allowed to wake ON. KP (the keypad block) is not in the shipped mask; the
    // power key reaches SPM through the PMIC on EINT 150 instead, which lands under EINT.
    clog_("pm: shipped spm_sleep_wakesrc = 0x01204564 (TWAM GPT EINT CEC LOW_BAT USB_PDN SYSPWREQ "
          "CPU1_IRQ). KP and PCM_TIMER are NOT armed — read from the kernel image, see "
          "analysis/RE_kernel_power.md.");

    static const char* kSlp[] = { "slp_pwake_time", "slp_cpu_pdn", "slp_infra_pdn", "slp_mode" };
    for (unsigned i = 0; i < sizeof kSlp / sizeof kSlp[0]; ++i) {
        std::snprintf(path, sizeof path, "/sys/module/mt_sleep/parameters/%s", kSlp[i]);
        slurp_(path, val, sizeof val);
        // slp_mode is a four-character string the module exposes through an integer param, so it
        // prints as a meaningless nine-digit number (2002874989 = "warm"). Decode it, because a
        // number that looks like garbage invites someone to "fix" it.
        if (std::strcmp(kSlp[i], "slp_mode") == 0) {
            const unsigned long m = std::strtoul(val, nullptr, 10);
            // The characters sit MSB-first in the integer: 0x7761726d is 'w','a','r','m'. Reading
            // it LSB-first prints "mraw", which is how this was wrong the first time.
            char tag[5] = {0};
            for (int b = 0; b < 4; ++b) {
                const unsigned c = (unsigned)((m >> (24 - 8 * b)) & 0xffu);
                tag[b] = (c >= 32 && c < 127) ? (char)c : '.';
            }
            std::fprintf(stderr, "[cinder-probe] pm: %-20s = %s (\"%s\")\n", kSlp[i], val, tag);
            continue;
        }
        std::fprintf(stderr, "[cinder-probe] pm: %-20s = %s\n", kSlp[i], val);
    }
    clog_("pm: read-only. slp_pwake_time is the SPM periodic wake (seconds, -1 = derive from the "
          "next alarm). Nothing here suspends the device, and nothing should without the device in "
          "your hand — see analysis/RE_early_suspend.md.");
    return 0;
}

static int codec_probe(const char* verb) {
    install_diagnostics();
    const int st = cinder_codec_get_standby();
    std::fprintf(stderr, "[cinder-probe] codec: standby = %s\n",
                 st < 0 ? "UNAVAILABLE (no control device / no such control)"
                        : (st ? "1 (asleep)" : "0 (AWAKE — amp and clocks powered)"));
    codec_dump_regs("now");

    if (!verb) {
        clog_("codec: read-only. --codec sleep puts it in standby (safe: opening a PCM wakes it "
              "again by itself), --codec wake takes it out.");
        return st < 0 ? 1 : 0;
    }
    const bool want = std::strcmp(verb, "sleep") == 0;
    if (!want && std::strcmp(verb, "wake") != 0) {
        std::fprintf(stderr, "[cinder-probe] codec: unknown verb '%s' (expected sleep | wake)\n", verb);
        return 1;
    }
    const int rc = cinder_codec_set_standby(want ? 1 : 0);
    std::fprintf(stderr, "[cinder-probe] codec: set_standby(%d) -> %d\n", want ? 1 : 0, rc);
    sleep(2);
    codec_dump_regs(want ? "asleep" : "awake");
    // UNREADABLE across the row above is the success case for `sleep`: the codec has left the I2C
    // bus. A row of real values after asking it to sleep means the write did not take.
    return rc;
}

// --a2dp-listen NAME SECS (Phase 4, design (a)): stand in for Sony's transmitter on our own abstract
// socket. With /tmp/cinder_a2dp_target naming NAME, the mono shim sends SoundServiceFw's A2DP HAL
// here. Prints each handshake frame, then reads the PCM at real-time pace (as the transmitter's
// encoder would, so the player does not race through the song) and reports bytes and level once a
// second. The first 5 s go to /tmp/a2dp_capture.raw. Sends nothing back.
static int a2dp_listen(const char* name, int secs) {
    const size_t n = std::strlen(name);
    if (n == 0 || n > 100) { std::printf("a2dp-listen: bad name\n"); return 2; }
    sockaddr_un a{};
    a.sun_family = AF_UNIX;
    std::memcpy(a.sun_path + 1, name, n);
    const socklen_t alen = (socklen_t)(offsetof(sockaddr_un, sun_path) + 1 + n);
    const int ls = ::socket(AF_UNIX, SOCK_STREAM, 0);
    if (ls < 0 || ::bind(ls, (sockaddr*)&a, alen) != 0 || ::listen(ls, 1) != 0) {
        std::printf("a2dp-listen: bind @%s failed: %s\n", name, std::strerror(errno));
        return 2;
    }
    std::printf("a2dp-listen: @%s listening for %d s\n", name, secs);
    std::fflush(stdout);
    auto now_ms = []() { timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000; };
    const long long end = now_ms() + secs * 1000LL;
    pollfd pf{ls, POLLIN, 0};
    if (::poll(&pf, 1, secs * 1000) <= 0) { std::printf("a2dp-listen: nobody connected\n"); ::close(ls); return 1; }
    const int c = ::accept(ls, nullptr, nullptr);
    std::printf("a2dp-listen: connected (fd %d)\n", c);
    auto read_all = [&](void* b, size_t len) -> bool {
        size_t got = 0;
        while (got < len) {
            const ssize_t r = ::read(c, (char*)b + got, len - got);
            if (r <= 0) return false;
            got += (size_t)r;
        }
        return true;
    };
    unsigned rate = 0, chans = 0;
    for (int frames = 0; frames < 8 && !rate; ++frames) {   // handshake frames until the type-1 config
        uint32_t hdr[2];
        if (!read_all(hdr, sizeof hdr)) { std::printf("a2dp-listen: closed during the handshake\n"); return 1; }
        unsigned char pay[64] = {};
        if (hdr[1] > sizeof pay) { std::printf("a2dp-listen: frame type %u length %u — too long, stopping\n", hdr[0], hdr[1]); return 1; }
        if (hdr[1] && !read_all(pay, hdr[1])) return 1;
        std::printf("a2dp-listen: frame type %u, %u bytes:", hdr[0], hdr[1]);
        for (unsigned i = 0; i < hdr[1]; ++i) std::printf(" %02x", pay[i]);
        std::printf("\n");
        if (hdr[0] == 1 && hdr[1] == 28) {
            std::memcpy(&chans, pay + 4, 4);
            std::memcpy(&rate, pay + 24, 4);
            std::printf("a2dp-listen: PCM config: %u Hz, %u ch, flag %u\n", rate, chans, pay[20]);
        }
    }
    if (!rate || !chans || chans > 8) { std::printf("a2dp-listen: no usable config\n"); return 1; }
    const long long bps = (long long)rate * chans * 2;
    FILE* cap = std::fopen("/tmp/a2dp_capture.raw", "wb");
    long long total = 0, sec_bytes = 0;
    int peak = 0;
    double sumsq = 0;
    const long long t0 = now_ms();
    long long next_report = t0 + 1000;
    std::vector<int16_t> buf(4096);
    while (now_ms() < end) {
        // Real-time pace: never more than 100 ms ahead of the clock.
        const long long due = (now_ms() - t0) * bps / 1000 + bps / 10;
        if (total >= due) { usleep(5000); continue; }
        const ssize_t r = ::read(c, buf.data(), buf.size() * 2);
        if (r <= 0) { std::printf("a2dp-listen: the sound service closed the stream after %lld bytes\n", total); break; }
        if (cap && total < bps * 5) std::fwrite(buf.data(), 1, (size_t)r, cap);
        for (ssize_t i = 0; i < r / 2; ++i) {
            const int v = buf[(size_t)i];
            peak = std::max(peak, std::abs(v));
            sumsq += (double)v * v;
        }
        total += r;
        sec_bytes += r;
        if (now_ms() >= next_report) {
            const double rms = sec_bytes ? std::sqrt(sumsq / (sec_bytes / 2)) : 0;
            std::printf("a2dp-listen: %lld bytes/s, peak %d, rms %.0f\n", sec_bytes, peak, rms);
            std::fflush(stdout);
            sec_bytes = 0; peak = 0; sumsq = 0;
            next_report += 1000;
        }
    }
    if (cap) std::fclose(cap);
    std::printf("a2dp-listen: done, %lld bytes (%.1f s of audio)\n", total, (double)total / bps);
    ::close(c);
    ::close(ls);
    return 0;
}
