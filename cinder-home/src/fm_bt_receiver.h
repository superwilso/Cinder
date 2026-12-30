// fm_bt_receiver.h — FM to Bluetooth, the BT receiver (Walkman as an A2DP sink), and Sony's own receiver.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// Bring the bridge up. Returns immediately — everything slow happens on the thread.
// ── FM → BLUETOOTH ──────────────────────────────────────────────────────────────────────────
// The same bridge as USB-DAC → LDAC, with a different source. Everything on the transmit side is
// reused: ldac_connect_socket (which does the type-1 handshake), and ldac_pump.
//
// WHY THIS IS POSSIBLE AT ALL. FM audio looked un-bridgeable at first because no ALSA device opens
// while the tuner plays — the Si4708 is analogue into the codec. But the codec can digitise it:
// `analog input device` has a `tuner` item and `hw:0,1` is a real capture PCM. So the chain is
//
//     Si4708 --analogue--> CXD3778GF ADC --> hw:0,1 --> LDAC/SBC encode --> BtTransmitterService
//
// and the aerial and the output are INDEPENDENT: the cable only has to be plugged in, not listened
// to. Cable in the jack for reception, audio to the headphones over Bluetooth.
//
// NEVER write PCM to that socket before the handshake — it reboots the device, measured twice.
// ldac_connect_socket is the only thing that may open it, which is why this reuses it rather than
// opening its own.
//
// The USB-DAC bridge and this one share `g_ldac_run`/`g_ldac_alive` deliberately: they are the same
// resource (one BT PCM socket, one bridge thread) and `g_ldac_alive` already refuses a second
// thread, so the two modes cannot fight over it.
static void* fmbt_thread(void*) {
    g_ldac_alive = 1;
    clog_("fm-bt: bridge thread up (source hw:0,1, the codec ADC)");

    // The ADC's own format. Fixed, unlike the UAC bridge — there is no host to negotiate with.
    const unsigned RATE = 44100, CHANS = 2;
    snd_pcm_t* pcm = nullptr;
    if (!alsa_load()) { clog_("fm-bt: libasound unavailable"); g_ldac_alive = 0; g_ldac_run = 0; return nullptr; }
    int rc = g_alsa.open(&pcm, "hw:0,1", /*CAPTURE*/1, 0);
    if (rc < 0) {
        char m[160];
        std::snprintf(m, sizeof m, "fm-bt: cannot open hw:0,1: rc=%d%s", rc,
                      rc == -EBUSY ? " (AudioInPlayerService still holds it — stop FM audio first)"
                                   : "");
        clog_(m);
        g_ldac_alive = 0; g_ldac_run = 0;
        return nullptr;
    }
    rc = g_alsa.set_params(pcm, /*S16_LE*/2, /*RW_INTERLEAVED*/3, CHANS, RATE, 1, 200000);
    if (rc < 0) {
        char m[128];
        std::snprintf(m, sizeof m, "fm-bt: set_params failed: rc=%d", rc);
        clog_(m);
        g_alsa.close(pcm);
        g_ldac_alive = 0; g_ldac_run = 0;
        return nullptr;
    }
    g_alsa.start(pcm);   // this capture does not start on its own

    int fd = ldac_connect_socket(RATE, CHANS);
    if (fd < 0) {
        clog_("fm-bt: no transmitter socket — is a device connected?");
        g_alsa.close(pcm);
        g_ldac_alive = 0; g_ldac_run = 0;
        return nullptr;
    }
    unsigned long long frames = 0;
    g_fmrec_bt_tap = 1;
    ldac_end why = ldac_pump(fd, pcm, RATE, &frames, true);
    g_fmrec_bt_tap = 0;
    fmrec_stop(&g_fmrec_bt, "the radio stopped");
    char m[192];
    std::snprintf(m, sizeof m, "fm-bt: pump ended (%d) after %llu frames", (int)why, frames);
    clog_(m);
    ::close(fd);
    g_alsa.close(pcm);
    g_ldac_alive = 0;
    g_ldac_run = 0;
    return nullptr;
}

// Start the radio-to-Bluetooth bridge. The tuner must already be running; the FM AUDIO path
// (AudioInPlayerService) must NOT be, because it owns hw:0,1 and this needs it.
static void fmbt_start() {
    ambient_yield_for_music();   // a soundscape playing on its own over Bluetooth holds the socket
    if (g_ldac_alive) { clog_("fm-bt: a bridge is already running"); return; }
    // Alive from here, not from the thread's first line: fm_btout_fn asks as soon as this returns,
    // and read "failed to start" from a bridge that was starting.
    g_ldac_run = g_ldac_alive = 1;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    if (pthread_create(&th, &at, fmbt_thread, nullptr) != 0) {
        g_ldac_run = g_ldac_alive = 0;
        clog_("fm-bt: pthread_create FAILED");
    }
    pthread_attr_destroy(&at);
}

static void ldac_start() {
    // Disabled between 2026-08-11 and the same evening, on the belief that this socket was a control
    // channel that could never carry audio. Half of that was right: it *starts* as one, and PCM
    // written before the handshake reboots the device. The other half was wrong — a type-1 frame
    // hands the connection to the ExHal as its PCM reader. See ldac_handshake() for the recovered
    // code path and the on-device measurement. The rule that survives is: never write a sample to
    // this fd that ldac_handshake() has not first cleared.
    ambient_yield_for_music();   // a soundscape playing on its own over Bluetooth holds the socket
    if (g_ldac_alive) { clog_("ldac: already running"); return; }
    // Resolve libasound BEFORE touching the control plane. If the capture side can't work there is no
    // point declaring a source to the transmitter and then having to walk it back.
    if (!alsa_load()) return;
    // Control plane on THIS thread: it is the one with the live framework, and it is three quick IPC
    // calls. The codec choice comes from Settings via apply_bt_codec, which also runs SetLdac — this
    // adds only the source declaration, which is what makes the service open its socket.
    apply_bt_codec();
    try {
        bt_set_source(true);
        clog_("ldac: SetCurrentSource(true)");
    } catch (...) { clog_("ldac: SetCurrentSource threw"); return; }

    g_ldac_run = g_ldac_alive = 1;
    pthread_t th;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);   // fire and forget; it self-reaps
    pthread_attr_setstacksize(&at, 256 * 1024);
    if (pthread_create(&th, &at, ldac_thread, nullptr) != 0) {
        g_ldac_run = g_ldac_alive = 0;
        clog_("ldac: pthread_create FAILED");
    }
    pthread_attr_destroy(&at);
}

