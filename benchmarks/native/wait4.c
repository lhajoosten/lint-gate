/* Linux only. Fork from a tiny process so CPython's resident set does not
 * become an artificial lower bound on wait4's child high-water mark. */
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static long long cpu_us(struct timeval value) {
    return value.tv_sec * 1000000LL + value.tv_usec;
}

int main(int argc, char **argv) {
    char *end = NULL;
    if (argc < 3) return 2;
    long stats = strtol(argv[1], &end, 10);
    if (*end || stats < 3 || stats > INT_MAX) return 2;
    struct timespec start, finish;
    struct rusage usage;
    int status;
    if (clock_gettime(CLOCK_MONOTONIC, &start)) return 2;
    pid_t pid = fork();
    if (pid == -1) return 2;
    if (!pid) {
        close((int)stats);
        execvp(argv[2], &argv[2]);
        perror("execvp");
        _exit(127);
    }
    pid_t result;
    do {
        result = wait4(pid, &status, 0, &usage);
    } while (result == -1 && errno == EINTR);
    if (result != pid || clock_gettime(CLOCK_MONOTONIC, &finish)) return 2;
    const long long wall_ns = (finish.tv_sec - start.tv_sec) * 1000000000LL
                            + finish.tv_nsec - start.tv_nsec;
    const int code = WIFEXITED(status) ? WEXITSTATUS(status) : -WTERMSIG(status);
    if (dprintf((int)stats, "%d %lld %lld %ld\n", code, wall_ns,
                cpu_us(usage.ru_utime) + cpu_us(usage.ru_stime),
                usage.ru_maxrss) < 0) return 2;
    return 0;
}
