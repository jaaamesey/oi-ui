// Has a whole process run only 1/RATE of the time, in turns of a few ms, as if the processor were that much slower.
// Each pause is as long as the turn before really was. Ends, and lets go, when its stdin closes.
#include <signal.h>
#include <stdlib.h>
#include <stdio.h>
#include <time.h>
#include <poll.h>
#include <sys/prctl.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
static void until(double ms) { struct timespec t = { ms / 1e3, (ms - (long)(ms / 1e3) * 1e3) * 1e6 }; clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &t, 0); }
int main(int n, char **a) {
  int p = atoi(a[1]); double rate = atof(a[2]), on = now(), ran = 0, from = on; prctl(PR_SET_TIMERSLACK, 1000);
  struct pollfd in = { 0, POLLIN, 0 };
  while (!poll(&in, 1, 0)) {
    until(on + 0.6);
    kill(p, SIGSTOP); double off = now(); ran += off - on;
    until(off + (off - on) * (rate - 1));
    on = now(); if (kill(p, SIGCONT)) break;
  }
  kill(p, SIGCONT);
  fprintf(stderr, "");
}