// Ask the bridge to stop. Deliberately does NOT join: this runs on the render thread under a
// watchdog, and the thread can be parked in a blocking ALSA read. Clearing the flag makes it unwind
// on its own within one buffer period (~12 ms), and g_ldac_alive keeps a restart from racing it.
static void ldac_stop() {
    if (!g_ldac_alive) return;
    g_ldac_run = 0;
    clog_("ldac: stop requested");
    try {
        bt_set_source(false);
    } catch (...) { clog_("ldac: SetCurrentSource(false) threw"); }
}

void apply_usb_dac() {
    bool on = cinder_get_usb_dac() != 0;
    const bool low_latency = on && cinder_get_usb_dac_low_latency() != 0;

    // RELEASE THE RENDERER BEFORE ASKING FOR THE DAC.
    //
    // This is why DAC mode produced a sound card on the PC and silence at the jack, while local
    // playback carried on regardless. `RendererDmpMaster` keeps a mode field at +0x118 —
    // IsUsbDacMode() is `field == 1`, IsA2dpSnkMode() is `field == 2` — and it only enters DAC mode
    // when a UAC track takes the renderer. It cannot, because our own playback still holds
    // SoundService's single "Music" track; libSoundServiceFw's own log line is "Cannot create
    // multiple tracks that have same type". So Start() was accepted and returned an all-zero
    // stream_info: no stream was ever established.
    //
    // Pause is NOT enough (same lesson as USB-MSC, one layer down): a paused PlayerService still
    // owns the track. Stop + drop the pinned sequence, then ClosePlayer, which is documented to
    // release "SoundService's single Music track" — that is the thing standing in the way.
    //
    // Called directly: this already runs under carry_out's guard, which covers it.
    if (on) {
        set_transport(false);
        cinder_audio_release_sequence();
        int cp = cinder_audio_close_player();
        char cm[96];
        std::snprintf(cm, sizeof cm, "usb-dac: released Music track for the DAC (ClosePlayer rc=%d)",
                      cp);
        clog_(cm);
    }

    // TELL THE OTHER OWNER FIRST. The gadget has two independent writers — init (via the property,
    // which is what cinder-msc drives) and UsbMgrServiceFw — and ORDER DECIDES WHO WINS, because
    // each one rewrites `functions` wholesale.
    //
    // The service goes first on purpose. It ends up believing the right function, so its own later
    // triggers (cable insert, Resume, OnDeviceConnectedChanged) compare equal and change nothing —
    // which is the revert that made a UAC switch look like it worked and then silently undo itself.
    // Meanwhile init's write lands LAST, so the live descriptor is init's `audio_func,adb` rather
    // than the service's audio-only string, and the adb interface survives DAC mode.
    //
    // Doing it the other way round (property first, service second) leaves the service's string
    // live and takes adb down with it — correct for the radio, useless for anyone debugging.
    // FUNCMODE FIRST, AND BEFORE THE PROPERTY WRITE. EnterFuncMode is the supported entry point and
    // a superset of the line below — it calls SetUsbFunction itself, then SetDeviceHandleRules
    // (which is what publishes connmgr device 7) and SetPath (the audio route). It has to run
    // before init's property write for the same reason SetUsbFunction does: its inner
    // SetUsbFunction installs the service's audio-only descriptor string, and letting init's
    // `audio_func,adb` land afterwards is what keeps adb alive through DAC mode.
    //
    // PROVEN ON HARDWARE 2026-08-11 (`cinder-probe --funcmode 1 120 45`), which is why this is no
    // longer behind a marker file. One run, every link of the chain moved together:
    //
    //     FuncMode          0 MediaPlay        -> 1 UsbDac
    //     connmgr device 7  enabled=0 conn=0   -> enabled=1 connected=1
    //     gadget            mass_storage,adb   -> audio_func, idProduct 0ca0 -> 0b8c
    //     netlink proto 24  ENOPROTOOPT        -> bound
    //     /proc/asound      card0 only         -> card4 pcm0c present  (hw:4,0)
    //
    // held stable across a 45 s window, and EnterFuncMode(MediaPlay) put all five back. `hw:4,0` is
    // the device UsbAudioPlayerInhal hardcodes and it does not exist in any other mode.
    //
    // The run recorded zero netlink FORMAT events, which is the environment and not the chain: the
    // player was attached to WSL through usbipd, so Windows never enumerated it as a sound card and
    // nothing was ever streaming. A real host is needed to close that last link.
    //
    // IGNORE THE RETURN VALUE. EnterFuncMode returned false for BOTH the switch and the restore on
    // the run where all five readings above confirm it worked — the same trap as SetDeviceType's
    // rc. usb_enter_func_mode logs it, and nothing branches on it.
    run_guarded("usb-dac: EnterFuncMode", 20, on ? usb_fm_usbdac : usb_fm_mediaplay);

    run_guarded("usb-dac: SetUsbFunction", 6, on ? usb_fn_uac : usb_fn_msc);

    int rc = std::system(on ? "/system/vendor/cinder/bin/cinder-msc dac-on"
                            : "/system/vendor/cinder/bin/cinder-msc dac-off");
    char m[128];
    std::snprintf(m, sizeof m, "usb-dac: %s -> cinder-msc dac-%s rc=%d%s",
                  on ? "engage" : "release", on ? "on" : "off", rc,
                  rc == 0 ? "" : "  (FAILED — is the helper setuid root?)");
    clog_(m);

    // Low latency leaves with the mode: unloading llusbdac puts Sony's own USB audio function back
    // (cinder-msc llusbdac-off), so the next engage can be the standard path, Bluetooth included,
    // without a restart. A no-op when it is not loaded.
    if (!on && ::access("/system/vendor/cinder/lib/modules/llusbdac.ko", R_OK) == 0) {
        int lr = std::system("/system/vendor/cinder/bin/cinder-msc llusbdac-off");
        char lm[96];
        std::snprintf(lm, sizeof lm, "usb-dac: low latency off — cinder-msc llusbdac-off rc=%d", lr);
        clog_(lm);
        llusbdac_publish();
    }

    // AND THE OWNER THAT ACTUALLY COMPLETES IT, LAST. The two writers above only move descriptor
    // bytes. This one re-enumerates the gadget in a way UsbDeviceConnectionMonitor is watching, so
    // it fires NotifyUacConnectEvnet, which is the event half of what device 7 needs.
    //
    // CORRECTION (2026-08-11): the event half was never the whole story, which is why this call did
    // nothing when it was first tried. ConnGlueUsbHost::CnvStatus ANDs the connect event with
    // FuncMode == 1 before device 7 reports connected — see usb_enter_func_mode above. A connect
    // event delivered while FuncMode is still MediaPlay is discarded, so SetDeviceType alone can
    // never open the audio path no matter how cleanly the gadget re-enumerates.
    //
    // Off goes to Adb, not Msc: Msc unmounts /contents, which would take the music library out from
    // under the player. Mass storage is a separate, explicit user action (see usb_set_device_type).
    // OPT-IN ONLY, AND DELIBERATELY OFF BY DEFAULT (2026-08-11).
    //
    // SetDeviceType is the right call on paper — it is the only owner that does the whole job — but
    // the first on-device run of it did two things at once: the gadget did NOT change (functions
    // stayed mass_storage,adb through a 30 s window of 5 s samples, device 7 stayed disabled, and
    // netlink proto 24 never appeared), and a couple of minutes later the DEVICE REBOOTED. The
    // reboot recovered onto Cinder by itself, but a Home-app toggle that can reboot the player is
    // strictly worse than one that does nothing, so this stays behind a marker file until the
    // no-op-plus-reboot is understood. Use `cinder-probe --usbdt` for that; it is opt-in there too.
    //
    //     adb shell 'touch /contents/cinder-usbdt.on'     # to try it
    if (::access("/contents/cinder-usbdt.on", F_OK) == 0)
        run_guarded("usb-dac: SetDeviceType", 8, on ? usb_dt_uac : usb_dt_adb);

    // AND CHECK THE GADGET IS STILL ON THE BUS. Every writer does `enable 0 -> ids -> functions ->
    // enable 1`, so one that dies or blocks in the middle leaves enable=0 — no adb, no MSC, no UAC,
    // nothing visible to the host at all. That happened on 2026-08-11 and cost a power-cycle. The
    // rescue is a no-op when enable is already 1, and it deliberately goes through init's property
    // rather than the service that just wedged.
    (void)std::system("/system/vendor/cinder/bin/cinder-msc usb-rescue");
    // WHERE THE DAC AUDIO GOES. Only ever decided when the gadget actually came up — arming any of
    // this for a UAC mode that never engaged is how the last round of this looked like it worked.
    //
    // Two destinations, and they are mutually exclusive because a capture PCM substream is exclusive:
    // either Sony's UsbDeviceAudioPlayerService owns the gadget's capture and renders it to the
    // 3.5 mm codec, or OUR bridge owns it and re-encodes to LDAC. Running both means one of them gets
    // -EBUSY. So the route is chosen by where the audio should be heard: headphones connected ->
    // LDAC, otherwise the jack.

    if (rc == 0) {
        if (on && low_latency) {
            // LOW LATENCY: llusbdac takes the gadget's audio function and plays to the jack itself,
            // so neither Sony's renderer nor the LDAC bridge is started — the host's stream never
            // reaches hw:4,0 once the module is in.
            int lr = std::system("/system/vendor/cinder/bin/cinder-msc llusbdac");
            char lm[96];
            std::snprintf(lm, sizeof lm, "usb-dac: low latency — cinder-msc llusbdac rc=%d", lr);
            clog_(lm);
            g_uac_playing = false;
            g_uac_route = -1;
            llusbdac_publish(lr == 0);
        } else if (on) {
            if (cinder_get_bt_route()) {
                // Headphones connected: bridge the capture to them. The bridge owns the capture PCM
                // for the whole session, so Sony's own renderer must NOT be started as well — two
                // readers on one gadget capture is the -EBUSY case, and it is the bridge that loses.
                clog_("usb-dac: headphones connected — bridging the capture to LDAC");
                g_uac_playing = false;
                g_uac_route = 1;
                uac_listener_start();
                ldac_start();
            } else {
                // Subscribe FIRST, then try once. The single Start() here only succeeds if a host
                // is already streaming; the listener is what covers the normal case, where the PC
                // starts playing seconds or minutes later. Before this, that case never opened.
                //
                // uac_listener_start() builds the client itself — it used to bail on a null one,
                // and since it runs BEFORE the first uac_render() that meant it registered nothing
                // at all, silently. The log said "SetUsbFunction ok, Start() kFormatNone" and then
                // went quiet forever, which read like a service problem and was ours.
                g_uac_playing = false;
                g_uac_route = 0;
                uac_listener_start();
                if (!uac_render(true)) {
                    clog_("usb-dac: gadget is up but Start() failed — expect silence at the jack");
                }
            }
        } else {
            ldac_stop();
            uac_render(false);
            g_uac_route = -1;
            g_uac_want_jack = false;
        }
    } else if (!on) {
        ldac_stop();
    }

    // Leaving DAC mode: reclaim the player we closed on the way in. Without this the device is
    // silent AFTER a DAC session too — we released the Music track and nothing ever took it back,
    // which would turn one broken feature into two. Playback itself resumes on the next
    // play_tracks; this only re-establishes the controller + listener.
    if (!on) {
        // The host's stream is over, however the switch back went. Left set, this counted as sound
        // playing for the rest of the boot (audible_now): no codec standby, no early suspend, no
        // idle power-off.
        g_uac_playing = g_ll_streaming = g_uac_low_latency = false;
        int ri = cinder_audio_init("cinder");
        cinder_resume_rearm();   // ▶ hands the Up Next list back to the re-opened player
        char rm[96];
        std::snprintf(rm, sizeof rm, "usb-dac: reclaimed the player after DAC (init rc=%d)%s",
                      ri, ri == 0 ? "" : "  (local playback may need a restart)");
        clog_(rm);
    }
}

