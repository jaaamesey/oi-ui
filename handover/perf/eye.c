// Looks at the screen from outside: Xvfb keeps it in a file, and this reads a part of it 1000 times a second.
// Notes every new picture (when, and a hash of each of its rows), and every 1/60 s how long some threads have run.
// Usage: eye FILE X Y W H OUT [/proc/../schedstat ...]   Ends when its stdin closes.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <time.h>
#include <poll.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/stat.h>
static uint32_t be(const uint8_t *p) { return p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
int main(int n, char **a) {
  int f = open(a[1], O_RDONLY); struct stat s; fstat(f, &s);
  const uint8_t *m = mmap(0, s.st_size, PROT_READ, MAP_SHARED, f, 0);
  // An XWD file: how long the header is, where the line length is, how many colours come after it.
  uint32_t head = be(m), line = be(m + 48), colours = be(m + 76);
  const uint8_t *px = m + head + colours * 12;
  int x = atoi(a[2]), y = atoi(a[3]), w = atoi(a[4]), h = atoi(a[5]), threads = n - 7;
  FILE *out = fopen(a[6], "w");
  uint32_t *was = calloc(w * h, 4), *is = calloc(w * h, 4), *again = calloc(w * h, 4);
  #define LOOK(to) for (int r = 0; r < h; r++) memcpy(to + r * w, px + (size_t)(y + r) * line + x * 4, w * 4)
  struct pollfd in = { 0, POLLIN, 0 };
  double tick = now();
  for (int first = 1;;) {
    double t = now();
    if (threads && t >= tick) {
      tick += 1000.0 / 60; if (tick < t) tick = t + 1000.0 / 60;
      fprintf(out, "c %.3f", t);
      for (int i = 0; i < threads; i++) { char b[80] = "0"; int d = open(a[7 + i], O_RDONLY); if (d >= 0) { int k = read(d, b, 79); b[k > 0 ? k : 0] = 0; close(d); } fprintf(out, " %.3f", atof(b) / 1e6); }
      fputc('\n', out);
    }
    LOOK(is);
    if (first || memcmp(is, was, (size_t)w * h * 4)) {
      // It may be halfway through being put there.
      for (;;) { usleep(700); LOOK(again); if (!memcmp(is, again, (size_t)w * h * 4)) break; uint32_t *z = is; is = again; again = z; }
      fprintf(out, "f %.3f", t);
      for (int r = 0; r < h; r++) {
        uint32_t k = 2166136261u; int plain = 1;
        for (int i = 0; i < w; i++) { uint32_t v = is[r * w + i] & 0xffffff; k = (k ^ v) * 16777619u; k ^= k >> 15; plain &= v == (is[r * w] & 0xffffff); }
        fprintf(out, plain ? " -" : " %x", k);
      }
      fputc('\n', out);
      uint32_t *z = was; was = is; is = z; first = 0;
    }
    if (poll(&in, 1, 1)) break;
  }
  fclose(out);
}
