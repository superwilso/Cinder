// usb_dac.h — the USB gadget's other owners, FuncMode, and the render half of USB-DAC with its host wait.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── the USB gadget's OTHER owner ─────────────────────────────────────────────────────────────
// The gadget is written by TWO subsystems that do not know about each other, and Cinder was only
// driving one of them:
//
//   * init (/init.usbcfg.rc), on property:sys.sony.config={adb,uac,msc} — writes functions,
//     idVendor/idProduct (0B8B/0B8C/0B8D), AND f_mass_storage/lun/file, and is the ONLY thing that
//     runs unmount_msc1 (umount /contents) / mount_msc1 (mount_partition contents). This is the
//     half `cinder-msc` drives.
//   * UsbMgrServiceFw (UsbMgrImplWmport) — SetUsbFunction -> UpdateUsbFunction -> SetUac()/SetMsc(),
//     writing idVendor/idProduct (from DmpFeature, hence the 0ca0 that matches none of init's PIDs),
//     functions and MaxPower. It NEVER touches lun/file or the mount.
//
// Measured 2026-08-11 with `cinder-probe --usbmgr`, idle: the service reported GetUsbFunction=2
// (MSC) while sys.sony.config read `adb`, the gadget sat at mass_storage,adb 054c:0ca0, and
// lun/file was EMPTY. So the two owners were already disagreeing before anyone touched anything.
//
// Why that broke USB-DAC: setting the property alone leaves the service still believing MSC, and
// ANY of its own triggers — cable insert, Resume(), OnDeviceConnectedChanged — re-runs
// UpdateUsbFunction and rewrites the gadget back to mass storage. The PC then never enumerates a
// sound card, or enumerates one that disappears. Telling the service too is what makes the switch
// stick.
//
// dlopen, NOT a link: a DT_NEEDED on the Home app for a path this thin is the libNfcService
// boot-to-nothing rule. cinder-probe links it properly; here it is optional by construction.
enum { USBFN_UAC = 1, USBFN_MSC = 2 };   // read from the cmp #1/#2 switch in UpdateUsbFunction

static void* usbmgr_client() {
    static void* cli = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        void* h = dlopen("libUsbMgrServiceFw.so", RTLD_NOW);
        if (!h) { clog_("usb-fn: libUsbMgrServiceFw.so unavailable — property-only switch"); return nullptr; }
        typedef void* (*mk)(void);
        mk f = (mk)dlsym(h, "_ZN3pst8services28UsbMgrServiceFwClientFactory14CreateInstanceEv");
        if (!f) { clog_("usb-fn: UsbMgrServiceFwClientFactory symbol missing"); return nullptr; }
        try { cli = f(); } catch (...) { cli = nullptr; }
        clog_(cli ? "usb-fn: UsbMgrServiceFwClient ready" : "usb-fn: factory returned null");
    }
    return cli;
}

static bool usb_set_function(unsigned fn) {
    enum { VIDX_SetUsbFunction = 3, VIDX_GetUsbFunction = 4 };
    void* cli = usbmgr_client();
    if (!cli) return false;
    // ReqMsg_SetUsbFunction is { uint32 function } (SizeOfReqMsg = 4, WriteReqMsg does one Alloc(4)
    // and copies one word from offset 0). The GET reply is EIGHT bytes — { uint32 result; uint32
    // value } — so its answer lives at offset 4, not 0. That cost a wasted read: the first probe
    // run printed "function 0 (??)" because it trusted rsp[0].
    typedef void (*fnrr)(void*, const void*, void*);
    unsigned req[8], rsp[8];
    void** vt = *(void***)cli;
    std::memset(req, 0, sizeof req); std::memset(rsp, 0, sizeof rsp);
    try { ((fnrr)vt[VIDX_GetUsbFunction])(cli, req, rsp); }
    catch (...) { clog_("usb-fn: GetUsbFunction threw"); }
    const unsigned had = rsp[1];
    if (had == fn) return true;                    // already believes it; don't provoke a rewrite
    std::memset(req, 0, sizeof req); std::memset(rsp, 0, sizeof rsp);
    req[0] = fn;
    try { ((fnrr)vt[VIDX_SetUsbFunction])(cli, req, rsp); }
    catch (...) { clog_("usb-fn: SetUsbFunction threw"); return false; }
    char m[128];
    std::snprintf(m, sizeof m, "usb-fn: SetUsbFunction %u -> %u (%s) result=%u", had, fn,
                  fn == USBFN_UAC ? "UAC" : "MSC", rsp[0]);
    clog_(m);
    return true;
}

