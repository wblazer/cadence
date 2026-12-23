#define _GNU_SOURCE
#include "../packet.h"
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <spawn.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

typedef struct Channel {
    int fd;
    pid_t pid;
    int64_t deadline;
    uint64_t track, delay;
    _Atomic uint64_t missed;
    _Atomic int failed;
    struct Channel *next;
} Channel;

typedef struct Record {
    uint8_t id[64];
    size_t len;
    struct Record *next;
    uint8_t data[];
} Record;

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static Record *records;
static Channel *live;
static _Atomic int workers;

void cadence_plugins_clear(void) {
    pthread_mutex_lock(&lock);
    while (records) {
        Record *r = records;
        records = r->next;
        free(r);
    }
    for (Channel *c = live; c; c = c->next) {
        atomic_store(&c->failed, 1);
        shutdown(c->fd, SHUT_RDWR);
        kill(c->pid, SIGKILL);
    }
    pthread_mutex_unlock(&lock);
}

int cadence_plugins_register(const uint8_t *id, size_t n, const uint8_t *data, size_t len) {
    if (n != 64 || !len || len > 32768) return -1;
    Record *r = malloc(sizeof *r + len);
    if (!r) return -1;
    memcpy(r->id, id, n);
    memcpy(r->data, data, len);
    r->len = len;
    pthread_mutex_lock(&lock);
    r->next = records;
    records = r;
    pthread_mutex_unlock(&lock);
    return 0;
}

int cadence_audio_plugins_lookup(const uint8_t *id, size_t n, uint8_t *dst, size_t cap) {
    if (n != 64) return -1;
    int len = -1;
    pthread_mutex_lock(&lock);
    for (Record *r = records; r; r = r->next) {
        if (r->len <= cap && !memcmp(r->id,id,n)) {
            memcpy(dst,r->data,r->len);
            len = r->len;
            break;
        }
    }
    pthread_mutex_unlock(&lock);
    return len;
}

void cadence_audio_plugins_watch(uint64_t handle, uint64_t track, uint64_t delay) {
    Channel *c = (Channel *)handle;
    pthread_mutex_lock(&lock);
    c->track = track;
    c->delay = delay;
    c->next = live;
    live = c;
    pthread_mutex_unlock(&lock);
}

void cadence_audio_plugins_report(uint64_t handle, uint64_t missed, int failed) {
    Channel *c = (Channel *)handle;
    atomic_store(&c->missed, missed);
    if (failed && !atomic_exchange(&c->failed,1)) kill(c->pid,SIGKILL);
}

int cadence_plugins_health(uint64_t track, uint64_t *out, size_t n) {
    if (!track || n != 2) return 0;
    int found = 0;
    pthread_mutex_lock(&lock);
    for (Channel *c = live; c; c = c->next) {
        if (c->track != track) continue;
        out[0] = c->delay;
        out[1] = atomic_load(&c->missed);
        found = atomic_load(&c->failed) ? -1 : 1;
        break;
    }
    pthread_mutex_unlock(&lock);
    return found;
}

static int64_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int wait_io(Channel *c, short events) {
    struct pollfd desc = { .fd = c->fd, .events = events };
    for (;;) {
        int64_t left = c->deadline - now();
        if (left <= 0) return 0;
        int result = poll(&desc, 1, left);
        if (result < 0 && errno == EINTR) continue;
        return result > 0 && (desc.revents & events);
    }
}

int cadence_plugins_landlock(void) {
    return syscall(SYS_landlock_create_ruleset, NULL, 0, 1);
}

void cadence_plugins_stop(uint64_t handle) {
    Channel *c = (Channel *)handle;
    if (!c) return;
    pthread_mutex_lock(&lock);
    Channel **p = &live;
    while (*p && *p != c) p = &(*p)->next;
    if (*p) *p = c->next;
    pthread_mutex_unlock(&lock);
    close(c->fd);
    if (c->pid > 0) {
        if (!waitpid(c->pid, NULL, WNOHANG)) {
            kill(c->pid, SIGKILL);
            while (waitpid(c->pid, NULL, 0) < 0 && errno == EINTR) {}
        }
    }
    free(c);
    atomic_fetch_sub(&workers,1);
}