// ── BT RECEIVER (the Walkman as an A2DP sink) ────────────────────────────────────────────────
// Sony's own sequence, read out of HgrmMediaPlayerApp 2026-09-29 (BtReceiverState*, BtPlayerModel:
// "EnterFuncMode(%d) return value", "RequestStartConnectWait failed!!", "StartSound failed!!",
// OnNotifySetDiscoverableMode) and proven step by step with `cinder-probe --btrx 180 fm`:
//
//   1. release the Music track — RendererDmpMaster only enters A2dpSnk mode (+0x118 == 2) when the
//      sink's track can take the renderer, the same single-track rule as USB-DAC (apply_usb_dac);
//   2. EnterFuncMode(2 = A2dpSink) — read back 2 on the device;
//   3. BtPlayerService::RequestStartConnectWait (rc 0) and BtCommon SetDiscoverableMode(true) —
//      a Windows PC then found the Walkman and reached the numeric-comparison code;
//   4. the code is answered by the existing prompt (apply_bt_prompt_reply); the Receiver page
//      draws it, which Devices-only drawing never let anyone see;
//   5. StartSound whenever the sink link or play state moves (Sony: "StartSound by
//      VirtualPauseOff").
//
// Leaving undoes it in reverse and re-opens the music player as the USB-DAC exit does.
//
// NO LISTENER. The probe registers one; this does not. Everything the page shows is polled once a
// second, so there is no callback slot to get wrong — and a listener that stops answering is what
// libpstcore's hang checker reboots the player for (reference: the 2026-09-29 --btrx reboot).
//
// Indices are FROM THE VPTR. The first table in analysis/G_bt_nfc/RE_findings.md counted from the
// vtable symbol and was 2 high everywhere; the probe crashed on it.
enum { RXS_GetAvSnkConnectionStatus = 3, RXS_GetConnectInformation = 5,
       RXS_RequestDisconnection = 9, RXS_RequestStartConnectWait = 11,
       RXS_RequestStopConnectWait = 12, RXS_StartSound = 13, RXS_StopSound = 14,
       RXS_SetAAC = 20, RXS_SetLDAC = 21,
       RXS_GetPlayStatus = 17, RXS_GetTrackCodec = 24, RXS_GetTrackFreq = 25,
       RXS_GetBitrate = 28 };
