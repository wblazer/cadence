#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define MEDIA_BIN "/usr/bin"
#define MOV_INPUT "-v", "error", "-max_alloc", "67108864", "-threads", "1", \
    "-f", "mov", "-protocol_whitelist", "fd", "-enable_drefs", "0", \
    "-use_absolute_path", "0", "-ignore_editlist", "0", "-i", "fd:"

struct movie {
    pid_t pid;
    int output;
    int64_t deadline;
};

static int64_t movie_time(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

static int reap(struct movie *m, int stop) {
    if (m->pid <= 0) return -1;
    int status;
    pid_t done;
    int64_t end = movie_time() + 6000;
    for (;;) {
        done = waitpid(m->pid, &status, WNOHANG);
        if (done < 0 && errno == EINTR) continue;
        if (done != 0) break;
        if (stop || movie_time() >= m->deadline || movie_time() >= end) {
            kill(m->pid, SIGKILL);
            do { done = waitpid(m->pid, &status, 0); } while (done < 0 && errno == EINTR);
            m->pid = 0;
            return -1;
        }
        poll(NULL, 0, 1);
    }
    m->pid = 0;
    return done > 0 && WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

static int limit(int resource, rlim_t size) {
    return setrlimit(resource, &(struct rlimit){size, size});
}

uint64_t cadence_imports_movie(int fd, uint64_t frames, uint64_t skip) {
    if (fd < 3 || lseek(fd, 0, SEEK_SET) != 0) return 0;
    char trim[96];
    snprintf(trim, sizeof trim, "atrim=start_sample=%llu:end_sample=%llu",
             (unsigned long long)skip, (unsigned long long)(skip + frames));
    char *const probe[] = {MEDIA_BIN "/ffprobe", MOV_INPUT, "-select_streams", "a:0",
        "-show_entries", "packet=pts:packet_side_data=skip_samples:stream=codec_name,channels,sample_rate,duration_ts,time_base",
        "-read_intervals", "%+#1",
        "-of", "json", NULL};
    char *const decode[] = {MEDIA_BIN "/ffmpeg", "-nostdin", "-xerror", "-flags2:a", "+skip_manual", MOV_INPUT,
        "-filter_threads", "1", "-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1",
        "-af", trim, "-c:a", "pcm_f32le", "-f", "f32le", "pipe:1", NULL};
    char *const *args = frames ? decode : probe;
    char *const environment[] = {"LC_ALL=C", NULL};
    if (access(args[0], X_OK)) return 0;
    struct movie *m = calloc(1, sizeof *m);
    if (!m) return 0;
    int pipefd[2];
    if (pipe2(pipefd, O_CLOEXEC)) { free(m); return 0; }
    pid_t parent = getpid();
    m->deadline = movie_time() + (frames ? 60000 : 6000);
    m->pid = fork();
    if (m->pid == 0) {
        if (prctl(PR_SET_PDEATHSIG, SIGKILL) || getppid() != parent ||
            prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)) _exit(126);
        int silent = open("/dev/null", O_WRONLY);
        if (silent < 0 || dup2(fd, 0) < 0 || dup2(pipefd[1], 1) < 0 ||
            dup2(silent, 2) < 0 || close_range(3, ~0u, 0)) _exit(126);
        if (limit(RLIMIT_CORE, 0) || limit(RLIMIT_FSIZE, 0) ||
            limit(RLIMIT_AS, 1536ull << 20) || limit(RLIMIT_CPU, frames ? 40 : 4)) _exit(126);
        sigset_t signals;
        sigemptyset(&signals);
        sigaddset(&signals, SIGALRM);
        struct sigaction action = { .sa_handler = SIG_DFL };
        if (sigaction(SIGALRM, &action, NULL) || sigprocmask(SIG_UNBLOCK, &signals, NULL)) _exit(126);
        alarm(frames ? 60 : 6);
        execve(args[0], args, environment);
        _exit(127);
    }
    close(pipefd[1]);
    if (m->pid < 0) { close(pipefd[0]); free(m); return 0; }
    m->output = pipefd[0];
    return (uintptr_t)m;
}

int64_t cadence_imports_movie_read(uint64_t handle, uint8_t *data, size_t bytes) {
    struct movie *m = (struct movie *)(uintptr_t)handle;
    if (m->pid <= 0) return 0;
    struct pollfd p = { .fd = m->output, .events = POLLIN };
    size_t used = 0;
    while (used < bytes) {
        int64_t left = m->deadline - movie_time();
        if (left <= 0) return -1;
        int ready = poll(&p, 1, left < 6000 ? (int)left : 6000);
        if (ready < 0 && errno == EINTR) continue;
        if (ready < 1) return -1;
        ssize_t n = read(m->output, data + used, bytes - used);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) return -1;
        if (!n) return reap(m, 0) == 0 ? (int64_t)used : -1;
        used += n;
    }
    return (int64_t)used;
}

void cadence_imports_movie_close(uint64_t handle) {
    struct movie *m = (struct movie *)(uintptr_t)handle;
    close(m->output);
    reap(m, 1);
    free(m);
}