#ifdef CINDER_DEV
// Dev channel: tell Sony's USB manager that adb is wanted, so ITS cable and resume handling keeps
// it. Read 2026-10-26 from libUsbMgrServiceFw.so: on every cable event and resume
// (UsbResumeMonitor, Resume -> UpdateUsbConfig) the service rewrites the gadget itself, and
// SetMsc writes `mass_storage,adb` when the adb flag (`this[0x38]`) is set and bare
// `mass_storage` when not; UpdateUsbConfig then starts or stops adbd to match. Stock leaves the
// flag off, which is why adb died on every cable event and dev_adb_keepalive had to put it back.
// SetAdbEnabled is client vtable slot 10 (R_ARM_ABS32 relocations; GetAdbEnabled, slot 11, is the
// one cinder-probe has used since 08-11). The request is one bool (SizeOfReqMsg = 4, one Alloc(1)).
static void usb_adb_enable_dev() {
    enum { VIDX_SetAdbEnabled = 10, VIDX_GetAdbEnabled = 11 };
    void* cli = usbmgr_client();
    if (!cli) return;
    typedef void (*fnrr)(void*, const void*, void*);
    unsigned req[8], rsp[8];
    void** vt = *(void***)cli;
    std::memset(req, 0, sizeof req); std::memset(rsp, 0, sizeof rsp);
    req[0] = 1;
    try { ((fnrr)vt[VIDX_SetAdbEnabled])(cli, req, rsp); }
    catch (...) { clog_("usb-adb: SetAdbEnabled threw"); return; }
    const unsigned set_rc = rsp[0];
    std::memset(req, 0, sizeof req); std::memset(rsp, 0, sizeof rsp);
    try { ((fnrr)vt[VIDX_GetAdbEnabled])(cli, req, rsp); }
    catch (...) { clog_("usb-adb: GetAdbEnabled threw"); }
    char m[128];
    std::snprintf(m, sizeof m, "usb-adb: Sony's USB manager told adb is wanted (dev): set result=%u, "
                  "reads back %u", set_rc, rsp[1]);
    clog_(m);
}
#endif

// ── the THIRD owner, and the only complete one ───────────────────────────────────────────────
// Recovered 2026-08-11 by RE of libUsbDeviceConnectionService.so, after `--uacgate` measured the
// gate shut on device. `UsbDeviceConnectionServiceClient::SetDeviceType` (vtable slot 5) is what
// stock actually drives; UsbMgrServiceFw only records the mode. SetDeviceType does, in order:
//
//   SetDeviceTypeUac()  @0xaed5 : stop adbd -> read sys.usb.vid -> write functions=audio_func,adb
//                                 + idVendor/idProduct + enable -> start adbd -> start mount_msc1
//   SetDeviceTypeMsc(b) @0xac5d : start unmount_msc1 -> stop adbd -> read sys.usb.msc1 and write it
//                                 into f_mass_storage/lun/file -> functions=mass_storage,adb + ids
//                                 -> start adbd
//   SetDeviceTypeAdb()  @0xb0ed : stop adbd -> ids -> start adbd -> start mount_msc1
//
// Two whole bugs collapse into that listing:
//
//   * mass storage. `unmount_msc1` + writing sys.usb.msc1 (=/emmc@contents) into lun/file is the
//     MEDIUM, and NOTHING outside this service does it. UsbMgrServiceFw sets the descriptor only,
//     which is exactly the "drive with no disk" the probe kept reporting.
//   * USB-DAC silence. The gadget rewrite makes the kernel re-enumerate; the monitor thread turns
//     that uevent into NotifyUacConnectEvnet, which ConnMgrServiceFw publishes as device 7
//     (UacHost) enabled. And device 7 is the gate: UsbAudioPlayerCore::NotifyChangeConnectionStatus
//     (@0x16c44) opens UsbAudioStreamMonitor ONLY on status==1, and the stream monitor is the sole
//     owner of the netlink socket (AF_NETLINK proto 24, group 1) the kernel announces
//     ACTION/FORMAT/FREQ/BITWIDTH on. No connect event -> no socket -> kFormatNone forever, no
//     matter how often we call Start().
//
// Measured before this landed (`cinder-probe --uacgate`, gadget at mass_storage,adb): device 6
// (MscHost) enabled=1 connected=1, device 7 (UacHost) enabled=0 connected=0, and
// socket(AF_NETLINK, SOCK_DGRAM, 24) returned "Protocol not supported" — the proto only exists
// while the UAC function is loaded. Every link of the chain was dark.
//
// Note we do NOT need root for any of this: `start mount_msc1` runs inside the service.
enum { USBDT_ADB = 1, USBDT_MSC = 2, USBDT_UAC = 3 };   // from the cmp #1/#2/#3 dispatch @0xab98