enum { RX_VIDX_SetDiscoverableMode = 6 };   // BtCommonServiceClient

static int g_rx_snk0 = -1, g_rx_last_snk = -1, g_rx_last_play = -2;
static int g_rx_phase = 0;
// Between modes: the player's thread has the slow calls, rx_move_done() still owes the rest.
enum RxMove { RX_SETTLED, RX_ENTERING, RX_LEAVING };
static RxMove g_rx_move = RX_SETTLED;
static unsigned g_rx_codec = 0, g_rx_freq = 0, g_rx_rate = 0;
static std::string g_rx_peer;
static bool g_rx_reopen_wait = false;
static bool g_rx_offer_aac = true, g_rx_offer_ldac = true;

// dlopen, not DT_NEEDED: the libNfcService rule — a library the Home app has never exercised must
// not be able to stop it from starting.
static void* rx_client() {
    static void* c = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        void* h = dlopen("libBtPlayerService.so", RTLD_NOW);
        if (!h) { clog_("rx: libBtPlayerService.so unavailable"); return nullptr; }
        typedef void* (*factory_fn)();
        factory_fn f = (factory_fn)dlsym(h, "_ZN3pst8services28BtPlayerServiceClientFactory14CreateInstanceEv");
        if (!f) { clog_("rx: BtPlayerServiceClientFactory missing"); return nullptr; }
        c = f();
        clog_(c ? "rx: BtPlayerService client ready" : "rx: BtPlayerService factory returned NULL");
    }
    return c;
}

static int rx_call0(int slot) {
    void* c = rx_client();
    if (!c) return -1;
    typedef int (*fn0)(void*);
    return ((fn0)bt_slot(c, slot))(c);
}

static void rx_discoverable(bool on) {
    void* c = bt_common();
    if (!c) return;
    typedef void (*fnb)(void*, const bool*);
    ((fnb)bt_slot(c, RX_VIDX_SetDiscoverableMode))(c, &on);
}

static void rx_release_player() {
    set_transport(false);
    bt_connect_wait(false);   // the transmitter side stops listening for headphones
    // …and stops PAGING them. The reconnect ladder stands aside once g_rx_active is set, but a
    // page it already put on the air runs to its 42 s timeout regardless. The HCI snoop of
    // 2026-09-30 caught an entry made during one (Create Connection to the headphones in flight):
    // the EIR never gained AudioSink, scan enable stayed 0x01 (discoverable, NOT connectable),
    // RequestStartConnectWait returned 0 and the sink sat at 1. That is the likeliest reason an
    // iPhone called the Walkman "not supported" — it found no sink to connect to. A clean entry
    // advertised AudioSink with scan 0x03. Zero-arg, slot 9 — between the device-proven 8
    // (RequestDisconnection) and 10 (RequestStartConnectWait); rc is logged, not trusted.
    if (g_bt_xmit) {
        enum { VIDX_RequestCancelConnection = 9 };
        typedef int (*fn0)(void*);
        int cc = ((fn0)bt_slot(g_bt_xmit, VIDX_RequestCancelConnection))(g_bt_xmit);
        char c[80];
        std::snprintf(c, sizeof c, "rx: RequestCancelConnection rc=%d (any headphone page)", cc);
        clog_(c);
    }
    worker::via(worker::kCall, [] {
        cinder_audio_release_sequence();
        int cp = cinder_audio_close_player();
        char m[96];
        std::snprintf(m, sizeof m, "rx: released the Music track (ClosePlayer rc=%d)", cp);
        clog_(m);
        return 0;
    });
}

