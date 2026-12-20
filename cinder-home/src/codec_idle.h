// codec_idle.h — the once-a-second decision to put the DAC/amp to standby, and to wake it again.
// Moved out of main.cpp's housekeeping (12-20); the write itself is off the render thread (codec_standby.h).
// Included from main.cpp after everything it reads: Audible, g_screen_on, g_jack_last, g_nc_on, g_codec.
#pragma once

// Put the DAC to sleep once the device has been genuinely idle for a while.
//
// MEASURED 2026-09-03: with the screen off, Bluetooth off, nothing in the headphone
// jack and no PCM substream open anywhere, the CXD3778GF was still fully awake —
// blocks on, three clock-enable registers non-zero, oscillator running, charge pump up
// and the S-Master single-ended path selected. That is the headphone amplifier powered
// to drive an empty jack, for as long as the device is switched on.
//
// Sony's driver implements standby properly: writing the control drops the chip so far
// that regmon cannot read it over I2C at all. The audio path CLEARS standby by itself
// when a PCM is opened, which is what makes this safe — the worst case is the wake
// latency of the next track, which the driver already pays on the first play after
// boot. What nothing does is put it back, and the kernel early-suspend hook the driver
// also registers never fires because nothing on this system drives that chain.
//
// The 30 s grace matters: pausing between tracks must not power the amp down and back
// up. (Bluetooth playback, where the codec is not in the path, sleeps it after 3 s —
// see `codec_idle` below; the first cut left it awake there.)
//
// Not guarded: it is two ioctls on a character device, no Sony IPC and no service that
// can hang, written on its own thread (codec_standby.h). It also latches, so a device
// sitting idle costs one write, not one a second.
static void codec_idle_tick(const Audible& src) {
    static int  idle_secs = 0;
    static bool we_slept  = false;
    // THE CODEC IS ONLY IN THE PATH FOR THE 3.5 mm JACK. On a Bluetooth link the audio
    // leaves over A2DP and the CXD3778GF is driving nothing whatsoever — so "playing"
    // is not a reason to keep the headphone amplifier powered. The first cut of this
    // standby deliberately kept the codec awake on BT anyway ("being conservative in
    // the first cut is worth more than the extra saving"); that caution has now been
    // paid for and the case is worth taking, because screen-off BT playback for hours
    // is one of the two ways this device is actually used.
    //
    // `cinder_get_bt_route()` is `g_bt_have_name`, i.e. a peer that is linked AND whose
    // name we have read back — not merely a radio that claims to be up. That
    // distinction matters here: GetBtStatus alone has reported a connection with no
    // peer on this device before.
    //
    // Safe on a mid-track disconnect: the fallback to the jack opens the local PCM, and
    // Sony's driver clears standby on PCM open by itself — the same property that makes
    // the whole standby safe in the first place.
    //
    // NOTE this deliberately does NOT feed soc_suspend_tick below. Early suspend during
    // BT playback would put the SoC's idle path in a different state while the CPU is
    // still feeding an A2DP stream, and that is a separate experiment with a separate
    // failure mode. The codec is in the path or it is not; the SoC keeps its old rule.
    // The radio and the receiver come IN through the codec, and USB-DAC to the jack goes
    // out through it, so for those the Bluetooth route is no reason to power it down:
    // only library music and a soundscape leave the codec out of the path on Bluetooth.
    // (USB-DAC -> LDAC does too, but a PCM open wakes the codec and a standby written
    // under a stream is the fault this fixes, so it errs toward leaving it on.)
    HK_MARK();
    const bool on_bt = cinder_get_bt_route() != 0;
    // Internet radio, DLNA and AirPlay (`net`) play on the jack through it too: left out,
    // a dark screen put the DAC and amp to standby 30 s into an AirPlay song (11-23).
    const bool codec_in_path = src.radio || src.receiver || src.usb_dac
                               || ((src.library || src.ambient || src.net) && !on_bt);
    // ON BLUETOOTH THE SCREEN HAS NOTHING TO DO WITH IT (2026-10-05). This used to
    // wait for a dark screen whatever the route, and every time the screen lit the
    // codec was woken again: in the owner's log of a walk with headphones on, the
    // DAC and the headphone amplifier were put to standby nine times in twenty
    // minutes and were awake for most of the first eleven, driving an empty jack.
    // When the codec is not in the path it is not in the path with the screen on.
    // Nor with the jack EMPTY (11-22): the screen lighting was waking the DAC and amp to
    // drive nothing, a 0.7 s driver wake each time. A plug-in or a Play wakes it.
    const bool codec_idle = !codec_in_path && (!g_screen_on || on_bt || g_jack_last == 0);
    // 3 s ON BLUETOOTH, NOT 30. The 30 s is for the jack, where a pause between tracks
    // must not switch the amp off and on; on Bluetooth the codec is not in the path. And
    // it has to land before stage 1 (5 s): the driver ignores the standby control during
    // early suspend, so a codec awake when stage 1 began stayed awake until the screen
    // next lit — the whole of a 3-minute LDAC run, measured 11-10 (a link repair had
    // woken it 16 s before stage 1).
    HK_MARK();
    // The answer to a standby asked on an earlier tick: only a standby that landed counts.
    static bool said_refused = false;
    switch (g_codec.take_slept()) {
        case 1:
            we_slept = true;
            said_refused = false;
            clog_(on_bt
                  ? "codec: on Bluetooth 3 s -> DAC/amp to standby (not in the path)"
                  : "codec: idle 30 s -> DAC/amp to standby (a PCM open wakes it)");
            break;
        case -1:
            if (!said_refused) {
                said_refused = true;
                clog_("codec: the driver refused standby -> trying again each second");
            }
            break;
        default: break;
    }
    if (codec_idle) {
        if (idle_secs < 100000) ++idle_secs;
        // While a write runs this asks nothing, and asks again next second.
        if (!we_slept && idle_secs >= (on_bt ? 3 : 30) && !g_nc_on) g_codec.start(1);
    } else {
        idle_secs = 0;
        // Only if WE put it there. The driver wakes the codec on PCM open, so this is
        // belt-and-braces for the paths that do not open the local PCM at all — and it
        // costs one ioctl on the transition out of idle, not per tick. A standby that
        // landed just as music began is undone here too, a second later at most.
        // A write already running is Play's wake (a standby only starts when !we_slept): it
        // counts as ours, or this asked for a second wake the moment that one ended (12-20).
        if (we_slept && (g_codec.busy() || g_codec.start(0))) we_slept = false;
    }
}