static bool usb_set_device_type(unsigned t) {
    enum { VIDX_SetDeviceType = 5 };   // vtable recovered from R_ARM_ABS32 relocations, slot 5;
                                       // AddListener/RemoveListener are 10/11 — the last two, as
                                       // in every other pst service.
    static void* cli = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        void* h = dlopen("libUsbDeviceConnectionService.so", RTLD_NOW);
        if (!h) { clog_("usb-dt: libUsbDeviceConnectionService.so unavailable"); return false; }
        typedef void* (*mk)(void);
        mk f = (mk)dlsym(h, "_ZN3pst8services39UsbDeviceConnectionServiceClientFactory14CreateInstanceEv");
        if (!f) { clog_("usb-dt: UsbDeviceConnectionServiceClientFactory symbol missing"); return false; }
        try { cli = f(); } catch (...) { cli = nullptr; }
        clog_(cli ? "usb-dt: UsbDeviceConnectionServiceClient ready" : "usb-dt: factory returned null");
    }
    if (!cli) return false;
    // Not the Req/Rsp pattern: the proxy takes the enum BY CONST REFERENCE, i.e. a pointer to one
    // word, the same shape as BtTransmitter's setters.
    typedef int (*fnr)(void*, const unsigned*);
    void** vt = *(void***)cli;
    int rc = -1;
    try { rc = ((fnr)vt[VIDX_SetDeviceType])(cli, &t); }
    catch (...) { clog_("usb-dt: SetDeviceType threw"); return false; }
    char m[160];
    std::snprintf(m, sizeof m, "usb-dt: SetDeviceType(%u = %s) rc=%d%s", t,
                  t == USBDT_UAC ? "Uac" : t == USBDT_MSC ? "Msc" : "Adb", rc,
                  t == USBDT_MSC ? "  [unmounts /contents and attaches the medium]" : "");
    clog_(m);
    return true;
}

// ── FuncMode: the thing that actually gates USB-DAC ──────────────────────────────────────────
// Everything above drives the USB gadget, and the gadget turns out not to be what the audio
// service is watching. From libConnMgrServiceFw.so, ConnGlueUsbHost::CnvStatus (@0x19f24) — the
// function that decides what connmgr publishes for a device:
//
//     if (!connected)     out = { 2, 0 };
//     else if (dev != 7)  out = { 2, 1 };
//     else                out = { 2, (FuncMode == 1) };        // device 7 == UacHost
//
// and UsbAudioConnectionMonitor::Open (@0x1e1d0) does GetDeviceStatus(Device{7}, st) and believes
// it only when the word it reads is 1. So the gate on USB-DAC is FuncMode == 1 (UsbDac), and no
// amount of descriptor rewriting reaches it. Measured on device 2026-08-11 with the gadget healthy
// and adb up: FuncMode = 0 (MediaPlay), device 7 = 0/0. Never set, therefore never open.
//
// The enum is read off funcarch::GetName (@0x7e00, libFuncMgrServiceFw.so), which builds a
// std::map<FuncMode,const char*> inline with eight keys 0..7 over the contiguous .rodata run at
// 0xba69 — not guessed. GetCurrentFuncMode returns 9 of its own accord on binder failure, which is
// why "Invalid" is a fallback string rather than a key.
//
// EnterFuncMode is what stock runs when the user picks USB-DAC in Settings, and it is three calls
// under one mutex (FuncMgrServiceServiceImpl::EnterFuncMode @0x7fb4):
//     FireRequireExitFuncMode(current)                    listeners may veto
//     usbmgr::UsbMgrService::SetUsbFunction(...)          <- the only step we were doing
//     connmgr::ConnMgrService::SetDeviceHandleRules(...)  <- publishes device 7
//     pathmgr::PathMgrService::SetPath(...)               <- the audio routing path
// It early-outs when the requested mode already equals the current one, so calling it twice is
// harmless. That also means SetUsbFunction from apply_usb_dac below is now redundant — kept only
// because it is the proven-harmless half and costs one call.
enum { FM_MEDIAPLAY = 0, FM_USBDAC = 1, FM_A2DPSINK = 2, FM_INITIAL = 7 };