static void rx_open_ipc() {
    int wait = rx_call0(RXS_RequestStartConnectWait);
    rx_discoverable(true);
    g_rx_snk0 = rx_call0(RXS_GetAvSnkConnectionStatus);
    g_rx_last_snk = g_rx_snk0;
    g_rx_last_play = -2;
    char m[128];
    std::snprintf(m, sizeof m, "rx: RequestStartConnectWait rc=%d, discoverable on, sink status %d "
                  "(the waiting value)", wait, g_rx_snk0);
    clog_(m);
}

struct RxCodecPolicy { bool aac; bool ldac; };

// Receive preferences are deliberately separate from apply_bt_codec's transmitter enum. SBC is
// the service's baseline and stays available as negotiation fallback in every mode.
static RxCodecPolicy rx_codec_policy() {
    switch (cinder_get_rx_codec_pref()) {
        case 1: return RxCodecPolicy{false, true};  // prefer LDAC
        case 2: return RxCodecPolicy{true, false};  // prefer AAC
        case 3: return RxCodecPolicy{false, false};  // prefer SBC
        default: return RxCodecPolicy{true, true};  // Auto and invalid values
    }
}

// These are the RECEIVER's capability switches, independent of apply_bt_codec's transmitter
// preference. Their const-bool-reference ABI and vptr slots are in libBtPlayerService.so's
// exported symbols and vtable relocations (SetAAC 20, SetLDAC 21). Offer both before a phone
// negotiates; SBC remains the baseline and the live GetTrackCodec, not this request, names what won.
// Do not copy the transmitter's bitrate indices into SetLDACBufferControl: its enum is different.
static void rx_enable_codec(int slot, const char* name, bool enabled) {
    void* c = rx_client();
    if (!c) {
        char m[96];
        std::snprintf(m, sizeof m, "rx: %s unavailable (no receiver service)", name);
        clog_(m);
        return;
    }
    typedef bool (*fn)(void*, const bool*);
    const bool accepted = ((fn)bt_slot(c, slot))(c, &enabled);
    char m[128];
    std::snprintf(m, sizeof m, "rx: %s(%s) rc=%d; live codec is chosen by the peer",
                  name, enabled ? "true" : "false", accepted ? 1 : 0);
    clog_(m);
}

static void rx_enable_aac()  { rx_enable_codec(RXS_SetAAC, "SetAAC", g_rx_offer_aac); }
static void rx_enable_ldac() { rx_enable_codec(RXS_SetLDAC, "SetLDAC", g_rx_offer_ldac); }

// Call only OUTSIDE another guard. A normal false return is logged and the next guarded step runs;
// an IPC fault still trips the shared kill switch, so no later Sony call is forced through.
static void rx_prepare_wait() {
    const RxCodecPolicy policy = rx_codec_policy();
    g_rx_offer_aac = policy.aac;
    g_rx_offer_ldac = policy.ldac;
    run_guarded("rx: set AAC reception", 6, rx_enable_aac);
    run_guarded("rx: set LDAC reception", 6, rx_enable_ldac);
    run_guarded("rx: connect-wait + discoverable", 10, rx_open_ipc);
}

static void rx_close_ipc() {
    // A line BEFORE each call: on 2026-12-11 this whole function hung for the guard's 10 s while an
    // iPhone was streaming, and the only line it wrote was the summary below, which never came. The
    // log could not say which of the four calls it was.
    clog_("rx: close: StopSound");
    int ss = rx_call0(RXS_StopSound);
    clog_("rx: close: RequestDisconnection");
    int dc = rx_call0(RXS_RequestDisconnection);
    clog_("rx: close: RequestStopConnectWait");
    int sw = rx_call0(RXS_RequestStopConnectWait);
    clog_("rx: close: discoverable off");
    rx_discoverable(false);
    char m[128];
    std::snprintf(m, sizeof m, "rx: StopSound rc=%d, RequestDisconnection rc=%d, "
                  "RequestStopConnectWait rc=%d, discoverable off", ss, dc, sw);
    clog_(m);
}

// A user preference change is a one-shot action, never polled. Stop the old sink session, apply
// the new AAC/LDAC capabilities under their own guards, then reopen connect-wait so the phone
// negotiates again. The SBC baseline remains available in all four policies.
static void rx_reconfigure_codec() {
    if (!g_rx_active) {
        clog_("rx: codec preference saved; applies next time receiver mode is on");
        return;
    }
    if (g_rx_move != RX_SETTLED) return;   // rx_move_done() reads the preference as it opens the wait
    g_rx_reopen_wait = false;
    g_rx_phase = 1;
    g_rx_peer.clear();
    g_rx_codec = g_rx_freq = g_rx_rate = 0;
    cinder_set_rx_status(1, "", 0, 0, 0);
    run_guarded("rx: stop sink for codec renegotiation", 10, rx_close_ipc);
    rx_prepare_wait();
}

static void rx_reclaim_player() {
    int ri = cinder_audio_init("cinder");
    cinder_resume_rearm();   // ▶ hands the Up Next list back to the re-opened player
    char m[96];
    std::snprintf(m, sizeof m, "rx: reclaimed the music player (init rc=%d)%s", ri,
                  ri == 0 ? "" : "  (local playback may need a restart)");
    clog_(m);
}

// EnterFuncMode re-runs SetUsbFunction, which rewrites the gadget and on the probe runs took adb
// down. Put the bus back the way this build keeps it.
static void rx_usb_restore() {
#ifdef CINDER_DEV
    run_watchdog_only("rx: keep adb on the gadget (dev)", 10, []() {   // system()
        std::system(
            "echo 0 > /sys/class/android_usb/android0/enable 2>/dev/null; "
            "echo mass_storage,adb > /sys/class/android_usb/android0/functions 2>/dev/null; "
            "echo 0B8D > /sys/class/android_usb/android0/idProduct 2>/dev/null; "
            "echo 1 > /sys/class/android_usb/android0/enable 2>/dev/null; "
            "setprop ctl.start adbd 2>/dev/null");
    });
#else
    run_watchdog_only("rx: usb-rescue", 10, []() {   // system()
        std::system("/system/vendor/cinder/bin/cinder-msc usb-rescue");
    });
#endif
}

