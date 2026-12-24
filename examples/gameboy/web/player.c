// Runs a Game Boy Advance ROM in a page: mGBA's own core, as in tools/gba.c, with nothing but what that takes.
#include <mgba/core/core.h>
#include <mgba/core/config.h>
#include <mgba/core/log.h>
#include <mgba/gba/core.h>
#include <mgba-util/vfs.h>
#include <emscripten.h>

enum { W = 240, H = 160, SAVED = 32768 };
static void quiet(struct mLogger* l, int category, enum mLogLevel level, const char* format, va_list args) { (void) l; (void) category; (void) level; (void) format; (void) args; }
static struct mLogger logger = { .log = quiet };
static color_t pixels[W * H];
static struct mCore* core;
/// The chip on the cartridge that keeps things while it's off. The page keeps this.
static unsigned char saved[SAVED];

EMSCRIPTEN_KEEPALIVE unsigned char* save(void) { return saved; }
EMSCRIPTEN_KEEPALIVE int save_size(void) { return SAVED; }
/// Starts a ROM, which has to stay where it is, with what's in `saved`.
EMSCRIPTEN_KEEPALIVE int start(void* rom, int size) {
    mLogSetDefaultLogger(&logger);
    core = GBACoreCreate();
    if (!core || !core->init(core)) return 0;
    mCoreInitConfig(core, NULL);
    core->setVideoBuffer(core, pixels, W);
    if (!core->loadROM(core, VFileFromMemory(rom, size)) || !core->loadSave(core, VFileFromMemory(saved, SAVED))) return 0;
    core->reset(core);
    return 1;
}
/// Goes on for one frame, a 59.7275th of a second, with these buttons down. A bit each, as in the console: A B select start right left up down R L.
EMSCRIPTEN_KEEPALIVE const color_t* frame(int buttons) {
    core->setKeys(core, buttons);
    core->runFrame(core);
    for (int i = 0; i < W * H; i++) pixels[i] |= 0xff000000;
    return pixels;
}