static bool usb_enter_func_mode(int mode) {
    typedef bool (*enterfn)(void*, const int*);
    static enterfn enter = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        // dlopen, not a DT_NEEDED: the libNfcService rule. A link-time dependency on a library this
        // build has never exercised is a boot risk for the Home app, and nothing here runs at boot.
        void* h = dlopen("libFuncMgrService.so", RTLD_NOW);
        if (!h) { clog_("func-mode: libFuncMgrService.so unavailable"); return false; }
        enter = (enterfn)dlsym(h,
            "_ZN3pst8services8funcarch7funcmgr14FuncMgrService13EnterFuncModeERKNS1_8FuncModeE");
        if (!enter) { clog_("func-mode: EnterFuncMode symbol missing"); return false; }
        clog_("func-mode: FuncMgrService ready");
    }
    if (!enter) return false;
    // Stateless wrapper, exactly like funcarch::connmgr::ConnMgrService: the ctor at 0x5d84 only
    // reads the stack guard, and every method re-fetches the client via
    // Framework::GetServiceClient("FuncMgrServiceFw"). A dummy `this` is legitimate.
    char self[64];
    bool ok = false;
    try { ok = enter(self, &mode); }
    catch (...) { clog_("func-mode: EnterFuncMode threw"); return false; }
    // The bool is NOT a result — measured 2026-08-11, it came back false for a switch and a restore
    // that both demonstrably worked (FuncMode, connmgr device 7, the gadget descriptor and
    // /proc/asound all moved). Logged for the record; nothing branches on it.
    char m[128];
    std::snprintf(m, sizeof m, "func-mode: EnterFuncMode(%d = %s) [returned %s — not meaningful]",
                  mode, mode == FM_USBDAC ? "UsbDac" : mode == FM_A2DPSINK ? "A2dpSink" : "MediaPlay",
                  ok ? "true" : "false");
    clog_(m);
    return true;
}

// run_guarded takes a bare function pointer (its jmp-buf guard cannot carry a closure), so each
// caller gets a thunk rather than a capturing lambda.
static void usb_fn_uac() { usb_set_function(USBFN_UAC); }
static void usb_fn_msc() { usb_set_function(USBFN_MSC); }
static void usb_dt_uac() { usb_set_device_type(USBDT_UAC); }
static void usb_dt_adb() { usb_set_device_type(USBDT_ADB); }
static void usb_fm_usbdac()    { usb_enter_func_mode(FM_USBDAC); }
static void usb_fm_mediaplay() { usb_enter_func_mode(FM_MEDIAPLAY); }

// ── the render half of USB-DAC ───────────────────────────────────────────────────────────────
// Flipping the gadget to `uac` only makes the PC ENUMERATE a sound card. It does not make sound
// come out of the 3.5 mm jack, because nothing has told Sony's player service to open the render
// path — which is why DAC mode was "recognised in audio, no output". That call is
// `UsbDeviceAudioPlayerServiceClient::Start` (vtable slot 4).
//
// Signature is not guesswork; the service side is exported in full:
//     UsbDeviceAudioPlayerService::Start(IUsbDeviceAudioPlayerService::stream_info_t&)
//     UsbDeviceAudioPlayerService::GetStatus(IUsbDeviceAudioPlayerService::stream_info_t&)
// The ref is NON-const, so stream_info_t is an OUT param. The client stub (0x235a4) unpacks the
// reply with six plain TransactionParam::Get calls and NO GetStr, so every field is a scalar and a
// zeroed buffer is safe to pass. That check is the whole ballgame on this platform: the same
// assumption applied to BtTransmitterServiceClient::GetConnectInformation crashed twice, because
// THAT struct does hold a std::string and the write landed at a garbage offset.
//
// cinder-home is an easel app, so the framework/looper is already running and these calls get
// their replies — no Pump() thread needed here (cf. reference: pst clients return uninitialised
// stack when nothing drives the looper).
extern "C" void* _ZN3pst8services40UsbDeviceAudioPlayerServiceClientFactory14CreateInstanceEv(void);

static void* g_uac_client = nullptr;

static void* uac_slot(void* obj, int idx) {
    void** vptr = *reinterpret_cast<void***>(obj);
    return vptr[idx];
}

// Build the client on demand. This exists because the first version created it ONLY inside
// uac_render(), while uac_listener_start() bailed on a null client — and the engage path called the
// listener first. So the listener registered nothing, silently, and the whole OnChangedFormat fix
// never ran: the device logged a clean UAC switch and a kFormatNone Start(), then nothing forever.
// Anything that needs the client asks for it here instead of assuming someone else built it.
static void* uac_client() {
    if (!g_uac_client) {
        try {
            g_uac_client =
                _ZN3pst8services40UsbDeviceAudioPlayerServiceClientFactory14CreateInstanceEv();
        } catch (...) { g_uac_client = nullptr; }
    }
    return g_uac_client;
}