static void rx_func_mode(int mode) {
    worker::via(worker::kCall, [mode] { usb_enter_func_mode(mode); return 0; });
}
static void rx_fm_sink()      { rx_func_mode(FM_A2DPSINK); }
static void rx_fm_mediaplay() { rx_func_mode(FM_MEDIAPLAY); }

static const char* const RX_MARK = "/tmp/cinder_bt_rx";   // read by cinder-aac's aac_switch

// The rest of entering or leaving, once the player's thread has done the slow calls.
static void rx_move_done() {
    const RxMove move = g_rx_move;
    g_rx_move = RX_SETTLED;
    rx_usb_restore();
    g_rx_reopen_wait = false;
    if (move == RX_ENTERING) {
        rx_prepare_wait();
        g_rx_phase = 1;
        cinder_set_rx_status(1, "", 0, 0, 0);
        return;
    }
    run_guarded("rx: reclaim the music player", 10, rx_reclaim_player);
    std::remove(RX_MARK);
    // The receiver's AAC setting is still in the radio: send the transmit choice again.
    run_guarded("rx: re-apply the Bluetooth codec", 6, apply_bt_codec);
    g_rx_active = false;
    g_rx_phase = 0;
    g_rx_peer.clear();
    cinder_set_rx_status(0, "", 0, 0, 0);
}

// Every frame: finish a move whose slow calls are done (or were given up on).
static void rx_move_tick() {
    if (g_rx_move != RX_SETTLED && !worker::busy()) rx_move_done();
}

// Enter or leave, to match cinder_get_rx_on(). Idempotent. Called directly (not under one guard):
// each Sony step carries its own, as in apply_usb_dac.
//
// ClosePlayer takes 0.6 s and EnterFuncMode 0.5 s, and the screen stood still for both (12-21). So
// they go to the player's thread and rx_move_tick() does the rest. `wait`: the caller needs the
// music player back now, so everything happens here, as it does without the player's thread.
void apply_receiver(bool wait = false) {
    if (g_rx_move != RX_SETTLED) {
        if (!wait) return;   // rx_tick looks again once it has settled
        worker::direct([] { return 0; });
        if (worker::busy()) return;
        rx_move_done();
    }
    const bool on = cinder_get_rx_on() != 0;
    if (on == g_rx_active) return;
    if (on && g_ipc_dead) {
        // Every step of entering is a guarded Sony call and each one would be skipped, so the page
        // would say "waiting for a phone" for ever. Entering after the client was unwound is also
        // what the 2026-12-11 crash did, 25 s before a SIGBUS in Sony's shared_ptr release.
        static bool said = false;
        if (!said) { said = true; clog_("rx: not entering receiver mode: Sony IPC is dead for this boot, restart first"); }
        return;
    }
    if (on) {
        g_rx_active = true;   // FIRST: the reconnect ladder stands aside from here on
        clog_("rx: entering receiver mode");
        // Tells the bt-aac library this is the receiver, before SetAAC reaches it: until a phone
        // connects the stack reports no role at all, and without this the library sent the
        // transmit choice (AAC off) to the receiver (2026-11-02).
        if (FILE* f = std::fopen(RX_MARK, "w")) std::fclose(f);
        ambient_yield_for_music();   // the receiver owns the jack and the radio
        g_rx_move = RX_ENTERING;
        worker::defer(!wait);
        run_guarded("rx: release the music player", 10, rx_release_player);
        run_guarded("rx: EnterFuncMode(A2dpSink)", 20, rx_fm_sink);
    } else {
        clog_("rx: leaving receiver mode");
        run_guarded("rx: close the sink", 10, rx_close_ipc);
        g_rx_move = RX_LEAVING;
        worker::defer(!wait);
        run_guarded("rx: EnterFuncMode(MediaPlay)", 20, rx_fm_mediaplay);
    }
    worker::defer(false);
    rx_move_tick();
}

// ── SONY'S OWN RECEIVER (Receiver page ▸ "Use Sony's receiver", after its confirm) ─────────────
// Cinder's receiver works from Windows and has not worked from an iPhone. Sony's does the same
// steps (above), but it is Sony's code on Sony's timing, so this is the fallback: restart into the
// stock player with its Bluetooth receiver already open.
//
// HOW STOCK KNOWS. Read out of HgrmMediaPlayerApp 2026-09-30 (analysis/G_bt_nfc/RE_findings.md,
// "Receiver via stock"): FunctionMgrInitialState::Initialize asks the FunctionMgr for the stored
// function and, unless it is kFuncNone (7), calls FuncControl::setFuncTree(id) — the path a
// function switch takes. The FunctionMgr's store (@0x20118c, "current_function_(%d)") keeps it in
// Sony's Configuration service:
//
//     Configuration::SetInt(GroupId 0x1390, KeyId 0x13af, FunctionId)      (5008, 5039)
//
// FunctionId is the app's own enum, from the name map it builds at 0x880d0: kFuncMusicPlay 0,
// kFuncLanguageStudy 1, kFuncFmRadio 2, kFuncDirectRec 3, kFuncUsbMusic 4, kFuncDlnaDmp 5,
// kFuncBtReceiver 6, kFuncNone 7. setFuncTree maps 6 onto FuncMode 2 (A2dpSink), the mode apply_receiver
// enters.
//
// PUT BACK ON THE WAY HOME. Stock would otherwise open in its receiver on every later stock boot,
// and it may leave FuncMode at A2dpSink for Cinder's next boot (the store also runs
// SetBootFuncMode). So the old value is written to SONY_RX_FLAG before anything changes, and the
// next Cinder boot restores it — and only a boot that finds the flag makes any of these calls, so
// the ordinary boot path gains nothing.
//
// UNVERIFIED ON HARDWARE as of 2026-09-30: the device was away. The keys and the enum are read off
// the binary, not guessed; the first run should be checked in cinderhome.log ("sony-rx:").
static const char* const SONY_RX_FLAG = "/data/cinder/sony_rx_restore";
static const int SONY_CFG_GROUP = 0x1390;       // 5008
static const int SONY_CFG_FUNCTION = 0x13af;    // 5039
static const int SONY_FUNC_BT_RECEIVER = 6;

