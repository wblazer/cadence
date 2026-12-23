#define _GNU_SOURCE
#include "packet.h"
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/seccomp.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

int cadence_plugins_prepare(void) {
    struct rlimit core = {0, 0}, as = {768 << 20, 768 << 20}, files = {192,192};
    if (syscall(SYS_close_range, 3u, ~0u, 0u) ||
        prctl(PR_SET_PDEATHSIG, SIGKILL) || getppid() == 1 ||
        prctl(PR_SET_DUMPABLE, 0) || prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) ||
        setrlimit(RLIMIT_CORE, &core) || setrlimit(RLIMIT_AS, &as) ||
        setrlimit(RLIMIT_NOFILE, &files) || chdir("/")) return -1;
    int type;
    socklen_t size = sizeof(type);
    if (getsockopt(0, SOL_SOCKET, SO_TYPE, &type, &size) || type != SOCK_SEQPACKET) return -1;
    if (environ && environ[0]) return -1;
    return syscall(SYS_landlock_create_ruleset, NULL, 0, LANDLOCK_CREATE_RULESET_VERSION);
}

static int runtime(int rules, const char *path) {
    int fd = open(path, O_PATH | O_CLOEXEC);
    if (fd < 0) return 0;
    struct stat st;
    if (fstat(fd, &st)) { close(fd); return -1; }
    struct landlock_path_beneath_attr rule = {
        .allowed_access = LANDLOCK_ACCESS_FS_READ_FILE |
            (S_ISDIR(st.st_mode) ? LANDLOCK_ACCESS_FS_READ_DIR : 0),
        .parent_fd = fd
    };
    int error = syscall(SYS_landlock_add_rule, rules, LANDLOCK_RULE_PATH_BENEATH, &rule, 0);
    close(fd);
    return error;
}

static int libraries(int rules) {
    const char *dirs[] = {"/usr/lib", "/usr/lib64", "/lib", "/lib64", "/etc/ld.so.cache"};
    for (size_t i = 0; i < sizeof dirs / sizeof *dirs; ++i)
        if (runtime(rules, dirs[i])) return -1;
    FILE *maps = fopen("/proc/self/maps", "re");
    if (!maps) return -1;
    char line[8192], prev[8192] = "";
    int error = 0;
    while (fgets(line, sizeof line, maps)) {
        char *p = strchr(line, '/');
        if (!p || strncmp(p, "/nix/store/", 11)) continue;
        char *last = strrchr(p, '/');
        if (!last || last < p + 4 || memcmp(last - 4, "/lib", 4)) continue;
        *last = 0;
        if (!strcmp(p, prev)) continue;
        if (runtime(rules, p)) { error = -1; break; }
        strcpy(prev, p);
    }
    fclose(maps);
    return error;
}

static int filter(int strict) {
    static const int common[] = {
        SYS_read, SYS_write, SYS_readv, SYS_writev, SYS_close, SYS_sendto, SYS_recvfrom,
        SYS_recvmsg, SYS_sendmsg, SYS_mmap, SYS_munmap, SYS_mprotect, SYS_brk, SYS_madvise,
        SYS_mremap, SYS_futex, SYS_getrandom, SYS_clock_gettime, SYS_clock_getres,
        SYS_gettimeofday, SYS_time, SYS_getpid, SYS_gettid, SYS_getuid, SYS_geteuid,
        SYS_getgid, SYS_getegid, SYS_uname, SYS_sysinfo, SYS_sched_yield, SYS_sched_getaffinity,
        SYS_sched_getparam, SYS_nanosleep, SYS_clock_nanosleep, SYS_rt_sigreturn,
        SYS_rt_sigaction, SYS_rt_sigprocmask, SYS_sigaltstack, SYS_openat, SYS_fstat,
        SYS_lseek, SYS_pread64, SYS_exit, SYS_exit_group
    };
    static const int extra[] = {
        SYS_getdents64, SYS_readlink, SYS_readlinkat, SYS_access, SYS_faccessat,
        SYS_statx, SYS_newfstatat
    };
    struct sock_filter code[16 + 2 * (sizeof common + sizeof extra) / sizeof(int)];
    unsigned n = 0;
#define EMIT(x) code[n++] = (struct sock_filter)x
#define LOAD(k) EMIT(BPF_STMT(BPF_LD | BPF_W | BPF_ABS, k))
#define RET(k) EMIT(BPF_STMT(BPF_RET | BPF_K, k))
#define ALLOW(k) do { EMIT(BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, k, 0, 1)); RET(SECCOMP_RET_ALLOW); } while (0)
    LOAD(offsetof(struct seccomp_data, arch));
    EMIT(BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0));
    RET(SECCOMP_RET_KILL_PROCESS);
    LOAD(offsetof(struct seccomp_data, nr));
    EMIT(BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_openat, 0, 3));
    LOAD(offsetof(struct seccomp_data, args[2]));
    EMIT(BPF_JUMP(BPF_JMP | BPF_JSET | BPF_K, O_PATH | O_WRONLY | O_RDWR | O_CREAT | O_TRUNC, 0, 1));
    RET(SECCOMP_RET_ERRNO | EPERM);
    LOAD(offsetof(struct seccomp_data, nr));
    for (size_t i = 0; i < sizeof common / sizeof *common; ++i) ALLOW(common[i]);
    if (!strict)
        for (size_t i = 0; i < sizeof extra / sizeof *extra; ++i) ALLOW(extra[i]);
    RET(SECCOMP_RET_ERRNO | EPERM);
    struct sock_fprog program = { .len = n, .filter = code };
    return prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program);
}

int cadence_plugins_restrict(int strict) {
    struct landlock_ruleset_attr attr = { .handled_access_fs = (1ULL << 15) - 1 };
    int fd = syscall(SYS_landlock_create_ruleset, &attr, sizeof(uint64_t), 0);
    if (fd < 0) return -1;
    if ((!strict && libraries(fd)) || syscall(SYS_landlock_restrict_self, fd, 0)) {
        close(fd);
        return -1;
    }
    close(fd);
    return filter(strict);
}

int cadence_plugins_recv(uint8_t *buf, size_t n) {
    return recv(0, buf, n, MSG_TRUNC);
}

int cadence_plugins_send(const uint8_t *buf, size_t n) {
    return send(0, buf, n, MSG_NOSIGNAL);
}

int cadence_plugins_block(double *time, size_t nt, float *audio, size_t na, int32_t *events, size_t ne) {
    if (nt != 8 || na != 512 || ne != 1024) return -1;
    PluginsPacket p;
    int n = recv(0, &p, sizeof p, MSG_TRUNC);
    if (n != sizeof p) return -1;
    memcpy(time, p.timing, sizeof p.timing);
    memcpy(audio, p.audio, sizeof p.audio);
    memcpy(events, p.events, sizeof p.events);
    return 0;
}

int cadence_plugins_output(double serial, const float *audio, size_t n) {
    PluginsReturn result = { .serial = serial };
    if (n != 512) return -1;
    memcpy(result.audio, audio, sizeof result.audio);
    return send(0, &result, sizeof result, MSG_NOSIGNAL) == sizeof result ? 0 : -1;
}