uint64_t cadence_plugins_start_bounded(const uint8_t *data, size_t n, uint64_t timeout_ms) {
    if (!timeout_ms || timeout_ms > 6000 || !n || n > 33554432 || cadence_plugins_landlock() < 3) return 0;
    int64_t deadline = now() + timeout_ms;
    char path[PATH_MAX];
    ssize_t len = readlink("/proc/self/exe", path, sizeof(path)-1);
    if (len <= 0 || len >= (ssize_t)sizeof(path)-1) return 0;
    path[len] = 0;
    char *tail = strrchr(path, '/');
    if (!tail || (size_t)(tail - path) + sizeof("/cadence-plugin-worker") > sizeof(path)) return 0;
    strcpy(tail, "/cadence-plugin-worker");
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, sv)) return 0;
    Channel *c = calloc(1, sizeof *c);
    if (!c || sv[0] < 3 || sv[1] < 3 || atomic_fetch_add(&workers,1) >= 64) {
        if (c && sv[0] >= 3 && sv[1] >= 3) atomic_fetch_sub(&workers,1);
        close(sv[0]); close(sv[1]); free(c);
        return 0;
    }
    c->fd = sv[0];
    c->deadline = deadline;
    posix_spawn_file_actions_t a;
    if (posix_spawn_file_actions_init(&a)) goto failed;
    char *argv[] = {path, NULL}, *env[] = {NULL};
    int error = posix_spawn_file_actions_adddup2(&a, sv[1], 0) ||
        posix_spawn_file_actions_addopen(&a, 1, "/dev/null", O_WRONLY, 0) ||
        posix_spawn_file_actions_adddup2(&a, 1, 2) ||
        posix_spawn_file_actions_addclosefrom_np(&a, 3) ||
        posix_spawn(&c->pid, path, &a, NULL, argv, env);
    posix_spawn_file_actions_destroy(&a);
    if (error) goto failed;
    close(sv[1]); sv[1] = -1;
    for (size_t off = 0; off <= n; off += 16384) {
        size_t chunk = n-off < 16384 ? n-off : 16384;
        if (!wait_io(c, POLLOUT) ||
            send(c->fd, data+off, chunk, MSG_NOSIGNAL | MSG_DONTWAIT) != (ssize_t)chunk) goto failed;
    }
    return (uintptr_t)c;
failed:
    if (sv[1] >= 0) close(sv[1]);
    cadence_plugins_stop((uintptr_t)c);
    return 0;
}

uint64_t cadence_plugins_start(const uint8_t *data, size_t n) {
    return cadence_plugins_start_bounded(data, n, 6000);
}

int cadence_plugins_reply(uint64_t handle, uint8_t *data, size_t n) {
    Channel *c = (Channel *)handle;
    if (!c || !wait_io(c, POLLIN)) return -1;
    return recv(c->fd, data, n, MSG_DONTWAIT | MSG_TRUNC);
}

int cadence_audio_plugins_send(uint64_t handle, int offline, const double *time, size_t nt,
                               const float *audio, size_t na, const int32_t *events, size_t ne) {
    Channel *c = (Channel *)handle;
    if (!c || nt != 8 || na != 512 || ne != 1024) return -1;
    PluginsPacket p;
    memcpy(p.timing, time, sizeof p.timing);
    memcpy(p.audio, audio, sizeof p.audio);
    memcpy(p.events, events, sizeof p.events);
    if (offline) {
        c->deadline = now()+750;
        if (!wait_io(c, POLLOUT)) return -1;
    }
    int n = send(c->fd, &p, sizeof p, MSG_DONTWAIT | MSG_NOSIGNAL);
    if (n == sizeof p) return 1;
    return n < 0 && errno == EAGAIN && !offline ? 0 : -1;
}

int cadence_audio_plugins_recv(uint64_t handle, int offline, double *serial, size_t ns,
                               float *audio, size_t na) {
    Channel *c = (Channel *)handle;
    if (!c || ns != 1 || na != 512) return -1;
    PluginsReturn r;
    if (offline && !wait_io(c, POLLIN)) return -1;
    int n = recv(c->fd, &r, sizeof r, MSG_DONTWAIT | MSG_TRUNC);
    if (n < 0 && errno == EAGAIN && !offline) return 0;
    if (n != sizeof r) return -1;
    *serial = r.serial;
    memcpy(audio,r.audio,sizeof r.audio);
    return 1;
}
