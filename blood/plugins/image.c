#define _GNU_SOURCE
#include <fcntl.h>
#include <limits.h>
#include <openssl/evp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

int cadence_plugins_realpath(const uint8_t *path, size_t n, uint8_t *out, size_t cap) {
    if (!n || n >= PATH_MAX || path[0] != '/' || memchr(path, 0, n)) return 0;
    char name[PATH_MAX], resolved[PATH_MAX];
    memcpy(name, path, n);
    name[n] = 0;
    struct stat st;
    if (!realpath(name, resolved) || stat(resolved,&st)) return 0;
    size_t len = strlen(resolved);
    if (len > cap) return 0;
    memcpy(out,resolved,len);
    return S_ISDIR(st.st_mode) ? -(int)len : (int)len;
}

int cadence_plugins_open(const uint8_t *path, size_t n) {
    if (!n || n >= PATH_MAX || path[0] != '/' || memchr(path, 0, n)) return -1;
    char name[PATH_MAX];
    memcpy(name, path, n);
    name[n] = 0;
    int fd = open(name, O_RDONLY | O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC);
    struct stat st;
    if (fd >= 0 && !fstat(fd, &st) && S_ISREG(st.st_mode) && st.st_size <= 256 << 20) return fd;
    if (fd >= 0) close(fd);
    return -1;
}

int cadence_plugins_memfd(void) {
    return memfd_create("cadence-plugin", MFD_CLOEXEC | MFD_ALLOW_SEALING);
}

int cadence_plugins_seal(int fd) {
    int seals = F_SEAL_WRITE | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_SEAL;
    return !fcntl(fd, F_ADD_SEALS, seals) && fcntl(fd, F_GET_SEALS) == seals ? 0 : -1;
}

uint64_t cadence_plugins_sha(void) {
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    if (ctx && EVP_DigestInit_ex(ctx, EVP_sha256(), NULL)) return (uintptr_t)ctx;
    EVP_MD_CTX_free(ctx);
    return 0;
}
int cadence_plugins_update(uint64_t h, const uint8_t *p, size_t n) {
    return EVP_DigestUpdate((EVP_MD_CTX *)h,p,n);
}
int cadence_plugins_finish(uint64_t h, uint8_t *dst, size_t n) {
    return n == 32 && EVP_DigestFinal_ex((EVP_MD_CTX *)h,dst,NULL);
}
void cadence_plugins_drop(uint64_t h) { EVP_MD_CTX_free((EVP_MD_CTX *)h); }

int64_t cadence_plugins_read(int fd, uint8_t *buf, size_t n) { return read(fd, buf, n); }
int64_t cadence_plugins_write(int fd, const uint8_t *buf, size_t n) { return write(fd, buf, n); }
void cadence_plugins_close(int fd) { close(fd); }
