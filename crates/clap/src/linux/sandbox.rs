use super::*;
use std::{
    ffi::CString,
    fs::File,
    os::fd::{AsRawFd, FromRawFd},
};

fn sys(code: libc::c_long) -> Result<i32> {
    if code < 0 {
        Err(std::io::Error::last_os_error().into())
    } else {
        Ok(code as i32)
    }
}

pub(super) fn prepare() -> Result<()> {
    unsafe {
        sys(libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32))?;
        sys(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) as _)?;
        sys(libc::prctl(libc::PR_SET_DUMPABLE, 0) as _)?;
        sys(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) as _)?;
        for (resource, limit) in [
            (libc::RLIMIT_CORE, 0),
            (libc::RLIMIT_AS, 768 << 20),
            (libc::RLIMIT_NOFILE, 192),
        ] {
            let limits = libc::rlimit {
                rlim_cur: limit,
                rlim_max: limit,
            };
            sys(libc::setrlimit(resource, &limits) as _)?;
        }
    }
    Ok(())
}

pub(super) fn image(candidate: &Candidate) -> Result<File> {
    let raw = unsafe {
        libc::memfd_create(
            c"cadence-clap".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    let mut file = unsafe { File::from_raw_fd(sys(raw as _)?) };
    ensure!(
        digest(&candidate.path, &mut file)? == candidate.sha256,
        "Plug-in file changed. Review and trust the new build in Sound → Plug-ins"
    );
    let seals = libc::F_SEAL_WRITE | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
    sys(unsafe { libc::fcntl(raw, libc::F_ADD_SEALS, seals) } as _)?;
    Ok(file)
}

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

fn filesystem(sealed_only: bool) -> Result<()> {
    unsafe {
        libc::dlopen(
            c"libstdc++.so.6".as_ptr(),
            libc::RTLD_NOW | libc::RTLD_LOCAL,
        );
    }
    let abi = sys(unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, 0, 0, 1) })?;
    ensure!(
        abi >= 3,
        "Plug-in isolation requires Landlock ABI 3 or later"
    );
    let handled = (1u64 << 15) - 1;
    let fd = sys(unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &handled, 8usize, 0) })?;
    let rules = unsafe { OwnedFd::from_raw_fd(fd) };
    if !sealed_only {
        allow_runtime_dirs(&rules)?;
    }
    sys(unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0) })?;
    Ok(())
}

fn allow_runtime_dirs(rules: &OwnedFd) -> Result<()> {
    let mappings = std::fs::read_to_string("/proc/self/maps")?;
    let mut dirs = std::collections::BTreeSet::from([
        "/usr/lib",
        "/usr/lib64",
        "/lib",
        "/lib64",
        "/etc/ld.so.cache",
    ]);
    for line in mappings.lines() {
        if let Some(path) = line.split_ascii_whitespace().nth(5)
            && let Some((dir, _)) = path.rsplit_once('/')
            && dir.starts_with("/nix/store/")
            && dir.ends_with("/lib")
        {
            dirs.insert(dir);
        }
    }
    for path in dirs {
        let name = CString::new(path)?;
        let raw = unsafe { libc::open(name.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
        if raw < 0 {
            continue;
        }
        let root = unsafe { File::from_raw_fd(raw) };
        let rule = PathBeneath {
            allowed_access: if root.metadata()?.is_dir() { 4 | 8 } else { 4 },
            parent_fd: root.as_raw_fd(),
        };
        sys(unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules.as_raw_fd(), 1, &rule, 0) })?;
    }
    Ok(())
}

pub(super) fn restrict(sealed_only: bool) -> Result<()> {
    filesystem(sealed_only).context("Could not isolate plug-in file access")?;
    let instruction = |code, jt, jf, k| libc::sock_filter { code, jt, jf, k };
    let mut code = vec![
        instruction(0x20, 0, 0, 4),
        instruction(0x15, 1, 0, 0xc000003e),
        instruction(0x06, 0, 0, libc::SECCOMP_RET_KILL_PROCESS),
        instruction(0x20, 0, 0, 0),
    ];
    if sealed_only {
        let flags = std::mem::offset_of!(libc::seccomp_data, args) + 2 * size_of::<u64>();
        code.extend([
            instruction(0x15, 0, 3, libc::SYS_openat as u32),
            instruction(0x20, 0, 0, flags as u32),
            instruction(0x45, 0, 1, libc::O_PATH as u32),
            instruction(0x06, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32),
            instruction(0x20, 0, 0, 0),
        ]);
    }
    for syscall in [
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_readv,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_sendto,
        libc::SYS_recvfrom,
        libc::SYS_recvmsg,
        libc::SYS_sendmsg,
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mprotect,
        libc::SYS_brk,
        libc::SYS_madvise,
        libc::SYS_mremap,
        libc::SYS_futex,
        libc::SYS_getrandom,
        libc::SYS_clock_gettime,
        libc::SYS_clock_getres,
        libc::SYS_gettimeofday,
        libc::SYS_time,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_getuid,
        libc::SYS_geteuid,
        libc::SYS_getgid,
        libc::SYS_getegid,
        libc::SYS_uname,
        libc::SYS_sysinfo,
        libc::SYS_sched_yield,
        libc::SYS_sched_getaffinity,
        libc::SYS_sched_getparam,
        libc::SYS_nanosleep,
        libc::SYS_clock_nanosleep,
        libc::SYS_rt_sigreturn,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_sigaltstack,
        libc::SYS_openat,
        libc::SYS_access,
        libc::SYS_faccessat,
        libc::SYS_newfstatat,
        libc::SYS_fstat,
        libc::SYS_statx,
        libc::SYS_lseek,
        libc::SYS_pread64,
        libc::SYS_readlink,
        libc::SYS_readlinkat,
        libc::SYS_getdents64,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ] {
        if sealed_only
            && matches!(
                syscall,
                libc::SYS_getdents64
                    | libc::SYS_readlink
                    | libc::SYS_readlinkat
                    | libc::SYS_access
                    | libc::SYS_faccessat
                    | libc::SYS_statx
                    | libc::SYS_newfstatat
            )
        {
            continue;
        }
        code.push(instruction(0x15, 0, 1, syscall as u32));
        code.push(instruction(0x06, 0, 0, libc::SECCOMP_RET_ALLOW));
    }
    code.push(instruction(
        0x06,
        0,
        0,
        libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
    ));
    let program = libc::sock_fprog {
        len: code.len() as _,
        filter: code.as_mut_ptr(),
    };
    sys(unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) } as _)
        .context("Could not isolate plug-in system calls")?;
    Ok(())
}