// Has a real stream been opened since we entered DAC mode? Cleared on entry/exit. Once it is open,
// only a missing listener needs the backstop poll to keep the display current.
static bool g_uac_playing = false;

// Low latency: llusbdac says a computer is streaming through it. Sony's renderer is not in that path,
// so g_uac_playing stays false. Set by llusbdac_stats_tick, cleared when DAC mode ends.
static bool g_ll_streaming = false;

// Low latency: the module is in and DAC mode is on, streaming or not. Sony's service is not asked then:
// it has no stream to tell of.
static bool g_uac_low_latency = false;

// The host's current stream format word, as last seen by the RENDER THREAD's GetStatus poll.
// 0 = kFormatNone = the PC is not streaming.
//
// This is a published value rather than something the LDAC bridge reads for itself, and that is the
// point: every pst client here is asynchronous, replies land on the framework looper, and
// g_uac_client is built and driven by the render thread. Calling GetStatus on it from the bridge
// thread as well would mean two threads in one client's transaction state — the exact shape of bug
// that cost weeks on PlayerService. One reader, one writer, one word.
static volatile sig_atomic_t g_uac_host_fmt = 0;

// The other two words of the same stream_info_t, published on the same terms and for the same
// reader. `freq` matters: the bridge has to open the capture at the rate the HOST chose and put
// that same rate in the transmitter handshake, and until 2026-08-11 it hardcoded 44100 in both
// places. That happened to be right for the PC it was proven on, and would have played ~9% sharp on
// any of the many hosts that default to 48 kHz. Sony's own service reads these to configure its
// renderer, so they are the intended source; the bridge still prefers what ALSA reports about the
// live PCM when it can get it, because that is the hardware's own answer rather than a service's.
static volatile sig_atomic_t g_uac_host_freq = 0;
static volatile sig_atomic_t g_uac_host_bits = 0;

// Which output the USB-DAC session is currently rendering to: 1 = the LDAC bridge, 0 = the jack,
// -1 = not in DAC mode. Kept because the route can change WITHOUT the toggle being touched — the
// headphones can be switched off, run flat, or walk out of range in the middle of a session — and
// `apply_usb_dac` only ever ran on the toggle. Before this, turning the headphones off during
// USB-DAC left the bridge owning the capture with nowhere to send it and the jack silent until the
// user toggled the mode off and on again.
static int  g_uac_route = -1;
// A computer's sound is going out: through Sony's renderer, the low-latency module, or the bridge to
// Bluetooth, which is fed from the format word the poll publishes.
static bool usb_dac_audible() {
    return g_uac_playing || g_ll_streaming || (g_uac_route == 1 && g_uac_host_fmt != 0);
}
static bool g_uac_want_jack = false;   // route fell back to the jack; waiting for the bridge to let go

// Tell the USB-DAC page what the host sends, from a stream_info_t. Every read of one ends here: the
// poll below stops at the first live stream, so a stream the listener opens first (all 13 starts in
// the logs of an NW-ZX300, 2026-12-28 to 12-29) reached the jack with the page still waiting for it.
// Guarded on the freq word looking like Hz: if it turns out to be an enum we have not decoded, the
// page says it is waiting rather than printing "0.0 kHz". Channels are not in stream_info_t, so
// nothing is claimed about them.
static void uac_publish_format(const unsigned* si) {
    cinder_set_usb_dac_format(si[0] && si[1] >= 8000 && si[1] <= 384000 ? si[1] : 0, si[2], 0);
}