// Sony's Configuration client. NOT stateless like FuncMgrService: the ctor (@0x1203c in
// libConfigurationService.so) stores the service client at +4, so it must run. 8 bytes (vptr +
// client); 64 are reserved. Never destroyed — one per process, like the other long-lived clients.
// They return a STATUS, not a bool: 0 is success. The app's own wrappers (@0x1d1a38 SetInt,
// @0x1d19f0 GetInt) test `== 0`, and GetInt itself returns 4 when the binder call failed.
typedef int (*cfg_getint_fn)(void*, int, int, int*);
typedef int (*cfg_setint_fn)(void*, int, int, int);
typedef int (*cfg_flush_fn)(void*);
static void* g_cfg = nullptr;
static cfg_getint_fn g_cfg_get = nullptr;
static cfg_setint_fn g_cfg_set = nullptr;
static cfg_flush_fn g_cfg_flush = nullptr;

static bool sony_cfg_open() {
    static bool tried = false;
    if (tried) return g_cfg != nullptr;
    tried = true;
    void* h = dlopen("libConfigurationService.so", RTLD_NOW);
    if (!h) { clog_("sony-rx: libConfigurationService.so unavailable"); return false; }
    typedef void (*ctor_fn)(void*);
    ctor_fn ctor = (ctor_fn)dlsym(h, "_ZN3pst8services13configuration13ConfigurationC1Ev");
    g_cfg_get = (cfg_getint_fn)dlsym(h,
        "_ZN3pst8services13configuration13Configuration6GetIntENS1_7GroupIdENS1_5KeyIdERi");
    g_cfg_set = (cfg_setint_fn)dlsym(h,
        "_ZN3pst8services13configuration13Configuration6SetIntENS1_7GroupIdENS1_5KeyIdEi");
    g_cfg_flush = (cfg_flush_fn)dlsym(h, "_ZN3pst8services13configuration13Configuration5FlushEv");
    if (!ctor || !g_cfg_get || !g_cfg_set || !g_cfg_flush) {
        clog_("sony-rx: a Configuration symbol is missing");
        return false;
    }
    static char obj[64];
    ctor(obj);
    g_cfg = obj;
    return true;
}

static int g_sony_rx_old = -1;      // what the key held before we wrote it; -1 = unread
static bool g_sony_rx_ok = false;

// Guarded body (run_guarded takes a bare function pointer).
static void sony_rx_write() {
    g_sony_rx_ok = false;
    if (!sony_cfg_open()) return;
    int old = -1;
    bool got = g_cfg_get(g_cfg, SONY_CFG_GROUP, SONY_CFG_FUNCTION, &old) == 0;
    char m[128];
    std::snprintf(m, sizeof m, "sony-rx: stored function was %d (GetInt %s)", old, got ? "ok" : "FAILED");
    clog_(m);
    // Nothing to put back without the old value, and a key we cannot read is not one to write.
    if (!got || old < 0 || old > 7) return;
    g_sony_rx_old = old;
    // Flag FIRST, then the write: a crash between the two leaves a flag that restores the value the
    // key already holds, which is harmless. The other order leaves a changed key with no way back.
    FILE* f = std::fopen(SONY_RX_FLAG, "w");
    if (!f) { clog_("sony-rx: could not write the restore flag — not changing anything"); return; }
    std::fprintf(f, "%d\n", old);
    std::fclose(f);
    ::sync();
    bool set = g_cfg_set(g_cfg, SONY_CFG_GROUP, SONY_CFG_FUNCTION, SONY_FUNC_BT_RECEIVER) == 0;
    bool fl = g_cfg_flush(g_cfg) == 0;
    int back = -1;
    g_cfg_get(g_cfg, SONY_CFG_GROUP, SONY_CFG_FUNCTION, &back);
    std::snprintf(m, sizeof m, "sony-rx: SetInt(%d) %s, Flush %s, reads back %d",
                  SONY_FUNC_BT_RECEIVER, set ? "ok" : "FAILED", fl ? "ok" : "FAILED", back);
    clog_(m);
    g_sony_rx_ok = back == SONY_FUNC_BT_RECEIVER;
}

// Writes Sony's cached settings out to NVP. See stock_handback_fn for why a restart needs it.
static bool sony_cfg_flush() {
    return sony_cfg_open() && g_cfg_flush(g_cfg) == 0;
}

void boot_to_stock();

// Receiver page ▸ Use Sony's receiver. Stays on Cinder, and says so, if the key did not take:
// restarting into stock's music player is not what was asked for.
//
// Cinder's own receiver is NOT torn down first: the restart resets the radio and FuncMode anyway,
// and EnterFuncMode(MediaPlay) would drop USB for ~100 s on the way out for nothing.
void boot_to_sony_receiver() {
    run_guarded("sony-rx: store BtReceiver as stock's function", 10, sony_rx_write);
    if (!g_sony_rx_ok) {
        clog_("sony-rx: the key did not take — staying on Cinder");
        cinder_toast("Couldn't set up Sony's receiver");
        return;
    }
    boot_to_stock();
}

static int g_sony_rx_restore_to = -1;

static void sony_rx_restore_body() {
    if (!sony_cfg_open()) return;
    bool set = g_cfg_set(g_cfg, SONY_CFG_GROUP, SONY_CFG_FUNCTION, g_sony_rx_restore_to) == 0;
    bool fl = g_cfg_flush(g_cfg) == 0;
    char m[112];
    std::snprintf(m, sizeof m, "sony-rx: restored stock's function to %d (SetInt %s, Flush %s)",
                  g_sony_rx_restore_to, set ? "ok" : "FAILED", fl ? "ok" : "FAILED");
    clog_(m);
}

