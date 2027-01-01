// Where threads are when they work: stops each every few ms and looks which library its instruction is in. Usage: pc PID MS
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <dirent.h>
#include <unistd.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
#include <sys/user.h>
struct M { unsigned long a, b; char n[40]; } m[20000]; int nm;
struct T { int t, k, on; char c[40]; struct { char n[40]; int k; } in[12]; } th[400];
int main(int n, char **a) {
  char p[200], l[1000]; sprintf(p, "/proc/%s/maps", a[1]); FILE *f = fopen(p, "r");
  while (fgets(l, 1000, f)) { char pr[8], path[500] = ""; if (sscanf(l, "%lx-%lx %7s %*s %*s %*s %499s", &m[nm].a, &m[nm].b, pr, path) >= 3 && pr[2] == 'x') { char *s = strrchr(path, '/'); snprintf(m[nm++].n, 40, "%.39s", *path ? (s ? s + 1 : path) : "made-at-run-time"); } }
  fclose(f); int nt = 0; sprintf(p, "/proc/%s/task", a[1]); DIR *d = opendir(p); struct dirent *e;
  while ((e = readdir(d))) { int t = atoi(e->d_name); if (!t || ptrace(PTRACE_SEIZE, t, 0, 0)) continue; th[nt].t = t; sprintf(p, "/proc/%s/task/%d/comm", a[1], t); f = fopen(p, "r"); if (f) { fgets(th[nt].c, 40, f); th[nt].c[strcspn(th[nt].c, "\n")] = 0; fclose(f); } nt++; }
  for (int r = 0; r < atoi(a[2]) / 4; r++) { usleep(4000); for (int i = 0; i < nt; i++) {
    char s = 0; sprintf(p, "/proc/%s/task/%d/stat", a[1], th[i].t); f = fopen(p, "r"); if (!f) continue; fgets(l, 1000, f); fclose(f); s = strrchr(l, ')')[2];
    if (s != 'R') continue;
    if (ptrace(PTRACE_INTERRUPT, th[i].t, 0, 0)) continue; int st; waitpid(th[i].t, &st, __WALL); struct user_regs_struct g;
    if (!ptrace(PTRACE_GETREGS, th[i].t, 0, &g)) { const char *w = "?"; for (int k = 0; k < nm; k++) if (g.rip >= m[k].a && g.rip < m[k].b) w = m[k].n; th[i].k++; int j = 0; while (j < 11 && th[i].in[j].k && strcmp(th[i].in[j].n, w)) j++; strcpy(th[i].in[j].n, w); th[i].in[j].k++; }
    ptrace(PTRACE_CONT, th[i].t, 0, 0); } }
  for (int i = 0; i < nt; i++) if (th[i].k > 2) { printf("  %-16s +%d working %d times:", th[i].c, th[i].t - atoi(a[1]), th[i].k); for (int j = 0; j < 12 && th[i].in[j].k; j++) printf(" %s %d", th[i].in[j].n, th[i].in[j].k); puts(""); }
}
