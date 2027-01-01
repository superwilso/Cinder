/* cinder.h — C ABI for the Rust Cinder UI (libcinder_ffi.a, glibc armhf).
 * Include from the C++ easel shell (cinder-home). All strings are copied; NULL = empty. */
#ifndef CINDER_H
#define CINDER_H
#ifdef __cplusplus
extern "C" {
#endif

/* Open /dev/graphics/fb0 + init the renderer. 0 = ok, <0 = error. */
int  cinder_render_init(void);
/* Render the current state to the panel; call once per frame from the pump. */
void cinder_render_tick(void);
/* Frames whose presentation has COMPLETED (pixels pushed to the panel). The present runs on its
 * own thread by default, so cinder_render_tick returning no longer means a frame reached the
 * glass — gate any "first frame painted" health logic on this counter going nonzero. */
unsigned long long cinder_frames_presented(void);
/* Frame-time bench: render `frames` frames, reporting rasterize vs present cost. `scroll` != 0
   drags the library list by that many px per frame so the numbers cover scrolling, not a static
   screen. Diagnostic only — cinder-probe --bench. */
void cinder_render_bench(int frames, int scroll);
/* Diagnostic: resolve+decode album art for one object_id, reporting shape and timing. */
int  cinder_art_probe(long long object_id);
/* Force the next cinder_render_tick to repaint + blit even if nothing changed. Used to overwrite
 * anything an EXTERNAL process scribbled on the framebuffer (the boot animation's last frame
 * survives its kill — the dirty-flag renderer would otherwise never paint over it). */
void cinder_force_dirty(void);
/* Save the NEXT rendered frame as a PNG at `path`. Captures the Canvas before presentation, so it
 * is faithful on BOTH the software framebuffer and the GPU/EGL path (under EGL the Mali swapchain
 * owns the panel, so reading /dev/graphics/fb0 externally does not reliably show what's on screen).
 * Also marks the UI dirty so an idle screen still repaints. Returns 0 if the request was accepted. */
int  cinder_request_screenshot(const char *path);
/* Raise the USB mass-storage modal (idempotent). The shell calls this when it auto-detects a PC
 * host, BEFORE flipping the gadget to MSC, so the UI shows the same modal a settings-row tap would.
 * Returns 1 if the modal is now up. */
int  cinder_show_usb_storage(void);
/* What a plugged-in computer does (v0.5's "When a cable is in"): 0 = hand the storage over at once,
 * 1 = ask first (cinder_ask_usb_storage, once per plug-in), 2 = charge only. v0.4 always answers 0. */
int  cinder_usb_cable_mode(void);
/* Put the "A computer is connected" question up (v0.5). It enters storage through the same act as
 * the Settings row; v0.4 never asks. */
void cinder_ask_usb_storage(void);
/* 1 once Rust has panicked. A flag read, for the shell's fault handler. */
int  cinder_panicked(void);
/* Unmap + tear down. */
void cinder_render_shutdown(void);
/* Load + apply persisted UI preferences (theme + visualiser + EQ + sound effects + volume) from
 * `path`, and remember it so later changes auto-save. Call once at boot after cinder_render_init.
 * Returns a bitmask: bit0 = file read (re-apply EQ/sound to the DSP), bit1 = a persisted volume
 * level was restored (apply it to the mixer instead of seeding from hardware), bit2 = a persisted
 * Bluetooth RADIO state was restored — only then may the shell power the radio up to match it, as
 * the in-app default is ON and would otherwise force it on at every boot. 0 = no file. */
int cinder_settings_load(const char *path);
/* A computer gave the drive back (USB storage ended): read the settings files again and put the
 * changes in force, all but the volume, what is playing and the Bluetooth switch. `acts` gets up to
 * `n` CINDER_ACT_* to carry out for what changed; returns how many. v0.4 reads its file at a start
 * only and answers 0. */
int cinder_settings_reread(int *acts, int n);
/* The screen has been off for two seconds: let go of what only drawing needs. */
void cinder_trim(void);

/* Resume across a reboot. `seq_path` holds the playback context + user queue (object ids, written
 * only when they change); `pos_path` holds the current track + position (30 bytes, written at most
 * every 5 s). Call ONCE at boot AFTER cinder_db_open — the ids are resolved against the library.
 * Returns 1 if a sequence was restored, 0 if there was nothing to restore, -2 if not initialised.
 *
 * Restoring does NOT start playback and does not touch PlayerService: a player that starts playing
 * by itself at power-on is worse than the bug this fixes. The sequence is handed over on the first
 * transport press instead — see cinder_resume_take_pending. Calling this also ARMS the saving
 * half, so both files stay current from here on. */
int  cinder_resume_load(const char *seq_path, const char *pos_path);
/* Call on the first ▶ after a boot. 1 = the restored sequence is now in cinder_pending_play_* and
 * cinder_play_position_ms() is where to seek, so hand it to play_pending_sequence with
 * restore_position; 0 = nothing pending, carry on with an ordinary play. One-shot. */
int  cinder_resume_take_pending(void);
/* After the shell closed and re-opened PlayerService's player (USB-MSC, USB-DAC, FM exit): arm the
 * live Up Next + position as a pending resume, so the next play press hands them back. No-op when a
 * resume is already pending or nothing has played. */
void cinder_resume_rearm(void);
/* Throw a pending resume away — the user started something themselves, so the sequence the last
 * boot left behind must not overwrite it. */
void cinder_resume_cancel(void);
/* Write both resume files right now (before a deliberate power-off / reboot). */
void cinder_resume_flush(void);

/* Logical buttons (the backend maps raw evdev key codes -> these). */
typedef enum {
    CINDER_BTN_UP = 0, CINDER_BTN_DOWN = 1, CINDER_BTN_LEFT = 2, CINDER_BTN_RIGHT = 3,
    CINDER_BTN_SELECT = 4, CINDER_BTN_BACK = 5, CINDER_BTN_OPTION = 6, CINDER_BTN_PLAY = 7,
    CINDER_BTN_HOME = 8, CINDER_BTN_VOLUP = 9, CINDER_BTN_VOLDOWN = 10, CINDER_BTN_POWER = 11,
    /* The Hold/lock SWITCH (sustained state, not a press). The shell routes its code to
     * cinder_set_hold(), NOT cinder_input(); this marker just lets the keymap config identify it. */
    CINDER_BTN_HOLD = 12,
    /* Dedicated transport buttons (the NW-A55 side FF/REW keys). Unlike LEFT/RIGHT these are
     * GLOBAL: next/previous track on every screen, exactly like the stock player. */
    CINDER_BTN_NEXT = 13, CINDER_BTN_PREV = 14
} cinder_button_t;

/* Actions the shell performs (via cinder-audio etc.) in response to cinder_input(). */
typedef enum {
    CINDER_ACT_NONE = 0, CINDER_ACT_PLAYPAUSE = 1, CINDER_ACT_NEXT = 2, CINDER_ACT_PREV = 3,
    CINDER_ACT_NEXT_ALBUM = 4, CINDER_ACT_PREV_ALBUM = 5, CINDER_ACT_VOLUP = 6,
    CINDER_ACT_VOLDOWN = 7, CINDER_ACT_PLAY_INDEX = 8, CINDER_ACT_SLEEP = 10,
    CINDER_ACT_ENTER_USB_MSC = 11, CINDER_ACT_EQ_CHANGED = 12,
    CINDER_ACT_BATTERY_CARE_CHANGED = 13, CINDER_ACT_SOUND_CHANGED = 14,
    CINDER_ACT_SOUND_BYPASS = 15, CINDER_ACT_THEME_CHANGED = 16,
    /* Device-wide BT transmit codec / LDAC quality changed: read cinder_get_bt_codec +
     * cinder_get_bt_ldac_quality and apply via BtTransmitterService (feeds the LDAC bridge too). */
    CINDER_ACT_BT_CODEC_CHANGED = 17,
    /* USB-DAC toggled: read cinder_get_usb_dac() and start/stop the LDAC bridge + switch the USB
     * gadget to UAC, WITHOUT disconnecting Bluetooth (the headline USB-DAC→LDAC feature). */
    CINDER_ACT_USBDAC_LDAC = 18,
    /* User left the USB mass-storage modal (Back): remount /contents and restore the USB mode. */
    CINDER_ACT_EXIT_USB_MSC = 19,
    /* Panel brightness changed: read cinder_get_brightness() (1..5) and write the backlight. */
    CINDER_ACT_BRIGHTNESS_CHANGED = 20,
    /* Idle screen-off timeout changed: read cinder_get_screen_off_s() (seconds, 0 = off). */
    CINDER_ACT_SCREEN_OFF_CHANGED = 21,
    /* Settings ▸ Boot to stock, confirmed: arm the launcher's ONE-SHOT stock flag and restart into
     * Sony's player. One-shot by design — it is the only escape reachable with no USB cable, so it
     * must undo itself or it would strand a cable-less user on stock. */
    CINDER_ACT_BOOT_TO_STOCK = 22,
    /* Now Playing repeat toggled: read cinder_get_repeat_one() (1/0) and hand it to
     * cinder_audio_set_repeat_one(). Two states only — no repeat-ALL primitive is known. */
    CINDER_ACT_REPEAT_CHANGED = 23,
    /* Settings ▸ Restart, CONFIRMED in the modal: PowerMgrServiceClient::Reboot(). Comes back into
     * Cinder, unlike CINDER_ACT_BOOT_TO_STOCK which arms the one-shot stock flag first. */
    CINDER_ACT_RESTART = 24,
    /* Settings ▸ Power off, CONFIRMED in the modal: PowerMgrServiceClient::SetStatus(PowerOff). */
    CINDER_ACT_POWER_OFF = 25,
    /* Bluetooth toggled: drive the RADIO via BtCommonServiceClient::SetRfOnOff, and on enable also
     * ask BtTransmitterServiceClient to reconnect the last device. Until 2026-07-29 this action did
     * not exist and the toggle was dropped in cinder-ffi ("UI-only"), which is why the switch never
     * affected the hardware and paired headphones never reconnected. */
    CINDER_ACT_BT_TOGGLE = 26,
    /* Hang up on the connected device but LEAVE THE RADIO ON: call
     * BtTransmitterServiceClient::RequestDisconnection (slot 8, no args). Distinct from
     * BT_TOGGLE off, which powers the radio down and makes the device unreconnectable. */
    CINDER_ACT_BT_DISCONNECT = 27,
    /* Connect a specific PAIRED device: read the row with cinder_pending_bt_device(), look up the
     * BD address in the shell's own copy of the list, and call
     * BtTransmitterServiceClient::RequestConnection(const vector<uint8_t>&) (slot 6). */
    CINDER_ACT_BT_CONNECT_DEVICE = 28,
    /* Forget a paired device: same row channel, then
     * BtCommonServiceClient::DeleteLinkkey(const vector<uint8_t>&) (slot 15). */
    CINDER_ACT_BT_FORGET_DEVICE = 29,
    /* Re-read GetPairedDeviceInfo (slot 20) and push the list back with cinder_bt_paired_*. */
    CINDER_ACT_BT_PAIRED_REFRESH = 30,
    /* Start/stop discovery: read cinder_get_bt_scanning(), then
     * BtCommonServiceClient::SetSearchMode(const bool&, const uint16_t&) (slot 14). Results arrive on
     * BtCommonServiceListener::OnNotifySearchedDevice (listener slot 6) and are pushed back with
     * cinder_bt_found_*. */
    CINDER_ACT_BT_SCAN_TOGGLE = 31,
    /* Pair with a DISCOVERED device: row via cinder_pending_bt_device(), then
     * BtCommonServiceClient::Pairing(const vector<uint8_t>&) (slot 7). */
    CINDER_ACT_BT_PAIR_DEVICE = 32,
    /* Pairing prompt answered. CONFIRM -> SetNumericComparison(addr, true) (slot 9) or
     * RequestSspReply(addr, variant, true, value) (slot 28); CANCEL -> the same with false, or
     * CancelPairing (slot 8) for a display-only passkey. The address comes from the notification the
     * shell received, never from the UI. */
    CINDER_ACT_BT_PROMPT_CONFIRM = 33,
    CINDER_ACT_BT_PROMPT_CANCEL = 34,
    /* Sony's "Use Enhanced Mode" toggled (firmware message 230077; help text 230079 is "Select
     * this check box if you cannot change the volume"). It is the AVRCP absolute-volume switch:
     * read cinder_get_bt_enhanced() and call
     * BtTransmitterServiceClient::SetControlAbsoluteVolume(const bool&) (slot 31).
     *
     * This is not optional bookkeeping. Sony's SetCurrentVolume checks the same preference before
     * transmitting ("Not control absolute volume mode" / "Not support absolute volume" in
     * libBtTransmitterService.so), so if the shell never sets it, absolute volume silently does
     * nothing and every volume step falls back to VOLUME_UP/VOLUME_DOWN key events — which sinks
     * such as the CMF Buds answer with their own feedback beep. */
    CINDER_ACT_BT_ENHANCED_CHANGED = 35,
    /* The user queue changed while music is playing.  Rebuild the PlayerService sequence now,
     * restoring the current position, so an item marked "Playing next" really is next. */
    CINDER_ACT_QUEUE_CHANGED = 36,
    /* Settings > Reset settings, confirmed. Every preference is back to its default; re-apply the
     * whole chain from the UI's state (EQ, sound flags, balance, backlight, volume). Nothing needs
     * reading back one field at a time — the point of the reset is that all of it moved. */
    CINDER_ACT_SETTINGS_RESET = 37,
    /* Sound > Balance moved. BALANCE ONLY — deliberately not CINDER_ACT_SOUND_CHANGED, which
     * re-applies the whole DSP chain: the slider emits this on every motion event while a finger is
     * down, so it must stay cheap. Read cinder_get_balance() and write the two mixer controls;
     * skip the write when the raw pair is unchanged. A CINDER_ACT_SOUND_CHANGED still arrives when
     * the finger lifts, which is what persists the value to the settings file. */
    CINDER_ACT_BALANCE_CHANGED = 38,
    /* Settings > Date & time > SET CLOCK. Read cinder_get_clock_epoch() and run the setuid
     * cinder-clock helper: `cinder-clock set <epoch>`. It sets the system clock AND writes the RTC,
     * so the time survives a power cycle. Exit codes: 0 both clocks, 5 system clock only (the RTC
     * write failed), 2 the value was rejected, 3 the setuid bit is missing, 4 settimeofday failed.
     *
     * There is no Sony service for this. A sweep of every vendor/sony/lib for demangled `virtual`
     * prototypes finds no clock setter — stock does it inside HgrmMediaPlayerApp's own DateTime
     * model — and cinder-home runs as uid 100 (system) with no CAP_SYS_TIME, so the helper is the
     * only route. */
    CINDER_ACT_CLOCK_SET = 39,
    /* FM radio. The shell owns the tuner (cinder_tuner.h): POWER runs the full bring-up/teardown,
     * TUNE is one SetFrequency, SEEK is a LIVE sweep the shell drives step by step (the chip's own
     * auto-tune finds nothing on this hardware), and SCAN sweeps the band to fill the station
     * list. SEEK and SCAN are SLOW and blocking — both paint every step so the dial sweeps. */
    CINDER_ACT_FM_POWER = 40,
    CINDER_ACT_FM_TUNE = 41,
    CINDER_ACT_FM_SEEK = 42,
    CINDER_ACT_FM_SCAN = 43,
    /* Radio out over Bluetooth: the shell captures hw:0,1 and feeds the LDAC bridge. */
    CINDER_ACT_FM_BT_OUT = 44,
    /* Settings ▸ Database: ask Sony's MediaStore to RE-SCAN the library, the same way the stock app
     * does. This is the one thing Cinder could never do: /db/MTPDB.dat is written by
     * MediaStoreService, the stock Qt app is what used to ask it to rescan, and replacing that app
     * meant nothing ever asked again — so music copied over USB-MSC stayed invisible and deleted
     * music stayed listed (measured 2026-08-30: 7 albums / 68 tracks missing, 84 dead rows).
     *
     * The shell calls MediaStoreService::SetConfig + MediaScanner::Scan. NOTHING here reloads the
     * library: the scan is asynchronous, and the housekeeping db_signature() watcher already
     * notices the store changing and re-opens it within 10 s. Verified end to end on device
     * 2026-08-30 — a planted album appeared (3424 -> 3425 rows) and its removal was picked up
     * (3425 -> 3424). */
    CINDER_ACT_LIBRARY_RESCAN = 45,
    /* MONO (accessibility) toggled — sum left and right so both ears carry the whole mix.
     *
     * Read cinder_get_mono() and apply it to every PCM path the SHELL owns. On this device that is
     * the USB-DAC -> LDAC bridge and nothing else: the 3.5 mm path goes through Sony's
     * PlayerService to a codec with no channel-sum control (51 ALSA controls, none of them does
     * it), Sony's DSP surface has no mono call, and Bluetooth transmit never passes either because
     * its PCM goes straight to BtTransmitterService over a socket. Writing the codec register that
     * might do it is ruled out standing by SECURITY.md rule 1. See analysis/RE_mono_audio.md. */
    CINDER_ACT_MONO_CHANGED = 46,
    /* Bluetooth ▸ THIS DEVICE ▸ Debug log switched (community request B6). Read
     * cinder_get_bt_debug_log(): 1 = BtCommonServiceClient::SetHciLogEnabled(true), which makes the
     * stack write /tmp/hci_sniffer_log_<stamp>.cfa (a plain btsnoop file); 0 = turn it off and copy
     * the newest capture to the drive root as cinder-bt-log-<stamp>.btsnoop. Never persisted: every
     * boot starts with it off. The shell also stops it at a size limit (/tmp is RAM) and then calls
     * cinder_bt_debug_log_stopped(). */
    CINDER_ACT_BT_DEBUG_LOG = 47,
    /* Sound ▸ Advanced ▸ DAC EQ changed. Read cinder_get_dac_eq() and run the setuid
     * `cinder-voltable eq G1..G5`, which rebuilds the codec's tone table with a five-band EQ in the
     * ordinary-headphone blocks (cinder-home/src/codec_eq.h). While Source Direct is on (adv flag
     * bit 0) apply a FLAT EQ instead. Sent per tap and once at the end of a drag. */
    CINDER_ACT_DAC_EQ_CHANGED = 48,
    /* BT Receiver switched. Read cinder_get_rx_on() and enter or leave receiver mode; idempotent.
     * Leaving the page sends nothing — the shell's receiver tick sees cinder_get_rx_on() go 0. */
    CINDER_ACT_RX_CHANGED = 49,
    /* Receiver codec preference changed; read the independent receive preference. */
    CINDER_ACT_RX_CODEC_CHANGED = 58,
    CINDER_ACT_FM_RECORD = 59,
    /* Sound ▸ Advanced ▸ Volume curve changed or switched. cinder_get_vol_curve() == 7: run
     * `cinder-voltable curve stock P0..P120` and write `curve,stock,P0,...` to
     * /contents/cinder_voltable.conf; 0: put the installer's curve back. */
    CINDER_ACT_VOL_CURVE_CHANGED = 60,
    /* The Winamp skin's stop button: pause, then seek to 0:00. */
    CINDER_ACT_STOP = 61,
    /* Settings > Wi-Fi switch on / off: run `cinder-wifi on` / `off` OFF the render thread (on takes
     * ~10 s), then hand `cinder-wifi status` to cinder_set_wifi_status (with the failing command's
     * last line as the note). */
    CINDER_ACT_WIFI_ON = 62,
    CINDER_ACT_WIFI_OFF = 63,
    /* Settings > Wi-Fi > SCAN: run `cinder-wifi scan` and hand its output to cinder_set_wifi_scan. */
    CINDER_ACT_WIFI_SCAN = 64,
    /* A network chosen (password typed): cinder_take_wifi_join() gives the bytes for
     * `cinder-wifi join`'s stdin; then run `on` and report the status as for CINDER_ACT_WIFI_ON. */
    CINDER_ACT_WIFI_JOIN = 65,
    /* Settings > Wi-Fi > Set the clock, switched on while connected: run `cinder-wifi timesync`. */
    CINDER_ACT_WIFI_TIMESYNC = 66,
    /* Settings > Wi-Fi > the joined network > Forget: `cinder-wifi forget`, then `off`. */
    CINDER_ACT_WIFI_FORGET = 67,
    /* Settings > Wi-Fi > Send plays to ListenBrainz, switched on while connected: send now. */
    CINDER_ACT_WIFI_LISTENBRAINZ = 68,
    /* Settings > Wi-Fi > Check for updates, switched on while connected: check now. */
    CINDER_ACT_WIFI_UPDATE_CHECK = 69,
    /* Settings > Wi-Fi > Internet radio opened: read /contents/cinder_radio.txt, hand it to
     * cinder_set_radio_stations. */
    CINDER_ACT_RADIO_OPEN = 70,
    /* A station tapped: cinder_take_radio() gives its URL; play it, report cinder_set_radio_status. */
    CINDER_ACT_RADIO_PLAY = 71,
    /* The playing station tapped again: stop the radio. */
    CINDER_ACT_RADIO_STOP = 72,
    /* Settings > Wi-Fi > AirPlay switched: read cinder_wifi_airplay() and start or stop the
     * receiver to match (it runs only while Wi-Fi is connected). */
    CINDER_ACT_WIFI_AIRPLAY = 73,
    /* Settings > Wi-Fi > Install Cinder v..., confirmed: on the Wi-Fi worker, cinder_update_stage();
     * on 0, `cinder-power update` (Sony's update flag, then restart into its updater). */
    CINDER_ACT_WIFI_UPDATE_INSTALL = 74,
    /* Settings > Wi-Fi > Network > WPS: `cinder-wifi wps` (waits up to 2 min for the router's
     * button), then `on`, and report the status as for CINDER_ACT_WIFI_ON. */
    CINDER_ACT_WIFI_WPS = 75,
    /* A timed lyric was tapped. Take its target once through cinder_scrub_end(), just
     * like a released seek bar. A cast handles its own seek and returns -1. */
    CINDER_ACT_LYRIC_SEEK = 76,
    /* About ▸ Save a bug report (v0.5): the shell saves it on a thread of its own (report.h) and
     * says how it goes through cinder_report_done(). */
    CINDER_ACT_BUG_REPORT = 77,
    /* Receiver page ▸ Use Sony's receiver, CONFIRMED in the modal: store kFuncBtReceiver as stock's
     * resume function (Configuration 5008/5039), then boot to stock exactly as
     * CINDER_ACT_BOOT_TO_STOCK does. The next Cinder boot puts the key back. */
    CINDER_ACT_BOOT_TO_SONY_RX = 50,
    /* Menu ▸ Soundscapes changed (on/off, the sound, a level). Read cinder_get_ambient(), rewrite
     * /tmp/cinder_ambient with the level for the current play state (libcinder_mono.so mixes it
     * over library music from there), and start or stop the shell's own soundscape player, which
     * plays it when nothing else is. Sent per tap and per slider step. */
    CINDER_ACT_AMBIENT_CHANGED = 51,
    /* ZAPPIN preview controls; duration payload/readback lives in cinder_zappin_* below. */
    CINDER_ACT_ZAPPIN_START = 52, CINDER_ACT_ZAPPIN_END = 53,
    CINDER_ACT_ZAPPIN_FULL = 54, CINDER_ACT_ZAPPIN_NEXT = 55,
    CINDER_ACT_ZAPPIN_PREV = 56, CINDER_ACT_ZAPPIN_LENGTH = 57
} cinder_action_t;

/* ZAPPIN is opt-in and never restored on boot. START action -> read generation/count/candidates;
 * after starting the chosen URI, confirm the callback's generation/index/object_id before timing.
 * Candidate data uses milliseconds; duration -1 means unknown, source 1=SABI, 2=fixed fallback,
 * 3=unknown duration. Abandon before any ordinary transport, source, queue or repeat action. */
unsigned int cinder_zappin_preview_ms(void);
unsigned long long cinder_zappin_generation(void);
int cinder_zappin_candidate_count(void);
int cinder_zappin_candidate(int index, char *uri, int cap, long long *object_id, long long *start_ms, long long *length_ms, long long *duration_ms, int *source);
int cinder_zappin_current_index(void);
int cinder_zappin_confirm_candidate(unsigned long long generation, int index, long long object_id, const char *current_uri);
/* Publish the confirmed source (1=SABI, 2=fixed fallback, 3=unknown duration) to the Menu. */
int cinder_zappin_set_source(int source);
int cinder_zappin_waiting(void);
int cinder_zappin_set_progress(unsigned int elapsed_ms, unsigned int length_ms, unsigned int current, unsigned int total);
int cinder_zappin_advance(int forward);
/* End a completed finite pass after the shell has stopped its final preview. */
void cinder_zappin_end(void);
int cinder_zappin_prepare_normal_queue(void);
int cinder_zappin_abandon(void);
int cinder_zappin_hold_active(void);
int cinder_zappin_abandon_internal_mutation(void);
int cinder_zappin_abandon_for_normal_play(void);
/* Confirm only after now-playing metadata is updated and the live service URI/position is valid. */
int cinder_zappin_confirm_handoff(const char *uri, float progress, int playing);
/* Consume 1 only after a live PlayerService URI/position callback releases the hold. */
int cinder_zappin_take_handoff_confirmed(void);

/* Deliver a button press to the navigator. Theme changes are applied internally; returns a
 * cinder_action_t for the shell to carry out (0 = nothing). */
int  cinder_input(int button);
/* Touchscreen navigation (the NW-A55 has no d-pad). cinder_tap delivers a tap at UI coordinates
 * (x:0..480, y:0..800) — returns a cinder_action_t for the shell to carry out, same as cinder_input.
 * Scrolling is PIXEL-based for smoothness: while a vertical drag is in progress the shell streams
 * cinder_touch_drag(dy_px) per pump tick (positive = show later rows); at release it hands the
 * measured velocity to cinder_touch_fling(px/s) for momentum, and on a new contact it calls
 * cinder_touch_down() to stop an in-flight fling. (The shell maps raw touch coordinates → UI and
 * classifies tap vs drag vs the left-edge Back swipe.) */
int  cinder_tap(int x, int y);
void cinder_touch_drag(int dy_px);
void cinder_touch_fling(int velocity_px_s);
void cinder_touch_down(void);
/* Pending play request, populated when CINDER_ACT_PLAY_INDEX is returned: the tapped track's
 * album context as file URIs in play order + the index to start at. The shell reads these and
 * hands PlayerService a NodeTrackSequence (cinder_audio_play_tracks). */
int  cinder_pending_play_count(void);
/* 1 if PlayerService cannot decode this URI (a FLAC wider than 24 bits: Sony's libFLAC 1.3.2
 * predates 32-bit FLAC, so the track opens and never decodes, and the next call into PlayerService
 * times out). Leave such a URI out of every sequence. 0 otherwise, including for NULL. */
int  cinder_uri_undecodable(const char *uri);
/* Copies URI `i` into `buf` and returns its FULL length (snprintf semantics): a return >= `cap`
 * means it was TRUNCATED and must not be used — a truncated path still looks valid and would queue
 * a file that doesn't exist. -1 = bad index/args. */
int  cinder_pending_play_uri(int i, char* buf, int cap);
int  cinder_pending_play_start(void);
/* Horizontal swipe (dir < 0 = leftward, else rightward) with the gesture's START point in UI
 * coordinates: onboarding pages through, Now Playing skips track, and a rightward swipe on a
 * Library/Album song row queues that song (start y picks the row). Returns a cinder_action_t for
 * the shell to carry out (0 = nothing). */
int  cinder_swipe(int dir, int x, int y);
/* LIVE horizontal drag on a list row, streamed per pump tick while the contact is down: `dx_px` is
 * total travel from the gesture's start point, `y` that start point. The row under `y` slides with
 * the finger and reveals what releasing will do. Returns 1 if a track row took the gesture — the
 * shell should then commit the contact to the swipe and stop weighing it as a vertical scroll.
 * Nothing is queued here; that still happens at release, in cinder_swipe. Call
 * cinder_swipe_release() when the finger lifts so the row animates back to rest. */
int  cinder_swipe_track(int dx_px, int y);
void cinder_swipe_release(void);
/* Up Next queue REORDER, the vertical counterpart of the swipe above. Asked once, when the shell
 * classifies a contact as mostly-vertical: cinder_reorder_begin() returns 1 if the finger LANDED on
 * a queue row's grab handle, in which case that row owns the contact for the rest of its life — the
 * shell streams total travel to cinder_reorder_track() instead of to cinder_touch_drag(), and calls
 * cinder_reorder_release() on lift to drop the row where it sits. Start-point ownership, same rule
 * as the scrub rail: a drag that begins elsewhere scrolls even if it wanders over the handle. */
int  cinder_reorder_begin(int x, int y);
/* The same pick-up from ANYWHERE on a queue row, for a contact the shell has already established
   is a long press (held still past the hold interval). The grab handle stays immediate; this is
   how reordering is reached from the rest of the row. */
int  cinder_reorder_begin_hold(int x, int y);
/* A long press that lifted nothing: on a folder row, "Add to playlist" for the folder (#56); on a
 * song row, Play next (as a leftward swipe) when cinder_set_hold_play_next(1). Returns -1 when
 * nothing happened, else the action code to carry out (CINDER_ACT_NONE included). */
int  cinder_hold(int x, int y);
/* `hold_play_next` in cinder_advanced.conf; the shell sets it before every cinder_hold. */
void cinder_set_hold_play_next(int on);
void cinder_reorder_track(int dy_px);
void cinder_reorder_release(void);
/* SCROLLBAR drag — grab the bar at the right edge and drag it, as the Sony UI does. Same contract
 * again, and offered right AFTER the reorder so a queue row's grab handle wins where the two strips
 * would overlap. The strip is shared with the A-Z rail and split by GESTURE: a tap there is still a
 * letter jump (cinder_tap), a drag is this. The content follows the THUMB, not the finger. */
int  cinder_sbar_begin(int x, int y);
void cinder_sbar_track(int dy_px);
void cinder_sbar_release(void);
/* The Hold/lock SWITCH changed state (held = 1 locked, 0 unlocked). When locked the touchscreen is
 * ignored but the transport/volume buttons still work; ONLY the switch going off (held=0) unlocks.
 * Power is a screen on/off toggle (CINDER_ACT_SLEEP) and does NOT unlock. Call on every edge. */
void cinder_set_hold(int held);
/* The Power button has been held past the long-press threshold (~1 s): open the Power menu
 * (Power off / Restart / Cancel), which is what the stock Sony firmware does. Returns 1 if the
 * menu opened, 0 if refused (Hold engaged, or a modal is already up). A 1 means the shell must
 * NOT also toggle the screen when the button is finally released. */
int  cinder_power_held(void);
/* Is a modal dialog up? Used so the idle screen-blank timer does not blank a "Power off?" prompt
 * out from under the finger about to answer it. */
int  cinder_modal_open(void);
/* Open the library DB read-only (e.g. "/db/MTPDB.dat"). Call after cinder_render_init.
 * 0 = ok, -1 = open failed, -2 = renderer not initialised,
 * -3 = the file opened but its track table is unreadable (a damaged store — SQLite opens one of
 *      those quite happily and only faults on the query). The shell answers -3 by restoring its
 *      known-good copy and calling again; see db_snapshot_* in cinder-home. */
int  cinder_db_open(const char *path);
/* Start-up: the next cinder_db_open leaves the cover cache unread, and cinder_art_cache_start reads
 * it later (returns its ms, or -1 when nothing was waiting). Covers appear a moment after the
 * library instead of holding the touchscreen back. */
/* This build's version string ("0.4.1-rc3"); static, never freed. */
const char *cinder_version(void);
void cinder_art_cache_defer(void);
int  cinder_art_cache_start(void);
/* Fingerprint of what the library is BUILT FROM in the store at `path` (every row of the track and
 * lookup tables), or 0 = cannot tell (store busy or damaged — treat as unknown, never as "same").
 * Sony's scanner touches /db/MTPDB.dat on every Scan(), even one that finds nothing, so the file's
 * stat moving is not evidence the library changed; this is. Read-only; safe from any thread. */
unsigned long long cinder_db_content_signature(const char *path);
/* Songs in the store at `path`, or -1 when it cannot be read whole. 0 = a store with no music. */
long long cinder_db_songs(const char *path);
/* Set now-playing from the track URI PlayerService reports (PlayStatus.uri): resolves
 * title/artist/codec/duration from the DB and derives elapsed/remaining from progress (0..1).
 * 0 = resolved, -1 = not found (falls back to filename), -2 = renderer not initialised. */
int  cinder_set_now_playing_uri(const char *uri, float progress, int playing, int battery);
/* Drag-to-seek on the Now Playing progress rail. On finger-DOWN the shell asks cinder_scrub_hit;
 * if it returns 1 the whole contact belongs to the scrub (no tap / list-drag / swipe). Then
 * cinder_scrub_to(x, y) on down and on every move makes the control follow the finger, and
 * cinder_scrub_end() at release returns the ms to hand to cinder_audio_seek_ms (-1 = nothing to
 * do). While a scrub is active, incoming position updates are ignored so the bar can't fight the
 * finger. */
/* ◁ semantics. Returns 1 when the current position is far enough into the track that ◁ should
 * REWIND to the start rather than step to the previous track (the standard 3 s convention).
 * The shell also falls back to a seek(0) when PlayController::PrevTrack() reports failure — at
 * the head of a sequence there is nothing to step back to, and ◁ used to do nothing at all. */
/* Leave the transient backlight-off state (brightness level 0) and return to the last visible
 * level. Returns 1 if it changed. The shell calls this on the next input after it applied 0, so a
 * fully dark panel is always one touch from coming back and is never persisted. */
int  cinder_brightness_wake(void);
int  cinder_prev_means_restart(void);
/* Prepare a PlayerService sequence starting at the preceding Cinder playback-history entry.
 * Returns 1 when cinder_pending_play_* is ready, 0 when there is no earlier track. */
int  cinder_prepare_previous_play(void);
/* The skip button's counterpart: stage a sequence that STARTS at the user queue, so a skip does
   not walk into the album track the queue was meant to precede. 0 = use NextTrack() as before. */
int  cinder_prepare_skip_play(void);
/* Best current position estimate, used when rebuilding a sequence for a queue edit. */
int  cinder_play_position_ms(void);
/* How far into the first chapter to seek (ms) for the audiobook sequence just handed over, or 0.
 * One-shot: reading it clears it. Call it straight after starting the sequence. */
int  cinder_take_play_seek_ms(void);
/* Tell the UI that the SHELL seeked playback to `ms` (the ◁ rewind paths), so the progress bar
 * snaps there instead of extrapolating from the pre-seek anchor for ~1 s. */
void cinder_notify_seek_ms(int ms);

/* Latch the on-screen "AUDIO STOPPED — RESTART" banner in the status strip.
 *
 * Call this the moment Sony IPC is given up on for the boot (cinder-home's g_ipc_dead). Until it
 * was wired, that condition was invisible: the UI kept working while playback, Bluetooth and the
 * idle screen-off were all dead, and the only record was a line in cinderhome.log.
 *
 * LOCK-FREE by contract — it is reached from the guard's siglongjmp recovery path, where taking a
 * mutex could deadlock against the call that was just abandoned. It stores one atomic and returns.
 * 1 = the player is about to restart itself ("RESTARTING"), 2 = it cannot yet, so the owner is asked
 * to ("RESTART"). Nothing but a restart takes it down. */
void cinder_set_ipc_dead(int dead);
int  cinder_scrub_hit(int x, int y);
/* Both coordinates: the Now Playing rail, the UI-scale slider and the balance slider are
 * horizontal, but the Equalizer and Tone Control band fields are VERTICAL. One entry point for
 * either orientation, so the shell does not have to know which slider it is dragging. */
int  cinder_scrub_to(int x, int y);
/* cinder_scrub_to's answer when the finger went down on a sideways slider and then moved up or
 * down: it is scrolling the page. The slider has not changed; the contact is the shell's again. */
#define CINDER_SCRUB_LET_GO (-2)
int  cinder_scrub_end(void);
/* A side key held (cinder-home/src/hold_seek.h): the seek bar's preview, moved by hand.
 * cinder_hold_seek(0) asks whether the song can be moved about in (1), and remembers which it is;
 * nothing moves. Then each call moves the preview by delta_ms, within the song. 0: it cannot, or
 * the song has changed. cinder_hold_seek_end ends it: with `seek`, the ms to hand to
 * cinder_audio_seek_ms, as cinder_scrub_end's; else, or with nothing moved, -1. v0.4 answers 0. */
int  cinder_hold_seek(int delta_ms);
int  cinder_hold_seek_end(int seek);
/* Action produced by a SETTINGS-SLIDER drag (0 = none). Call after every cinder_scrub_to() and
 * after cinder_scrub_end(), and carry out whatever it returns.
 *
 * The rail is not the only horizontal drag any more. cinder_scrub_end() returns a seek target ONLY
 * for the Now Playing progress rail; every other slider returns -1 and reports its work here
 * instead. The balance slider writes the codec's two attenuators on each step, so it needs this on
 * MOVE, not just on release. */
int  cinder_scrub_action(void);
/* Push the REAL position/duration from PlayerService's PlayEventListener (onPlayTimeUpdated) plus
 * the real play/pause state. Takes priority over the local play-clock estimate and is what makes
 * the progress bar follow seeks and mid-track starts. `cur_ms` < 0 = no update yet (ignored);
 * `total_ms` <= 0 keeps the DB duration. 0 = ok, -2 = renderer not initialised. */
/* One line of the UI's own memory (caches, glyphs, library), in KB. Returns its length, -1 before init. */
int cinder_mem_report(char* buf, int cap);
/* Dev: scan the music folders into Cinder's own index on a thread; logs how it compares with MTPDB. */
int cinder_index_scan(void);
/* own_index in cinder_advanced.conf: the Library's songs come from Cinder's own index. Set before the library loads. */
void cinder_set_own_index(int on);
/* Dev command channel (tools/devctl.sh cmd): set the repeat mode (0 off, 1 one, 2 all, 3 album);
   returns the action to carry out (23) or 0. And one line of state. */
int cinder_dev_set_repeat(int mode);
int cinder_dev_shuffle(int on);
int cinder_dev_state(char* buf, int cap);
/* Play an album (id, or text in its name) from song `track` (0-based), replacing the queue;
   returns the action to carry out, 0 if nothing matched. And albums matching text. */
int cinder_dev_play_album(const char* what, int track);
int cinder_dev_find(const char* what, char* buf, int cap);
/* Pick internet radio station `idx` (then cinder_take_radio plays it), and set FM's switch (then
   CINDER_ACT_FM_POWER acts on it). 1 = done. */
int cinder_dev_radio(int idx);
int cinder_dev_fm(int on);
/* 1 once after a scan changed the index (own_index on): reload the library. */
int cinder_index_take_changed(void);
/* 1 while a scan of the index runs (it holds files on the drive). */
int cinder_index_busy(void);
int  cinder_set_play_position(int cur_ms, int total_ms, int playing);
/* Play (1) or pause (0) was just decided: the button changes now, not at the next position report. */
void cinder_set_playing(int playing);

/* Enable the built-in scrobbler: appends an Audioscrobbler/1.1 `.scrobbler.log` at `path`
 * (e.g. the storage root). `client` is the #CLIENT id. Call after cinder_db_open.
 * 0 = ok, -2 = renderer not initialised. */
int  cinder_scrobble_open(const char *path, const char *client);
/* Advance the scrobbler's play clock one second (call ~1x/sec from the pump). `playing` is
 * 0 paused / non-zero playing. No-op if the scrobbler isn't enabled. */
void cinder_scrobble_tick(int playing);
/* Refresh the status-bar/lock clock from local time (call ~1x/sec). Repaints only on minute change. */
void cinder_clock_tick(void);

/* Wi-Fi (Settings > Wi-Fi; only offered when the Wi-Fi install option is present). */
void cinder_set_wifi_installed(int on);
void cinder_set_wifi_status(const char *text, const char *note);
void cinder_set_wifi_scan(const char *text);
/* The bytes for `cinder-wifi join`'s stdin (not NUL-terminated): length, 0 none waiting, -1 bad. */
int cinder_take_wifi_join(unsigned char *buf, int cap);
/* Settings > Wi-Fi > Turn on at start / Set the clock (1/0). */
int cinder_wifi_autostart(void);
int cinder_wifi_clock(void);
/* Settings > Wi-Fi > Send plays to ListenBrainz / Check for updates (1/0). */
int cinder_wifi_lb(void);
int cinder_wifi_updates(void);
/* The rows' second lines after a send / a check. NULL leaves one as it is. */
void cinder_set_wifi_notes(const char *lb, const char *update);
/* BLOCKING network calls (curl from the Wi-Fi option), for the Wi-Fi worker thread only; no lock.
 * cinder_lb_submit: listens sent (0 none new), -1 failed; note = what to show either way.
 * cinder_update_check: 1 newer Cinder out, 0 newest, -1 could not tell; note says which. */
int cinder_lb_submit(const char *log, long long offset_s, char *note, int cap);
int cinder_update_check(char *note, int cap);
/* Download the release the last check found and stage it on /contents. BLOCKING for minutes (the
 * Wi-Fi worker only); progress goes to the install strip. 0 = staged, -1 = stopped (note says why). */
int cinder_update_stage(char *note, int cap);
/* `cinder-power update` returned (it does not when it works): the Wi-Fi page's strip says why. */
void cinder_update_failed(const char *note);
/* Internet radio (Settings > Wi-Fi > Internet radio). */
void cinder_set_radio_stations(const char *text);
void cinder_set_radio_status(const char *text);
/* After CINDER_ACT_RADIO_PLAY: the URL into buf; returns the station index, -1 if none. */
int cinder_take_radio(char *buf, int cap);
/* Play to this player (the DLNA renderer), polled once a second: 1 = play the URL now in buf as
 * station -2 (report it with cinder_set_radio_status as usual), 2 = stop it, 3 = pause it, 4 = go
 * on from the pause (or play the URL in buf from the start if the stream died), 5 = play the URL in
 * buf as station -3 (the next song from a media server, Settings > Wi-Fi > Media servers), 6 = pause
 * station -3, 7 = go on with it (or play the URL in buf as -3 if it died), 0 = nothing. */
int cinder_renderer_take(char *buf, int cap);
/* Phone remote (Settings > Wi-Fi > Phone remote; the server is cinder-ffi's own). Every frame:
 * a button the page pressed (cinder_button_t; 0 = none — the page never sends UP) to feed through
 * cinder_input; and how many
 * uploads finished since the last call (rescan the library once they stop). */
int cinder_remote_take_button(void);
/* Phone remote, every frame after the buttons: carry out what the page asked for (play, queue,
 * jump, like, a playlist or artist) and return its action code for carry_out_input; 0 = nothing. */
int cinder_remote_take_action(void);
/* Settings > Wi-Fi > AirPlay (1/0), and the line the shell shows under it. */
int cinder_wifi_airplay(void);
/* 1 while Share the drive, Play to this player or the phone remote is running, or a speaker is
 * playing from the player: the shell keeps the Wi-Fi radio out of power save, which made requests
 * to the player wait 4-20 s, and does not let Wi-Fi sleep when the player is idle. */
int cinder_wifi_serving(void);
/* Seconds since Share the drive, Play to this player or the phone remote last started or finished
 * a connection; 0 while one is open or a speaker plays from the player. */
int cinder_wifi_quiet_s(void);
void cinder_set_airplay_note(const char *text);
int cinder_remote_take_uploaded(void);
/* Night on a schedule: call ~1x/sec. Returns CINDER_ACT_THEME_CHANGED when Night just came on or
 * went off (carry it out like the switch: the backlight follows), else CINDER_ACT_NONE. */
int  cinder_night_tick(void);
/* v0.5: the night backlight went below Sony's floor (1), or could not (0). Any thread. Only then do
 * the colours stop doing all of Night's darkening. */
void cinder_set_night_light(int ok);
/* Push battery percent (0..100) to the status bar; repaints only on change. */
void cinder_set_battery(int pct);
/* Settings > Device: the hardware's vital signs. Split into four calls rather than one wide one so
 * each stays a single line — harness/gen_stubs.py matches declarations LINE BY LINE, and a wrapped
 * signature is not skipped with a warning, it becomes a link error in the harness.
 *
 * INT_MIN means "could not be read" everywhere below; the screen renders those as a dash rather
 * than as a zero, because a zero clock or a zero temperature looks like a measurement.
 *
 * Battery: status/health are the sysfs strings VERBATIM ("Charging", "Not charging", "Good", ...).
 * The screen prints what it is given — "Not charging" and "Discharging" are different states and
 * only one of them is a cable problem. mv is millivolts. chg_state is the bq24262 STATUS field
 * (0 ready, 1 charging, 2 done, 3 fault) and chg_fault its fault code, both -1 without the helper;
 * raw is the register hex for the footer. NULL pointers are treated as "". */
void cinder_set_battery_detail(int pct, const char *status, const char *health, int mv, int chg_state, int chg_fault, const char *raw);
/* The three thermal zones in millidegrees C: mtktscpu, mtktspmic, mtktsabb. These are DIE
 * temperatures — this device exposes no cell thermistor, so none of them is a battery temperature
 * and the screen does not label them as one. */
void cinder_set_device_temps(int cpu, int pmic, int abb);
/* Clock and maximum in kHz, cores online out of the package total, cpufreq governor name. The SoC
 * hotplugs its second core at idle, so "1 of 2" is normal rather than a fault. */
void cinder_set_device_cpu(int khz, int max_khz, int online, int total, const char *gov);
/* /proc/meminfo total and available in kB, then the music volume total and free and the app-data
 * free, in MB. */
/* It also asks the SD card for its space, on a thread of its own. */
void cinder_set_device_storage(int mem_total_kb, int mem_avail_kb, int music_total_mb, int music_free_mb, int data_free_mb);
/* The SD card's total and free MB as it last answered (0, 0 = none yet, or no card). The result
 * changes when an answer does. Never ask the card from the render thread: one that is being
 * scanned can take longer than the frame's 8 s (#83). */
int cinder_card_space(int *total_mb, int *free_mb);
/* Seconds since boot, and the kernel release string. */
void cinder_set_device_system(int uptime_s, const char *kernel);
/* Is Settings > Device the screen on display? The shell asks before doing the EXPENSIVE half of
 * the readings — forking cinder-battery, walking cpufreq, statvfs on both volumes. Only that screen
 * shows them, and doing the work every few seconds for a screen nobody has open is runtime spent
 * for nothing. 1 = open. */
int cinder_device_wants_detail(void);
/* Raise the ordinary bottom toast the UI already uses for queue and Shelf feedback. For the shell
 * to say something the user must see (a low battery, an imminent shutdown) without inventing a
 * second notification surface. Fades on its own; NULL/empty is a no-op. */
void cinder_toast(const char *msg);
/* Same toast, but the message is an English localization key rendered in the current UI language. */
void cinder_toast_key(const char *key);
/* How Settings > About > Save a bug report is going; the row says it. */
#define CINDER_REPORT_SAVED 0
#define CINDER_REPORT_NO_SPACE 1
#define CINDER_REPORT_DRIVE_IN_USE 2
#define CINDER_REPORT_CANNOT_WRITE 3
#define CINDER_REPORT_SAVING 4
void cinder_report_done(int result);
/* One file of the report: `src` with its addresses, names and paths taken out, written to `dst`
 * (cinder-core/src/report_clean.rs). `kernel_lines` keeps only timestamped lines. 1 = written;
 * 0 = not, and the file is left out of the report, never copied as it is. v0.4: always 0. */
int cinder_report_clean(const char *src, const char *dst, int kernel_lines);
/* Copy the current 10-band EQ gains (dB) into `out` (>= 10 int8). Call after a
 * CINDER_ACT_EQ_CHANGED action, then apply them to the DSP via the effect shim. */
void cinder_get_eq_bands(signed char *out);
/* Battery care (Itawari charging). Push the device's real state into the UI toggle (1 on / 0 off;
 * <0 ignored) — call once at boot after reading PowerMgrServiceClient. */
void cinder_set_battery_care(int on);
/* Push the real storage usage label (e.g. "12.4 / 58 GB") for the Settings Storage row, formatted
 * from statvfs of the music mount. NULL/empty leaves the neutral placeholder. */
void cinder_set_storage(const char *label);
/* The shell declined a Settings > Database scan (the SD card is in the slot but not mounted, and a
 * scan would record its albums as deleted). Clears the "Rescanning..." state the action set. */
void cinder_rescan_refused(void);
/* The library is being read again (1), or that is over (0): the whole campaign, not one Scan(). */
void cinder_set_rescan(int on);
/* Sleep timer: returns 1 ONCE when the user's sleep timer (set in Settings) has just expired — the
 * shell then pauses playback. Poll ~1x/sec from the pump. The countdown itself is internal. */
int  cinder_sleep_should_pause(void);
/* Sleep > End of song ("stop after current"): 1 while armed. The shell reads it every frame while
 * playing, extrapolates the song's position between the ~1 Hz position callbacks, pauses just
 * before the end, and calls cinder_stop_after_done() to disarm it (the sleep row returns to Off). */
int  cinder_get_stop_after(void);
void cinder_stop_after_done(void);
/* Read the UI's desired battery-care value (1/0). Call after a CINDER_ACT_BATTERY_CARE_CHANGED
 * action, then apply it via the power shim. */
int  cinder_get_battery_care(void);
/* Read the UI's Sound-effect toggles as a bitmask (bit0 DSEE, bit1 Vinyl, bit2 VPT, bit3 DC-Phase,
 * bit4 Dynamic Normalizer, bit5 ClearAudio+). Call after a CINDER_ACT_SOUND_CHANGED action, then
 * apply each via the effect shim. */
int  cinder_get_sound_flags(void);
/* Which VPT room, 0..=3 — the value for cinder_effects_set_vpt_mode(). The flags above carry
 * VPT's on/off; this carries which room, because the device has separate SetVpt/SetVptMode
 * calls. Always in range: the navigator clamps it. */
int  cinder_get_vpt_mode(void);
/* Which DC Phase filter type, 0..=5 — for cinder_effects_set_dc_phase_type(). */
int  cinder_get_dc_type(void);
/* Sound > Advanced, packed: bit0 Source Direct, bit1 Clear Phase, bit2 DSEE AI,
 * bit3 DSEE HX Custom, bit4 Tone Control, bit5 linear headphone amp. */
int  cinder_get_adv_flags(void);
/* DSEE HX Custom mode 0..=4, and Vinylizer character 0..=3. */
int  cinder_get_dsee_mode(void);
int  cinder_get_vinyl_type(void);
/* Clear Bass: gain for the six-band EQ's band 0, 0 (off) to 10. Reads 0 until the shell has said
 * the six-band is in this player's chain (Walkman One needs cinder-chain.sh; RE_clear_bass.md). */
int  cinder_get_clear_bass(void);
void cinder_set_clear_bass_available(int on);
/* 1 = Walkman One's sound library (its chain has no vpt, clearphase or dseeai: RE_sound_service.md 3). */
void cinder_set_w1_chain(int on);
/* Noise cancelling (analysis/RE_noise_cancel.md). The shell reports the jack: plug = Sony NC
 * earphones (`jack status se` reads 5pin), ambient_ok = Sony's ambient filter is on the player. */
/* Read the playlist files again (after the SD card mounts). Returns the count, -1 before the
 * library is open. */
int cinder_playlists_reload(void);
void cinder_set_nc_plug(int plug, int ambient_ok);
/* While the earphones are in: the `noise cancel mode` and `noise cancel headphone type` items to
 * write, NUL-terminated, n bytes each. 1 = written, 0 = no NC earphones (nothing written). */
int cinder_get_nc(char* mode, char* model, int n);
/* Call with 0 when the sound service kept ClearAudio+ off after being asked to switch it on: the
 * firmware has none (Walkman One), and the Sound screen's mode control drops that segment. */
void cinder_set_clearaudio_supported(int on);
/* Tone Control band gains, RAW HALF-DECIBELS (+-20 = +-10 dB), Sony order BASS/MIDDLE/TREBLE.
 * Writes up to 3 bytes into `out` and returns how many. Past +-20 the sound service ZEROES the
 * band instead of clamping it, so never widen this range without re-measuring. */
int  cinder_get_tone_bands(signed char *out);
/* DAC EQ band gains, RAW half-decibels in -24..=12 (-12..+6 dB), five of them in the order
 * `cinder-voltable eq` takes: bass shelf 100 Hz, 400 Hz, 1.5 kHz, 4 kHz, treble shelf 10 kHz. `out`
 * needs room for 5. Returns the count written, or 0 before the renderer is up. Stored values: hold
 * the EQ flat yourself while Source Direct is on. */
int  cinder_get_dac_eq(signed char *out);
/* Volume curve: 7 points (Sony's step 0..120 at volume 0, 20 ... 120) while the owner's curve is
 * in use, else 0. `out` needs room for 7. */
int  cinder_get_vol_curve(unsigned char *out);
/* Prev (dir < 0) / Next inside a file with a CUE sheet: the ms to seek to, or -1 to skip as usual. */
int  cinder_cue_skip(int dir);
/* 0: cinder-voltable is not installed. 1: it is (conf not read yet). 2: it is and
 * cinder_voltable.conf holds the owner's curve. 3: it is and the conf holds another curve, which
 * switches the UI's curve off. */
void cinder_set_vol_curve_available(int ok);
/* BT Receiver: 1 while the switch is on AND its page is still open. */
int  cinder_get_rx_on(void);
/* Receiver-only preference: 0 Auto, 1 prefer LDAC, 2 prefer AAC, 3 prefer SBC. */
int  cinder_get_rx_codec_pref(void);
/* BT Receiver status for the page: phase 1 waiting, 2 a device attached, 3 audio arriving; the rest
 * raw from BtPlayerService. `peer` may be NULL. */
void cinder_set_rx_status(int phase, const char *peer, unsigned codec, unsigned freq, unsigned bitrate);

/* ── FM radio ────────────────────────────────────────────────────────────────────────────────
 * The UI holds the frequency the user is looking at; the shell holds the radio. These keep the
 * two in step. Frequencies are kHz — the unit SetFrequency takes. */
int  cinder_fm_khz(void);            /* what the UI is showing */
int  cinder_fm_seek_dir(void);       /* -1 / +1, valid right after CINDER_ACT_FM_SEEK */
int  cinder_fm_playing(void);        /* did the user just switch it on or off? */
/* Push the tuner's ACTUAL frequency back to the UI. Call it for every step of a live seek so the
 * dial follows the sweep, and after any tune — SetFrequency rejects out-of-band values and keeps
 * the previous one, so the UI must show what the radio holds, not what it was asked for. */
void cinder_fm_report_khz(int khz);
void cinder_fm_report_playing(int on);
void cinder_fm_report_antenna(int present);
/* The live signal meter, straight off the chip's STATUS_RSSI register (cinder_tuner_signal()).
 * `rssi` < 0 = no register path, and the screen then draws no meter rather than one backed by
 * Sony's GetSignalLevel, which is a constant 1 at every frequency. `hw` says which route is live,
 * so the SCAN button can tell the user whether it will take a second or a minute. */
void cinder_fm_report_signal(int rssi, int stereo, int hw);
void cinder_fm_report_scan_progress(int pct);
/* Install the stations a scan found, best first (kHz). Clears the scanning state. */
void cinder_fm_report_stations(const int *khz, int n);
int  cinder_fm_bt_out(void);          /* did the user just ask for BT output? */
void cinder_fm_report_bt_out(int on);
int  cinder_fm_record(void);              /* start (1) / stop (0), valid after CINDER_ACT_FM_RECORD */
void cinder_fm_set_rec_available(int on); /* the recorder is installed: show REC */
void cinder_fm_report_rec(int secs);      /* seconds recorded, -1 when not recording */
/* Read the current UI volume as the raw 0..120 step level (the stock scale — 1:1 with ALSA card0
 * 'master volume'). Call after a CINDER_ACT_VOLUP/VOLDOWN action and write it to the mixer. */
int  cinder_get_volume(void);
/* Seed the UI volume from the device's real level (raw 0..120 steps), no HUD pop. Call at boot
 * after restoring the saved level (or reading the mixer), so Vol± nudges from the actual level. */
void cinder_set_volume(int level);
/* The headphone jack changed: line out (Settings ▸ Playback) ends. 1 = the UI lowered its level;
 * write it to the codec (apply_volume). */
int cinder_line_out_jack_change(void);
/* Settings ▸ Power ▸ Alarm: minutes after local midnight when on, -1 when off. */
int cinder_alarm_minutes(void);
/* The alarm's time has come; `audible` = anything is heard. The answer is the CINDER_ACT_* to carry
 * out (PLAYPAUSE, PLAY_INDEX or AMBIENT_CHANGED), 0 = none. v0.5 sets the alarm's volume before it
 * returns: write it first. */
int cinder_alarm_fired(int audible);
/* Once a second: 1 = the alarm's volume has just been put back; write the level. */
int cinder_alarm_watch(int audible);
/* Bottom-edge swipe UP opens the Shelf. Returns 1 if the UI took it, 0 if it declined (locked,
 * onboarding, or already open) — on 0 the shell should let the contact scroll as usual. */
int  cinder_shelf_swipe(void);
/* A vertical drag ended dy px down (negative = up): on Now Playing, open what Settings ▸ Swipe up /
 * Swipe down picked (#51). 1 = taken (do not fling); another value but 0 = taken, and an action
 * to carry out. */
int  cinder_np_swipe(int dy);
/* Top-edge pull DOWN opens the quick-settings panel — only when Settings ▸ Pull-down panel is on
 * (default OFF). Ask cinder_quick_pull_begin once per vertical contact, with its START point, before
 * the list drag: 0 = not ours, let the contact scroll as it always did. On 1 the contact is the
 * panel's; call cinder_quick_pull_open once the finger has travelled far enough (1 = opened). */
int  cinder_quick_pull_begin(int x, int y);
int  cinder_quick_pull_open(void);
/* Bluetooth debug log: is it switched on (1/0); and the shell stopped it at its size limit. */
int  cinder_get_bt_debug_log(void);
/* Bluetooth > Sound quality > "Turn off when idle" (1/0), polled once a second: the shell switches
 * the radio off after ten minutes with the screen off and nothing playing over Bluetooth. */
int  cinder_get_bt_idle_off(void);
void cinder_bt_debug_log_stopped(void);
/* Is the user's volume limit switched on? The CAP itself is Sony's (below); this is only the
 * on/off the Settings row owns. Persisted with the rest of the settings. */
int  cinder_get_volume_limit(void);
/* Sony's AVLS threshold for the CURRENT output device, in the same 0..120 units as the UI level,
 * or -1 if the service has no usable number. Implemented in cinder-audio/src/volume_shim.cpp, NOT
 * in Rust: it is a binder call into pst::services::volume::VolumeService.
 *
 * Cinder does its own clamping with this number rather than switching Sony's AVLS flag on, because
 * Sony enforces inside VolumeAdlerOut::SetVolume and Cinder writes the mixer directly — the flag
 * would change nothing we do. See analysis/RE_volume_service.md. */
int  cinder_volume_avls_threshold(void);
int  cinder_volume_avls_enabled(void);
/* Keep Sony's VolumeService's copy of the jack level in step with the mixer (volume_shim.cpp), or it
 * writes its own stale level back on the next wake or route change. 0 = taken, -1 = no answer. */
int  cinder_volume_service_set(int level);
/* Push the connected Bluetooth device's name into the UI (NULL or "" = nothing connected). Read it
 * from GetConnectInformation(vector<uint8_t>& addr, string& name). */
void cinder_set_bt_connected(const char* name);
/* Push the wall clock into the UI (UTC epoch seconds), from the ~1 Hz housekeeping. Shown on the
 * Settings > Date & time row; seeds the clock editor. Ignored while that editor is open. */
void cinder_set_clock_epoch(long long epoch);
/* The UTC epoch the clock editor wants written. Read after CINDER_ACT_CLOCK_SET. Always within the
 * range cinder-clock accepts (2001-01-01 .. 2038-01-01); see the action's note on 32-bit time_t. */
long long cinder_get_clock_epoch(void);
/* Paired-device list for the Devices screen. Call cinder_bt_paired_clear(), then _add() once per
 * device from GetPairedDeviceInfo — IN THE SAME ORDER the shell keeps its BD addresses, because the
 * UI hands back a row index and nothing else. `kind` may be NULL. connected != 0 marks the live link.
 * cinder_pending_bt_device() DRAINS the row index that came with the last CONNECT/FORGET action and
 * returns -1 when there is none (never replay a forget against whatever later occupies that row). */
void cinder_bt_paired_clear(void);
void cinder_bt_paired_add(const char* name, const char* kind, int connected);
int  cinder_pending_bt_device(void);
/* Discovered-device list for the Devices screen's FOUND section — same index-is-the-handle contract as
 * the paired list. Clear when a scan starts, then one _add per device the listener reports. */
void cinder_bt_found_clear(void);
void cinder_bt_found_add(const char* name, const char* kind);
/* Scan state: the shell reads it to know which way to drive SetSearchMode, and writes it when the
 * radio's own search window expires (the UI does not assume its tap stuck). */
/* Pairing prompt: kind 1 = numeric comparison (yes/no), 2 = passkey (display only), 3 = SSP request.
 * _clear() takes the panel down. */
void cinder_bt_prompt_set(int kind, const char* name, unsigned code);
void cinder_bt_prompt_clear(void);
int  cinder_get_bt_scanning(void);
void cinder_set_bt_scanning(int on);
/* Top of the Bluetooth volume scale (must match cinder_ui::overlay::BT_VOL_MAX). A step count, not
 * a mixer value: the shell maps it onto AVRCP's 0..127. Was 30 until 2026-08-11, which made one
 * press ~4.2 AVRCP units; 64 makes it ~2. */
#define CINDER_BT_VOL_MAX 127
/* Bluetooth output volume, a SEPARATE level on its own 0..30 AVRCP-step scale. `cinder_get_volume`
 * above stays the 3.5 mm codec level even while headphones are connected, so the two routes never
 * overwrite each other's setting. */
int  cinder_get_bt_volume(void);
void cinder_set_bt_volume(int level);
/* Which output the volume rocker drives: nonzero = Bluetooth, 0 = the 3.5 mm jack. The shell owns
 * this (only it can see the radio) and pushes it whenever the connection state changes. Setting it
 * moves neither level — it selects which one the next Vol± press adjusts and which one the HUD
 * shows. */
void cinder_set_bt_route(int on);
int  cinder_get_bt_route(void);
/* Does the visualiser want the analyzer streaming? 1 when it is enabled, Now Playing is showing,
 * and audio is actually playing. The shell polls this and starts/stops Sony's AudioAnalyzerService
 * to match, so the filter bank only runs while its output is visible. */
int  cinder_viz_wants_analyzer(void);
/* The Bluetooth fine-volume trim, in HALF-dB units, always <= 0. The shell ADDS this to every EQ
 * band before pushing the curve to the DSP: AVRCP's step on this hardware is ~2 dB and absolute
 * volume is inert (measured on two sinks), so a finer step is made at the source or not at all.
 * Poll it in housekeeping and re-apply the EQ when it changes; it is 0 unless the Bluetooth route
 * is active with fine volume switched on. */
int  cinder_get_bt_trim_half_db(void);
/* The analyzer settings the user picked on Settings ▸ Visualiser: the emit rate in Hz, and the
 * detector's averaging window in MILLISECONDS (0 = leave the service's own default). The shell
 * passes both to cinder_analyzer_start — converting the window to samples, because the sample rate
 * belongs to the stream and only the shell knows one — and restarts the stream when either
 * changes, since the service reads them at Start. */
int  cinder_viz_analyzer_rate_hz(void);
int  cinder_viz_analyzer_window_ms(void);
/* Is night theme active? (1/0). Call after a CINDER_ACT_THEME_CHANGED action (and at boot) to set
 * the panel backlight — night = minimal light. */
int  cinder_get_night(void);
/* Device-wide BT transmit codec preference (0 LDAC, 1 aptX HD, 2 aptX, 3 SBC) + LDAC quality tier
 * (0 Auto, 1 990, 2 660, 3 330). Read after a CINDER_ACT_BT_CODEC_CHANGED action (and at boot), then
 * apply via BtTransmitterService. The same values configure the USB-DAC→LDAC bridge. */
int  cinder_get_bt_codec(void);
int  cinder_get_bt_ldac_quality(void);
/* "Use Enhanced Mode" (1/0) — AVRCP absolute volume. Read after CINDER_ACT_BT_ENHANCED_CHANGED,
 * at boot, and after every reconnect (the radio does not carry it across a link), then hand it to
 * SetControlAbsoluteVolume(const bool&) (slot 31). */
int  cinder_get_bt_enhanced(void);
/* Push back what the CONNECTED sink can actually do: IsSupportedAbsoluteVolume() (slot 33).
 * Returns 1 if the Bluetooth screen changed and needs a repaint. */
int  cinder_set_bt_enhanced_supported(int on);
/* Did a queue flush become ready at the last track boundary? Clears on read. When it returns 1,
 * drain cinder_pending_play_* and hand the result to PlayerService exactly as for a normal play
 * request: the sequence is rebuilt with the track that just started at index 0, followed by the
 * user queue. Deferred to a boundary because a SetTrackSequence mid-track RESTARTS the sequence
 * (device-measured 2026-07-28: position 9000 -> 0 and playback stopped). */
int  cinder_take_queue_flush(void);
/* The shell has just started a sequence at `uri`: ReplayGain's gain for it goes in now. */
void cinder_replaygain_started(const char* uri);
int  cinder_queue_edit_refused(void);   /* 1 = held to the end of the song; 0 = issue it now */

/* Is the playing track the LAST entry of the sequence the shell handed PlayerService? The
 * queue-end signal repeat-all watches for (position pinned at the duration, playing 1 -> 0) is
 * the same shape a pause in the final seconds of ANY track makes; this is what tells them apart. */
int  cinder_on_last_track(void);
/* Build the sequence a repeat-all lap should play into cinder_pending_play_* (start index 0).
 * 1 = there is one, 0 = nothing to repeat. Prefer this to cinder_audio_restart_sequence(), which
 * replays the URI list the shim last issued — after a queue flush that is only the TAIL of the
 * context, so a lap would silently drop everything before the flush. */
int  cinder_repeat_all_prepare(void);
/* Repeat-one state (1/0) for CINDER_ACT_REPEAT_CHANGED. */
/* Repeat-ALL (1/0). No PlayerService primitive exists; the shell implements it by watching for the
 * queue boundary (position pinned at duration, playing 1 -> 0, URI unchanged) and re-issuing. */
int  cinder_get_repeat_all(void);
int  cinder_get_repeat_one(void);
/* The UI's panel-brightness level, 1..5 (never 0). Read after a CINDER_ACT_BRIGHTNESS_CHANGED
 * action and at boot, then map it onto the backlight node. Level 1 must stay READABLE — if the
 * lowest setting blanks the panel, the screen needed to turn it back up is unusable. */
int  cinder_get_brightness(void);
/* Idle screen-off timeout in SECONDS; 0 = disabled (the default). The shell owns the countdown
 * because only it sees every input event. Read after CINDER_ACT_SCREEN_OFF_CHANGED and at boot. */
int  cinder_get_screen_off_s(void);
/* Auto power-off in MINUTES (0 = off). Poll from the ~1 Hz housekeeping: when it is non-zero and
 * nothing is playing and there has been no input for that long, shut the device down. Distinct from
 * the screen-off timer, which only blanks the panel. */
int  cinder_get_auto_off_min(void);
/* L/R balance position, 0..=100 with 50 = centre (a continuous slider). Read after a
 * CINDER_ACT_BALANCE_CHANGED or CINDER_ACT_SOUND_CHANGED action and write the codec's
 * `l balance volume` / `r balance volume` (0..88 of ATTENUATION, in HALF-decibels): panning left
 * turns the RIGHT channel down, because the mixer only offers attenuation. */
int  cinder_get_balance(void);
/* MONO (accessibility): sum L and R into both channels (1/0). Read after CINDER_ACT_MONO_CHANGED
 * and at boot. The LDAC bridge applies it to the frames it pumps; nothing else on this device can
 * (see the action's note, and analysis/RE_mono_audio.md). */
int cinder_get_mono(void);
/* libcinder_mono.so is loaded in SoundServiceFw (1/0): mono then reaches the jack and Bluetooth, and
 * the Balance row says so. The shell reads the library's marker file and calls this on a change. */
void cinder_set_mono_shim(int on);
/* Soundscapes: returns the sound (soundscape.h's SS_*, 0 = off) and writes the two levels as
 * gains in thousandths, already through the UI's level curve: `*milli_alone` with nothing else
 * playing, `*milli_music` over the music. Either pointer may be NULL. */
int  cinder_get_ambient(int* milli_alone, int* milli_music);
/* Where the soundscape is going right now, for the Soundscapes page's strip:
 * 0 off, 1 over the music (the shim), 2 on its own through the jack, 3 on its own over Bluetooth,
 * 4 over Cinder's own stream (USB-DAC -> LDAC, FM -> Bluetooth), 5 silent because music is playing
 * and the shim is not loaded, 6 waiting for the output, 7 no output available. */
void cinder_set_ambient_route(int code);

/* Is USB-DAC mode engaged? (1/0). Read after a CINDER_ACT_USBDAC_LDAC action to start/stop the LDAC
 * bridge + switch the USB gadget to UAC, without disconnecting Bluetooth. */
/* Is the Bluetooth switch on? (1/0). Read after a CINDER_ACT_BT_TOGGLE action. */
int  cinder_get_bt_on(void);
/* Force the Bluetooth switch to match the radio's real state (from GetBtStatus). Sets state only,
   raises no action. Call at startup so the switch cannot claim the radio is on when it is not. */
void cinder_set_bt_on(int on);
/* Library search is an opt-in install component. Call with 1 at startup when the installer left
   /data/cinder/search_on; without it the Library header draws no search button. */
void cinder_set_search_enabled(int on);
/* SensMe channels are an opt-in install component. Call with 1 at startup when the installer left
   /data/cinder/sensme_on; without it the Menu has no SensMe row. The channel data itself is read
   at every library open either way. */
void cinder_set_sensme_enabled(int on);
/* The opt-in Preview component: show the Menu's Preview row (/data/cinder/preview_on). */
void cinder_set_preview_enabled(int on);
int  cinder_get_usb_dac(void);
/* Force the USB-DAC toggle to match the gadget's real mode (from sys.sony.config). Sets state
   only — raises no action, since the gadget is already there. Call at startup to stop Settings
   reporting the opposite of the hardware after a mode change made outside Cinder. */
void cinder_set_usb_dac(int on);
/* SOUND PROFILES PER OUTPUT (R5). A profile is one of the two A/B sound setups — the EQ, every
   effect on Sound and Sound > Advanced, the Tone Control bands and the balance — and each output
   (0 the jack, 1 Bluetooth, 2 USB-DAC) remembers which one it uses. The navigator swaps the live
   profile inside cinder_set_bt_route / cinder_set_usb_dac and on the USB-DAC switch; those are
   state pushes with no action code, so ask cinder_take_profile_apply() straight after each. It
   returns 1 ONCE when the live profile changed: re-apply the EQ and the effect chain exactly as
   for CINDER_ACT_SOUND_CHANGED. No new action ordinal: a profile picked by a TAP arrives as
   CINDER_ACT_SOUND_CHANGED. */
int  cinder_take_profile_apply(void);
/* Which output the live profile was chosen for (0/1/2 as above). For the shell's log line only. */
int  cinder_get_profile_output(void);
/* Publish the host's live USB stream format for the USB-DAC panel: rate in Hz, bit depth, channels
   (from Sony's stream_info_t, the three words GetStatus fills in). rate 0 = not streaming, which
   clears the panel back to its generic line. Sets state only, raises no action. */
void cinder_set_usb_dac_format(unsigned rate, unsigned bits, unsigned chans);

/* What is making the sound when it is not the library, once a second: Now Playing shows it and
 * the transport keys go to it. `playing` 0 while that source is paused. */
enum {
    CINDER_LIVE_NONE = 0, CINDER_LIVE_RADIO = 1, CINDER_LIVE_DLNA = 2, CINDER_LIVE_AIRPLAY = 3,
    CINDER_LIVE_FM = 4, CINDER_LIVE_RECEIVER = 5, CINDER_LIVE_USB_DAC = 6,
};
void cinder_set_live_source(int kind, int playing);
/* What an AirPlay sender says is playing (shairport-sync's metadata pipe): title, artist, album;
 * NULL or "" for none. Shown while CINDER_LIVE_AIRPLAY has the sound. */
void cinder_set_airplay_meta(const char* title, const char* artist, const char* album);
/* Its cover, JPEG or PNG bytes, decoded on the calling thread. NULL or len 0 = no cover. */
void cinder_set_airplay_art(const unsigned char* data, int len);
/* Where the sender's song is, in ms, as of this call (-1 = not said), and its length (0 = not
 * known); -1 and 0 together = a new session, nothing known. Now Playing counts on from here. */
void cinder_set_airplay_progress(long long pos_ms, long long dur_ms);
/* llusbdac: avail = module installed, loaded = in the kernel. get: 1 = engage loads it. */
void cinder_set_usb_dac_low_latency(int avail, int loaded);
int cinder_get_usb_dac_low_latency(void);
/* llusbdac's /proc/llusbdac line (state, rate, bits, frames, buffer, errors); NULL clears it. */
void cinder_set_usb_dac_ll_stats(const char* line);
/* Publish the codec A2DP actually negotiated (raw BtSoundCodec word from GetSoundStatus; 0 = not
   known). The UI shows a neutral label until the enumerators are tied to a real headphone. */
void cinder_set_bt_negotiated_codec(int raw);
/* What this boot's Bluetooth stack offers beyond Sony's four (the `bt-aac` component): aac = AAC,
   codec index 4; xq = SBC goes as SBC XQ. Sets state only. */
void cinder_set_bt_codecs(int aac, int xq);
/* Settings ▸ Hold locks the buttons: 1 = drop the side keys while Hold is on. */
int cinder_get_hold_buttons(void);
/* Settings ▸ Playback ▸ Play DSD natively: 1 = on. */
int cinder_get_dsd_native(void);
/* ^ the raw BtSoundCodec word from BtTransmitterService::GetSoundStatus (transmitter slot 26).
 * MEASURED 2026-08-17 on a live link, WH-1000XM4: 0x02 = LDAC, with the peer advertising
 * `ldac support:1` and neither aptX. It is SONY'S OWN ENUM, not the Bluetooth assigned-numbers
 * codec ID — 0x02 there is MPEG-2/4 AAC, which this is not. Other enumerators are still unmapped
 * and the UI renders them as raw hex rather than guessing. */
/* Read the Sound A/B compare state (1 = B/bypassed, 0 = A/active). Call after a
 * CINDER_ACT_SOUND_BYPASS action, then apply via cinder_effects_set_bypass. */
int  cinder_get_sound_bypass(void);
/* PREFERRED real-data path: feed Sony's already-FFT'd spectrum bands (the int vector from
 * AudioAnalyzerService::OnSpectrumUpdate) — no FFT cost on our side. `n` source bands are
 * resampled into the visualiser bars and auto-normalised. The analyzer shim calls this. */
void cinder_set_spectrum(const int *bands, int n);

#ifdef __cplusplus
}
#endif
#endif /* CINDER_H */