// Returns false if the client could not be built; caller logs. Never throws out.
static bool uac_render(bool start) {
    enum { VIDX_UacStart = 4, VIDX_UacStop = 5 };
    try {
        if (!uac_client()) return false;
        // Start takes an out-param; Stop takes NOTHING. Passing one to Stop was harmless under
        // AAPCS (the callee just ignores r1) but it was still a lie about the signature — the
        // recovered vtable reads `Stop()`, no arguments.
        typedef void (*fnp)(void*, void*);
        typedef void (*fn0)(void*);
        if (!start) {
            ((fn0)uac_slot(g_uac_client, VIDX_UacStop))(g_uac_client);
            clog_("usb-dac: Stop()");
            return true;
        }
        // Oversized + zeroed: the field COUNT is known (six reads), the struct's true size is not,
        // and over-allocating an out-param buffer is free while under-allocating smashes the stack.
        unsigned si[32];
        std::memset(si, 0, sizeof si);
        ((fnp)uac_slot(g_uac_client, VIDX_UacStart))(g_uac_client, si);
        // stream_info_t is THREE WORDS — { stream_type_t format; u32 freq; u32 bitwidth; } — and
        // there is NO action field. Read off the tail of
        // UsbAudioPlayerCore::GetStreamInfo(IUsbDeviceAudioPlayerService::stream_info_t&) @0x16ab0,
        // which is the function that fills the struct that goes over the wire:
        //
        //     str  r3, [r9, #0]      ; stream_type_t, looked up through an internal->IPC map
        //     ldr  r0, [r8, #72]  ->  str r0, [r9, #4]     ; freq
        //     ldrb r0, [r8, #76]  ->  str r0, [r9, #8]     ; bitwidth (a byte, widened)
        //
        // That also explains the listener signature OnChangedFormat(const u32&, const u32(&)[3]):
        // three words, not four. The earlier reading here had an invented leading `action` field, so
        // every label was shifted by one and the kFormatNone test was looking at the FREQUENCY. It
        // happened to behave (44100 is nonzero when playing, 0 when stopped) but it was wrong, and
        // the first real capture printed "format=44100 freq=32", which is what exposed it.
        //
        // Measured live 2026-08-11 with a PC streaming: { 1, 44100, 32 } — PCM, 44.1 kHz, 32-bit,
        // which is exactly the S32_LE/44100 the capture thread below already assumes.
        char m[192];
        std::snprintf(m, sizeof m, "usb-dac: Start() -> format=%u freq=%u bits=%u%s",
                      si[0], si[1], si[2],
                      si[0] == 0 ? "  <-- kFormatNone: the host is not streaming yet" : "");
        clog_(m);
        uac_publish_format(si);
        if (si[0] != 0) g_uac_playing = true;    // a real format: the render path is open
        return true;
    } catch (...) {
        clog_(start ? "usb-dac: Start() threw" : "usb-dac: Stop() threw");
        return false;
    }
}

// ── USB-DAC: Start() has to wait for the HOST, not for the user ─────────────────────────────────
// Why DAC mode was "recognised in audio, no output": Start(stream_info_t&) takes its parameter by
// NON-const reference — it is an OUT param. The service does not take the format from us; it learns
// it from a hotplug socket (UsbAudioStreamMonitor::UacInitHotplugSock / RecvUACEvent /
// ParseStreamInfo) and only then can UsbAudioPlayerCore::StartPlaying open the capture (OpenInhal)
// and the AudioTrack to the 3.5 mm chain (OpenExhal).
//
// Cinder called Start() exactly once, at the instant the user flipped the switch — before any PC
// was streaming. At that moment there is no valid stream_info, StartPlaying has nothing to open,
// and NOTHING EVER RETRIED. The switch reported success and the jack stayed silent.
//
// The service publishes precisely the event needed. Recovered from the dispatcher
// (UsbDeviceAudioPlayerServiceListenerProxy::OnChangedFormatBase): it loads the listener object,
// takes vptr[2], and calls it with r1 = one word and r2 = a three-word struct. So OnChangedFormat
// is LISTENER SLOT 2, and AddListener is client slot 6 — immediately after the last service method
// (5, Stop), the same placement BtCommon(30), BtTransmitter(39) and UsbMgr(12) all use.
//
// Same discipline as the BT volume listener: this runs on the framework looper, so it only sets a
// flag; the render loop is what calls Start().
static volatile sig_atomic_t g_uac_format_notify = 0;

struct CinderUacListener {
    virtual ~CinderUacListener() {}
    virtual void OnChangedFormat(const unsigned& a, const unsigned (&b)[3]) {
        // Read NOTHING beyond these four words — that is exactly what the dispatcher wrote.
        // `b` is the stream_info_t: { format, freq, bitwidth } (see uac_render). Deliberately not
        // trusted here — this only raises a flag and lets the Start()/GetStatus path do the read,
        // so there is exactly one decoder to get wrong.
        (void)a; (void)b;
        g_uac_format_notify = 1;
    }
};
// MUST be static: AddListener stores a RAW, unowned pointer (same rule as every other listener here).
static CinderUacListener g_uac_listener;
static bool g_uac_listener_on = false;

