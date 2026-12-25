/* shape_lib_test.c — libcinder_shape.so as the app uses it (test_shape_lib.sh runs it on the PC and
 * under qemu with the player's own glibc; both must print the same).
 * usage: shape_lib_test LIB ARABIC.ttf HEBREW.ttf DEVANAGARI.ttf */
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { const unsigned char* data; size_t len; } Face;
typedef struct { uint32_t at, id; int32_t advance, dx, dy; uint8_t font; } Glyph;
typedef int (*shape_fn)(const char*, size_t, const unsigned char*, size_t, const Face*, size_t, Glyph*, size_t,
                        unsigned char*);

static Face read_face(const char* path) {
    Face f = {0, 0};
    FILE* in = fopen(path, "rb");
    unsigned char* b = malloc(1 << 20);
    if (!in || !b) { printf("cannot read %s\n", path); exit(2); }
    f.len = fread(b, 1, 1 << 20, in);
    f.data = b;
    fclose(in);
    return f;
}

static const char* LINES[] = {
    "السلام عليكم (Live) 2011", "שלום עולם", "हिन्दी क्षत्रिय", "Live in תל אביב", "plain Latin",
};

int main(int argc, char** argv) {
    void* lib = argc == 5 ? dlopen(argv[1], RTLD_NOW | RTLD_LOCAL) : 0;
    if (!lib) { printf("dlopen: %s\n", argc == 5 ? dlerror() : "usage"); return 2; }
    shape_fn shape = (shape_fn)dlsym(lib, "cinder_shape");
    if (!shape) { printf("no cinder_shape\n"); return 2; }
    int (*boom)(int) = (int (*)(int))dlsym(lib, "cinder_shape_panic_test");
    if (boom)
        for (int i = 0; i < 3; i++) printf("panic caught: %d\n", boom(i * 5));
    Face faces[3];
    for (int i = 0; i < 3; i++) faces[i] = read_face(argv[2 + i]);
    for (size_t l = 0; l < sizeof LINES / sizeof *LINES; l++) {
        const unsigned char* s = (const unsigned char*)LINES[l];
        unsigned char font_of[256], rtl = 9;
        size_t chars = 0;
        for (const unsigned char* p = s; *p; p++) {
            if ((*p & 0xc0) == 0x80) continue;
            uint32_t c = *p < 0x80 ? *p : *p < 0xe0 ? (*p & 31u) << 6 | (p[1] & 63u)
                                                    : (*p & 15u) << 12 | (p[1] & 63u) << 6 | (p[2] & 63u);
            font_of[chars++] = c >= 0x600 && c < 0x700 ? 0 : c >= 0x590 && c < 0x600 ? 1
                             : c >= 0x900 && c < 0x980 ? 2 : 0xff;
        }
        Glyph out[512];
        int n = shape(LINES[l], strlen(LINES[l]), font_of, chars, faces, 3, out, 512, &rtl);
        printf("line %zu: %d glyphs, rtl %d\n", l, n, rtl);
        for (int i = 0; i < n; i++)
            printf(" %u:%u/%u%+d,%d,%d", out[i].at, out[i].font, out[i].id, out[i].advance, out[i].dx, out[i].dy);
        printf("\n");
        if (n > 0 && shape(LINES[l], strlen(LINES[l]), font_of, chars, faces, 3, out, (size_t)n - 1, &rtl) != -1)
            printf("FAIL: wrote past its room\n");
    }
    static const char bad[] = "\xff\xfe";
    unsigned char none[2] = {0xff, 0xff}, rtl;
    Glyph g[4];
    printf("not UTF-8: %d\n", shape(bad, 2, none, 2, faces, 3, g, 4, &rtl));
    Face junk = {(const unsigned char*)"not a font at all", 17};
    printf("not a font: %d\n", shape("ab", 2, (const unsigned char*)"\0\0", 2, &junk, 1, g, 4, &rtl));
    return 0;
}