static int g_sony_rx_boot_mode = -1;
static void sony_rx_read_mode() {
    typedef int (*getfn)(void*);
    void* h = dlopen("libFuncMgrService.so", RTLD_NOW);
    getfn get = h ? (getfn)dlsym(h,
        "_ZN3pst8services8funcarch7funcmgr14FuncMgrService18GetCurrentFuncModeEv") : nullptr;
    if (!get) { clog_("sony-rx: GetCurrentFuncMode unavailable"); return; }
    char self[64];   // stateless wrapper — see usb_enter_func_mode
    g_sony_rx_boot_mode = get(self);
}

// deferred_up, every boot. The restore half runs on the first Cinder boot after a trip to Sony's
// receiver, and is one-shot — the flag is renamed before any Sony call, so a call that hangs or
// kills us cannot make every boot retry it.
void sony_rx_restore_at_boot() {
    if (FILE* f = std::fopen(SONY_RX_FLAG, "r")) {
        int old = -1;
        if (std::fscanf(f, "%d", &old) != 1) old = -1;
        std::fclose(f);
        std::string spent = std::string(SONY_RX_FLAG) + ".spent";
        std::rename(SONY_RX_FLAG, spent.c_str());
        ::sync();
        if (old >= 0 && old <= 7) {
            g_sony_rx_restore_to = old;
            run_guarded("sony-rx: restore stock's function", 10, sony_rx_restore_body);
        }
    }
    // Music needs MediaPlay. Sony's app may have left A2dpSink, and a boot with no Sony app stays
    // at Initial: measured 2026-10-25, Initial leaves PathMgr's A2dpSink device disabled, so music
    // over a connected Bluetooth link went to the jack — silence. 9 is the binder-failure value and
    // means "unknown", not "wrong", so only a clear 2 or 7 is acted on.
    run_guarded("sony-rx: read FuncMode", 6, sony_rx_read_mode);
    char m[96];
    std::snprintf(m, sizeof m, "sony-rx: FuncMode at boot = %d", g_sony_rx_boot_mode);
    clog_(m);
    if (g_sony_rx_boot_mode == FM_A2DPSINK || g_sony_rx_boot_mode == FM_INITIAL) {
        run_guarded("sony-rx: EnterFuncMode(MediaPlay)", 20, rx_fm_mediaplay);
        rx_usb_restore();
    }
}

// One read of the sink, once a second while the mode runs. StartSound is re-issued whenever the
// link or the play state moves — Sony's app does it on "VirtualPauseOff", and nothing decoded yet
// says which transition is the one that matters, so every one gets it. It is idempotent on a
// playing sink as far as two probe runs showed (rc logged each time).
static void rx_poll_ipc() {
    const int snk  = rx_call0(RXS_GetAvSnkConnectionStatus);
    const int play = rx_call0(RXS_GetPlayStatus);
    g_rx_codec = (unsigned)rx_call0(RXS_GetTrackCodec);
    g_rx_freq  = (unsigned)rx_call0(RXS_GetTrackFreq);
    g_rx_rate  = (unsigned)rx_call0(RXS_GetBitrate);
    const bool attached = snk >= 0 && snk != g_rx_snk0;
    if (snk != g_rx_last_snk || play != g_rx_last_play) {
        if (attached && snk != g_rx_last_snk) {
            // The peer's name, once per attach. Signature from the demangled symbol:
            // GetConnectInformation(std::vector<uint8_t>&, std::string&) — libc++ containers, as
            // every pst container is (reference_pst_containers).
            void* c = rx_client();
            if (c) {
                std::vector<unsigned char> addr;
                std::string name;
                typedef int (*fnci)(void*, std::vector<unsigned char>*, std::string*);
                ((fnci)bt_slot(c, RXS_GetConnectInformation))(c, &addr, &name);
                g_rx_peer = name;
            }
        }
        if (!attached) g_rx_peer.clear();
        const int rs = rx_call0(RXS_StartSound);
        char m[192];
        std::snprintf(m, sizeof m, "rx: sink %d -> %d, play %d -> %d, peer '%s' — StartSound rc=%d "
                      "(codec %u freq %u bitrate %u)", g_rx_last_snk, snk, g_rx_last_play, play,
                      g_rx_peer.c_str(), rs, g_rx_codec, g_rx_freq, g_rx_rate);
        clog_(m);
        g_rx_last_snk = snk;
        g_rx_last_play = play;
    }
    // AVSNK status, from Sony's own log on the device 2026-09-29 ("AVSNK status change to (n)"):
    // 1 idle, 2 connect-wait, 4 connected, 5 streaming — a Windows PC played 33 s at 5.
    g_rx_phase = snk == 5 ? 3 : (attached && snk != 1) ? 2 : 1;
    // SELF-HEAL a connect-wait that never took. Idle (1) with idle as the baseline means nothing is
    // waiting: the broken entry above (rc=0, sink 1), or one that lost to a late page. Re-issue
    // every 5 s; rx_open_ipc re-reads the baseline, so a wait that takes becomes the new "waiting".
    static long long heal_at = 0;
    const long long now = now_ms();
    if (snk == 1 && g_rx_snk0 == 1) {
        if (heal_at == 0) heal_at = now + 5000;
        else if (now >= heal_at) {
            heal_at = now + 5000;
            clog_("rx: sink is idle, not waiting — re-issuing connect-wait + discoverable");
            // rx_poll_ipc itself is guarded. Re-open after returning to rx_tick so the codec
            // setters have independent guards rather than nesting the guard's jump buffer.
            g_rx_reopen_wait = true;
        }
    } else {
        heal_at = 0;
    }
}

// The 1 Hz tick: keeps the running mode in step with the page (leaving the page turns it off —
// no action can say so), then refreshes what the page shows.
static void rx_tick() {
    if (g_rx_move != RX_SETTLED) return;
    if ((cinder_get_rx_on() != 0) != g_rx_active) {
        apply_receiver();
        return;
    }
    if (!g_rx_active) return;
    run_guarded("rx: read the sink", 6, rx_poll_ipc);
    if (g_rx_reopen_wait) {
        g_rx_reopen_wait = false;
        rx_prepare_wait();
    }
    cinder_set_rx_status(g_rx_phase, g_rx_peer.c_str(), g_rx_codec, g_rx_freq, g_rx_rate);
}