static void uac_listener_start() {
    enum { VIDX_UacAddListener = 6 };
    if (g_uac_listener_on) return;
    if (!uac_client()) { clog_("usb-dac: no client — cannot register OnChangedFormat"); return; }
    try {
        typedef int (*fnadd)(void*, void*, const std::string*);
        std::string key;                 // "" — a NotifyListeners FILTER KEY, not a label
        int rc = ((fnadd)uac_slot(g_uac_client, VIDX_UacAddListener))(
                     g_uac_client, (void*)&g_uac_listener, &key);
        g_uac_listener_on = (rc == 0);
        char m[128];
        std::snprintf(m, sizeof m, "usb-dac: OnChangedFormat listener rc=%d (%s)", rc,
                      rc == 0 ? "registered" : "FAILED — relying on the status poll");
        clog_(m);
    } catch (...) { clog_("usb-dac: AddListener threw"); }
}

// Render-thread only. The host started (or changed) its stream — NOW Start() can succeed.
static void uac_drain_format() {
    if (!g_uac_format_notify) return;
    g_uac_format_notify = 0;
    if (g_uac_low_latency || cinder_get_usb_dac() == 0) return;          // left DAC mode in the meantime
    if (cinder_get_bt_route()) return;              // the bridge owns the capture PCM, not us
    clog_("usb-dac: host changed the stream format — (re)opening the render path");
    uac_render(true);
}

// BACKSTOP: ask the service what the stream looks like, once a second while in DAC mode.
//
// The listener is the right mechanism, but it only fires on a CHANGE. Two cases it cannot cover:
// a host that was already streaming before the user toggled DAC mode (no change to report), and a
// registration that failed. Keep the backstop poll in those cases; after audio is open it updates
// the display only and never restarts the renderer.
//
// GetStatus (slot 3) is a pure read of the same stream_info_t Start() fills in, so this costs one
// IPC per second. For jack playback, stop after a real format is open only when the listener registered.
// The UAC gadget registers its own ALSA card while the gadget is in audio_func mode, at whatever
// index is free (4 on this unit, but that is not guaranteed — the ldac bridge scans for it too).
// Its capture substream tells us whether ANYONE has opened the host's PCM: "closed" means nobody,
// which is the kernel-side view of the same silence.
static void uac_capture_state(char* out, size_t n) {
    std::snprintf(out, n, "no UAC card");
    for (int c = 1; c <= 8; c++) {
        char p[64];
        std::snprintf(p, sizeof p, "/proc/asound/card%d/pcm0c/sub0/status", c);
        FILE* f = std::fopen(p, "r");
        if (!f) continue;
        char buf[96] = {0};
        if (std::fgets(buf, sizeof buf, f)) {
            size_t l = std::strlen(buf);
            while (l && (buf[l-1] == '\n' || buf[l-1] == '\r')) buf[--l] = 0;
            std::snprintf(out, n, "card%d %s", c, buf);
        }
        std::fclose(f);
        return;
    }
}

