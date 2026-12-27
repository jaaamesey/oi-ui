// Runs a Game Boy ROM, of either kind, with no window: `gba ROM [SAVE] COMMAND..`. It's mGBA's own core, so apt has all it takes:
//   apt install libmgba-dev && cc -O2 -o target/gba tools/gba.c -lmgba
// Commands: `wait FRAMES`, `press BUTTONS` with some time after each (A B L R, S for start, s for select, < > ^ v),
// `down BUTTON` which holds it until `down ''`, `shot FILE.ppm`, `registers`, and `profile FILE`, which from there on writes
// where the processor is every so often, and what it logs, and `profile -`, which stops that.
#include <mgba/flags.h>
#include <mgba/core/core.h>
#include <mgba/core/config.h>
#include <mgba/core/log.h>
#include <mgba/core/timing.h>
#include <mgba-util/vfs.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static FILE* profile;
static void say(struct mLogger* l, int category, enum mLogLevel level, const char* format, va_list args) {
    const char* of = mLogCategoryId(category);
    if (level > mLOG_WARN && strcmp(of, "gba.debug")) return;
    va_list again;
    va_copy(again, args);
    fprintf(stderr, "[%s] ", of); vfprintf(stderr, format, args); fputc('\n', stderr);
    // In between, so that what it says of a frame tells which of these were in it.
    if (profile) { fputs("# ", profile); vfprintf(profile, format, again); fputc('\n', profile); }
    va_end(again);
}
static struct mLogger logger = { .log = say };
static color_t pixels[256 * 256];

static int gba;
// Goes on for some frames. With `profile`, that notes down where the processor is every so often, and who called that.
static void run(struct mCore* c, int frames) {
    if (!profile) { while (frames-- > 0) c->runFrame(c); return; }
    uint32_t end = c->frameCounter(c) + frames;
    int32_t last = mTimingCurrentTime(c->timing);
    while (c->frameCounter(c) < end) {
        c->step(c);
        // By time and not by steps, as what's in the cartridge takes several times as long as what isn't.
        int32_t now = mTimingCurrentTime(c->timing);
        if (now - last < 997) continue;
        last = now;
        uint32_t pc = 0, lr = 0, at = 0;
        c->readRegister(c, "pc", &pc);
        fprintf(profile, "%x", pc);
        if (gba) {
            c->readRegister(c, "lr", &lr);
            c->readRegister(c, "r7", &at);
            fprintf(profile, " %x", lr);
            // The chain of frame pointers, if it was built with those.
            for (int i = 0; i < 90 && (at >> 24 == 2 || at >> 24 == 3) && at % 4 == 0; i++) { fprintf(profile, " %x", c->busRead32(c, at + 4)); at = c->busRead32(c, at); }
        }
        fputc('\n', profile);
    }
}

int main(int n, char** a) {
    mLogSetDefaultLogger(&logger);
    struct mCore* c = mCoreFind(a[1]);
    if (!c) { fprintf(stderr, "not a ROM: %s\n", a[1]); return 1; }
    c->init(c);
    mCoreInitConfig(c, NULL);
    unsigned w, h;
    c->desiredVideoDimensions(c, &w, &h);
    c->setVideoBuffer(c, pixels, 256);
    if (!mCoreLoadFile(c, a[1])) return 1;
    int i = 2;
    if (n > 2 && strstr(a[2], ".sav")) { mCoreLoadSaveFile(c, a[2], false); i++; }
    c->reset(c);
    c->desiredVideoDimensions(c, &w, &h);
    gba = c->platform(c) == mPLATFORM_GBA;
    for (; i < n; i++) {
        if (!strcmp(a[i], "wait")) { run(c, atoi(a[++i])); }
        else if (!strcmp(a[i], "press")) for (const char* b = a[++i]; *b; b++) {
            const char* at = strchr("ABsS><^vRL", *b);
            if (!at) continue;
            c->setKeys(c, 1 << (at - "ABsS><^vRL"));
            run(c, 6);
            c->setKeys(c, 0);
            run(c, 60);
        }
        else if (!strcmp(a[i], "down")) { const char* at = strchr("ABsS><^vRL", *a[++i]); c->setKeys(c, *a[i] && at ? 1 << (at - "ABsS><^vRL") : 0); }
        else if (!strcmp(a[i], "shot")) {
            FILE* f = fopen(a[++i], "wb");
            fprintf(f, "P6 %u %u 255\n", w, h);
            for (unsigned y = 0; y < h; y++) for (unsigned x = 0; x < w; x++) fwrite(&pixels[y * 256 + x], 1, 3, f);
            fclose(f);
        }
        else if (!strcmp(a[i], "profile")) { if (profile) fclose(profile); profile = strcmp(a[++i], "-") ? fopen(a[i], "w") : NULL; }
        else if (!strcmp(a[i], "registers")) for (int r = 0; r < 16; r++) { const char* names[] = { "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc" }; uint32_t v = 0; if (c->readRegister(c, names[r], &v)) printf("%s %x\n", names[r], v); }
        else { fprintf(stderr, "no command %s\n", a[i]); return 1; }
    }
    c->deinit(c);
    return 0;
}
