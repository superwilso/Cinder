/* hook_test OUT.loas LINK_HZ SONG_HZ — libcinder_aac.so between stand-ins for Sony's two libraries, as
 * with headphones that refuse the song's rate (#73): the link says LINK_HZ, the song is SONG_HZ, and no
 * new codec config comes. Plays three seconds of a 1 kHz tone and checks that three seconds go out.
 * Then it pauses and plays on, as Sony's side reports it: the song's rate is refused again, and the
 * codec config that follows claims it all the same. Last, a new connection whose config is to be believed.
 *
 * One file, two builds: -DFAKE is the stand-in library, installed under both of Sony's names; the other
 * is the program, run with libcinder_aac.so preloaded (build.sh test). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef FAKE
uint8_t bt_a2dp_app[256];
void* bt_av_callbacks;
static FILE* fake_out;
static long fake_samples;

/* The program reaches the variables through these: naming them itself would give it its own copies. */
void** fake_callbacks(void) { return &bt_av_callbacks; }
int fake_open(const char* path)
{
    bt_a2dp_app[0x70] = 882 & 0xff;   /* the media payload limit */
    bt_a2dp_app[0x71] = 882 >> 8;
    return (fake_out = fopen(path, "wb")) != NULL;
}
long fake_sent(void) { const long n = fake_samples; fake_samples = 0; return n; }
void fake_close(void) { fclose(fake_out); }

int btmwAvBothIsSrc(void) { return 1; }
int btmwAvBothIsSnk(void) { return 0; }
int BtMwAvSrcRequestSetSoundStatus(unsigned r, int c, int b) { (void)r; (void)c; (void)b; return 0; }
void btmtk_a2dp_sep_default_setting_initialized(uint8_t* s, int n, char k) { (void)s; (void)n; (void)k; }
void btmtk_a2dp_send_activate_req(int a, int b) { (void)a; (void)b; }
void btmtk_a2dp_send_aac_enable_req(uint8_t on) { (void)on; }
void btmtk_a2dp_send_aptxHD_enable_req(uint8_t on) { (void)on; }
int btmtk_a2dp_stream_data_encoder_init(int c, int a, int b, int d, int e, int r, int m, int u)
{ (void)c; (void)a; (void)b; (void)d; (void)e; (void)r; (void)m; (void)u; return -1; }
void btmtk_a2dp_stream_data_encoder_deinit(int x) { (void)x; }
void btmtk_a2dp_send_audio_stream_data(void* d, unsigned n) { (void)d; (void)n; }
void btmtk_a2dp_request_avdtp_buffer_status(void) {}
void btmtk_a2dp_ldac_abr_proc(int s) { (void)s; }
/* A sync word in front makes a file any AAC decoder reads. */
void btmtk_a2dp_send_audio_encoded_stream_data(const void* d, size_t n, uint32_t step)
{
    const uint8_t loas[3] = {0x56, (uint8_t)(0xe0 | (n >> 8)), (uint8_t)n};
    fwrite(loas, 1, 3, fake_out);
    fwrite(d, 1, n, fake_out);
    fake_samples += step;
}
#else
#include <math.h>
void** fake_callbacks(void);
int fake_open(const char*);
long fake_sent(void);
void fake_close(void);
int BtMwAvSrcRequestSetSoundStatus(unsigned, int, int);
void btmtk_a2dp_send_activate_req(int, int);
int btmtk_a2dp_stream_data_encoder_init(int, int, int, int, int, int, int, int);
void btmtk_a2dp_stream_data_encoder_deinit(int);
void btmtk_a2dp_send_audio_stream_data(void*, unsigned);

static void connection(int state, void* addr) { (void)state; (void)addr; }
static void result(void* addr, int refused, int freq, int chan)
{ (void)addr; (void)refused; (void)freq; (void)chan; }
static void config(void* addr, uint8_t* cfg) { (void)addr; (void)cfg; }

/* Sony's three reports, through whatever now sits in its callback table. */
static void say_connected(void) { ((void (*)(int, void*))((void**)*fake_callbacks())[1])(4, NULL); }
static void say_refused(void) { ((void (*)(void*, int, int, int))((void**)*fake_callbacks())[3])(NULL, 1, 0, 0); }
static void say_config(int hz)
{
    uint8_t cfg[0x14] = {3, 0, 0, 0, 0x80, 0, hz == 48000 ? 0x08 : 0x10, 0, 1};
    ((void (*)(void*, uint8_t*))((void**)*fake_callbacks())[4])(NULL, cfg);
}

/* One stream of the song. Returns 0 when it goes out at the right speed for a link at `link` Hz. */
static int play(const char* what, int link, int song)
{
    enum { SECS = 3, CHUNK = 2048 };
    if (btmtk_a2dp_stream_data_encoder_init(1, 53, 0, 0, 0, link, 1, 882) != 0) return puts("no encoder"), 1;
    static int16_t pcm[CHUNK * 2];
    for (long i = 0; i < (long)song * SECS;) {
        int n = 0;
        for (; n < CHUNK && i < (long)song * SECS; n++, i++)
            pcm[n * 2] = pcm[n * 2 + 1] = (int16_t)(12000 * sin(2 * 3.14159265358979 * 1000 * i / song));
        btmtk_a2dp_send_audio_stream_data(pcm, (unsigned)n * 4);
    }
    btmtk_a2dp_stream_data_encoder_deinit(0);
    const double sent = (double)fake_sent() / link;
    /* Two frames may still be inside the encoder at the end. */
    const int ok = sent > SECS - 0.06 && sent < SECS + 0.03;
    printf("%s: link %d, song %d: %.3f s sent for %d s: %s\n", what, link, song, sent, SECS,
           ok ? "ok" : "WRONG SPEED");
    return !ok;
}

int main(int argc, char** argv)
{
    if (argc != 4 || !fake_open(argv[1])) return 2;
    const int link = atoi(argv[2]), song = atoi(argv[3]);
    static void* table[16];
    table[1] = (void*)connection;           /* libBtMw's own: a link's state, */
    table[3] = (void*)result;               /* what the headphones answered to a new rate, */
    table[4] = (void*)config;               /* and the codec config */
    *fake_callbacks() = table;
    btmtk_a2dp_send_activate_req(1, 0);
    say_connected();
    say_config(link);
    BtMwAvSrcRequestSetSoundStatus((unsigned)song, 2, 16);
    int bad = play("first play", link, song);

    BtMwAvSrcRequestSetSoundStatus((unsigned)song, 2, 16);
    if (link != song) say_refused();
    say_config(song);
    bad |= play("after a pause", link, song);

    say_connected();
    say_config(song);
    bad |= play("a new connection", song, song);
    fake_close();
    return bad;
}
#endif