static void uac_poll_status() {
    enum { VIDX_UacGetStatus = 3 };
    static int ticks = 0;
    if (cinder_get_usb_dac() == 0) { ticks = 0; g_uac_host_fmt = 0; return; }
    // When the LDAC bridge owns the capture there is no local render path to open, but the bridge
    // still needs to know when the host starts and stops — so keep polling for it. For jack playback,
    // stop after a real format is open only when the listener registered successfully.
    const bool bridging = cinder_get_bt_route() != 0;
    if (!bridging && g_uac_playing && g_uac_listener_on) return;
    // THROTTLED, for the same reason as bt_poll_sound_status: GetStatus is a synchronous IPC round
    // trip on the render thread and the call site runs it every frame. With the LDAC bridge up, that
    // was TWO per-frame round trips on the thread that also paints.
    //
    // The rates are picked from what actually consumes the answer, not from taste:
    //   * bridging — ldac_wait_for_host() polls this word on a 200 ms sleep, so publishing faster
    //     than 200 ms cannot be noticed by anyone. Same figure, 1/12th the calls.
    //   * otherwise — 1 s, which also FIXES the heartbeat below. `ticks` was written as a count of
    //     seconds ("every 5 s for the first two minutes") but incremented once per frame, so at
    //     60 Hz it printed its 24 lines inside the first two SECONDS and then went silent for good —
    //     destroying the one diagnostic it exists to provide. At 1 Hz the comment becomes true.
    static long long last_ms = 0;
    const long every = bridging ? 200 : 1000;
    const long long now = now_ms();
    if (now - last_ms < every) return;
    last_ms = now;
    if (!uac_client()) return;
    unsigned si[32];
    std::memset(si, 0, sizeof si);
    try {
        typedef void (*fnp)(void*, void*);
        ((fnp)uac_slot(g_uac_client, VIDX_UacGetStatus))(g_uac_client, si);
    } catch (...) { return; }
    // si[0] is the format word — see the layout note in uac_render(). This used to test si[1], the
    // FREQUENCY, which only ever behaved because a live stream has a nonzero rate.
    g_uac_host_fmt  = (sig_atomic_t)si[0];          // publish for the bridge thread
    g_uac_host_freq = (sig_atomic_t)si[1];
    g_uac_host_bits = (sig_atomic_t)si[2];
    uac_publish_format(si);
    if (bridging) {
        // Say what the host actually picked, once per change. The bridge acts on this, so when a
        // session comes out at the wrong pitch the log has to already contain the reason.
        static unsigned last = 0;
        unsigned now = si[0] ? si[1] : 0;
        if (now != last) {
            last = now;
            char m[160];
            std::snprintf(m, sizeof m, "usb-dac: host stream format=%u freq=%u bits=%u",
                          si[0], si[1], si[2]);
            clog_(m);
        }
        ticks = 0;
        return;                                     // the bridge opens the PCM, not us
    }
    if (si[0] == 0) {
        // HEARTBEAT. Silence in the log is ambiguous — it reads the same whether the host never
        // streamed or the service never noticed, and that ambiguity has already cost two test
        // rounds. Print what is actually true, every 5 s for the first two minutes, so the log
        // distinguishes "nobody played anything" from "the PC is streaming and Sony's service is
        // not seeing it". Cheap, bounded, and it stops the moment a format appears.
        ticks++;
        if (ticks <= 120 && (ticks % 5) == 1) {
            char cap[96];
            uac_capture_state(cap, sizeof cap);
            char m[192];
            std::snprintf(m, sizeof m, "usb-dac: waiting for the host — t=%ds GetStatus format=0, "
                                       "capture=%s", ticks, cap);
            clog_(m);
        }
        return;                                     // kFormatNone — host still not streaming
    }
    if (g_uac_playing) return;                      // fallback poll is display-only after Start()
    char m[160];
    std::snprintf(m, sizeof m, "usb-dac: GetStatus sees a live stream (format=%u freq=%u bits=%u) "
                               "without a notify — opening the render path", si[0], si[1], si[2]);
    clog_(m);
    uac_render(true);
}

// Read the gadget's ACTUAL mode rather than trusting our own toggle.
//
// This exists because the two states genuinely diverge. `apply_usb_dac` only ever writes the
// gadget; nothing read it back, so anything that changed USB mode outside Cinder — a probe, a
// crash mid-toggle, a stock-side change — left Settings reporting the opposite of the hardware,
// with no way to correct it except toggling all the way through. Measured 2026-07-29: the gadget
// sat in `uac` while the UI read MASS STORAGE, and the only route back out was DAC-then-off.
// llusbdac (the `llusbdac` component): tell the USB-DAC screen whether the module is installed and
// whether it is in the kernel (only while low-latency DAC mode is on; release unloads it).
static void llusbdac_publish(bool started) {
    bool loaded = started;
    if (FILE* m = std::fopen("/proc/modules", "r")) {
        char line[256];
        while (!loaded && std::fgets(line, sizeof line, m)) loaded = std::strncmp(line, "llusbdac ", 9) == 0;
        std::fclose(m);
    }
    g_uac_low_latency = loaded && cinder_get_usb_dac();
    cinder_set_usb_dac_low_latency(
        ::access("/system/vendor/cinder/lib/modules/llusbdac.ko", R_OK) == 0 ? 1 : 0, loaded ? 1 : 0);
}

// Low latency: llusbdac's own numbers for the USB-DAC panel, once a second while DAC mode is on
// (cinder-llusbdac's /proc/llusbdac; absent until the module is in, which clears the panel).
static void llusbdac_stats_tick() {
    static long long next = 0;
    const long long now = now_ms();
    if (now < next) return;
    next = now + 1000;
    char line[256] = {0};
    if (FILE* f = std::fopen("/proc/llusbdac", "r")) {
        if (!std::fgets(line, sizeof line, f)) line[0] = 0;
        std::fclose(f);
    }
    g_ll_streaming = std::strstr(line, "state=streaming") != nullptr;
    cinder_set_usb_dac_ll_stats(line);
}

bool gadget_in_dac_mode() {
    FILE* f = ::popen("/system/bin/getprop sys.sony.config 2>/dev/null", "r");
    if (!f) return false;
    char buf[64] = {0};
    if (!std::fgets(buf, sizeof buf, f)) { ::pclose(f); return false; }
    ::pclose(f);
    return std::strncmp(buf, "uac", 3) == 0;
}
