//! Least-privilege Linux OS sandbox for isolated engine worker processes.
//!
//! Enforces defense-in-depth before `execve` using strictly async-signal-safe
//! syscalls in `pre_exec`:
//! - `PR_SET_NO_NEW_PRIVS` (blocks privilege escalation)
//! - `RLIMIT_CORE = 0` (prevents core dumps from leaking keystrokes/audio)
//! - Optional `RLIMIT_AS` ceiling from manifest `[sandbox].max_memory_mb`
//! - Linux Landlock LSM filesystem restriction (ABI >= 1)
//! - Linux Landlock LSM TCP network restriction when `sandbox.network = false` (ABI >= 4)
//!
//! Implemented directly against kernel syscalls with zero external crate
//! dependencies. On kernels without Landlock (`ENOSYS`/`EOPNOTSUPP`),
//! `PR_SET_NO_NEW_PRIVS` and resource limits still apply while Landlock
//! degrades with a single warning.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use typio_engine_manifest::SandboxPolicy;

const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1 << 0;
const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

// Filesystem access rights (ABI 1..3)
const LANDLOCK_ACCESS_FS_EXECUTE: u64 = 1 << 0;
const LANDLOCK_ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
const LANDLOCK_ACCESS_FS_READ_FILE: u64 = 1 << 2;
const LANDLOCK_ACCESS_FS_READ_DIR: u64 = 1 << 3;
const LANDLOCK_ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
const LANDLOCK_ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
const LANDLOCK_ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
const LANDLOCK_ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
const LANDLOCK_ACCESS_FS_MAKE_REG: u64 = 1 << 8;
const LANDLOCK_ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
const LANDLOCK_ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
const LANDLOCK_ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
const LANDLOCK_ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
const LANDLOCK_ACCESS_FS_REFER: u64 = 1 << 13;
const LANDLOCK_ACCESS_FS_TRUNCATE: u64 = 1 << 14;

// Network access rights (ABI >= 4)
const LANDLOCK_ACCESS_NET_BIND_TCP: u64 = 1 << 0;
const LANDLOCK_ACCESS_NET_CONNECT_TCP: u64 = 1 << 1;

const FS_ABI1_ALL: u64 = LANDLOCK_ACCESS_FS_EXECUTE
    | LANDLOCK_ACCESS_FS_WRITE_FILE
    | LANDLOCK_ACCESS_FS_READ_FILE
    | LANDLOCK_ACCESS_FS_READ_DIR
    | LANDLOCK_ACCESS_FS_REMOVE_DIR
    | LANDLOCK_ACCESS_FS_REMOVE_FILE
    | LANDLOCK_ACCESS_FS_MAKE_CHAR
    | LANDLOCK_ACCESS_FS_MAKE_DIR
    | LANDLOCK_ACCESS_FS_MAKE_REG
    | LANDLOCK_ACCESS_FS_MAKE_SOCK
    | LANDLOCK_ACCESS_FS_MAKE_FIFO
    | LANDLOCK_ACCESS_FS_MAKE_BLOCK
    | LANDLOCK_ACCESS_FS_MAKE_SYM;

const FS_READ_DIR_EXEC: u64 =
    LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR;
const FS_READ_FILE_EXEC: u64 = LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE;
const FS_WRITE_FILE_MASK: u64 =
    LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_TRUNCATE;

#[repr(C)]
struct LandlockRulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
}

#[repr(C, packed)]
struct LandlockPathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

/// System paths required for normal dynamic linking, locales, CPU topology
/// discovery (e.g. ONNX Runtime), and standard devices.
///
/// Note: `/proc/self` is intentionally NOT in this list because opening it in
/// the parent before `fork()` would bind the Landlock rule to the parent's PID.
/// Instead, [`apply_in_child`] binds `/proc/self` after `fork()` to the child's
/// own PID.
const SYSTEM_READ_EXEC_PATHS: &[&str] = &[
    "/usr",
    "/lib",
    "/lib64",
    "/bin",
    "/sbin",
    "/etc",
    "/opt",
    "/sys/devices/system/cpu",
    "/dev/null",
    "/dev/urandom",
    "/dev/zero",
];

/// Pre-constructed OS sandbox ready to be enforced inside `Command::pre_exec`.
///
/// All filesystem opens and ruleset construction happen in the parent before
/// `fork`, so [`apply_in_child`] performs only async-signal-safe syscalls.
pub struct PreparedSandbox {
    ruleset_fd: Option<OwnedFd>,
    max_memory_bytes: Option<u64>,
}

impl PreparedSandbox {
    /// Prepare a Landlock ruleset and resource limits for a worker process.
    pub fn prepare(
        executable: &str,
        config_dir: &str,
        data_dir: &str,
        state_dir: &str,
        policy: &SandboxPolicy,
    ) -> Self {
        let max_memory_bytes = policy
            .max_memory_mb
            .map(|mb| mb.saturating_mul(1024 * 1024));
        let ruleset_fd =
            build_landlock_ruleset(executable, config_dir, data_dir, state_dir, policy);
        Self {
            ruleset_fd,
            max_memory_bytes,
        }
    }

    /// Raw descriptor for `pre_exec`, or `-1` when Landlock is unavailable.
    pub fn ruleset_raw_fd(&self) -> RawFd {
        self.ruleset_fd.as_ref().map_or(-1, AsRawFd::as_raw_fd)
    }

    /// Optional `RLIMIT_AS` ceiling in bytes.
    pub fn max_memory_bytes(&self) -> Option<u64> {
        self.max_memory_bytes
    }
}

/// Enforce the prepared sandbox inside `pre_exec`.
///
/// # Safety
/// Must only perform async-signal-safe syscalls. Called between `fork` and `execve`.
pub unsafe fn apply_in_child(ruleset_fd: RawFd, max_memory_bytes: Option<u64>) -> io::Result<()> {
    // 1. Disallow privilege escalation (also required by landlock_restrict_self).
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }

    // 2. Disable core dumps so keystrokes/audio are never written to disk on crash.
    let zero_core = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    let _ = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &zero_core) };

    // 3. Apply optional virtual memory ceiling.
    if let Some(bytes) = max_memory_bytes {
        let limit = libc::rlimit {
            rlim_cur: bytes,
            rlim_max: bytes,
        };
        if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }

    // 4. Bind the child's own `/proc/self` (read-only) and enforce Landlock.
    // Opening `/proc/self` after `fork()` ensures the rule targets the child's
    // PID (including `/proc/net -> self/net`), never the parent's PID.
    if ruleset_fd >= 0 {
        let proc_self = c"/proc/self";
        let self_fd = unsafe { libc::open(proc_self.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
        if self_fd >= 0 {
            let rule = LandlockPathBeneathAttr {
                allowed_access: LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR,
                parent_fd: self_fd,
            };
            let _ = unsafe {
                libc::syscall(
                    libc::SYS_landlock_add_rule,
                    ruleset_fd,
                    LANDLOCK_RULE_PATH_BENEATH,
                    &rule as *const LandlockPathBeneathAttr,
                    0u32,
                )
            };
            unsafe { libc::close(self_fd) };
        }

        let ret = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, ruleset_fd, 0u32) };
        if ret < 0 {
            return Err(io::Error::last_os_error());
        }
    }

    Ok(())
}

fn probe_landlock_abi() -> Option<i64> {
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<LandlockRulesetAttr>(),
            0usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    if abi >= 1 { Some(abi) } else { None }
}

fn build_landlock_ruleset(
    executable: &str,
    config_dir: &str,
    data_dir: &str,
    state_dir: &str,
    policy: &SandboxPolicy,
) -> Option<OwnedFd> {
    let abi = match probe_landlock_abi() {
        Some(abi) => abi,
        None => {
            log::warn!("Landlock LSM unavailable on this kernel; engine FS/net sandbox skipped");
            return None;
        }
    };

    let mut handled_fs = FS_ABI1_ALL;
    if abi >= 2 {
        handled_fs |= LANDLOCK_ACCESS_FS_REFER;
    }
    if abi >= 3 {
        handled_fs |= LANDLOCK_ACCESS_FS_TRUNCATE;
    }

    let handled_net = if !policy.network && abi >= 4 {
        LANDLOCK_ACCESS_NET_BIND_TCP | LANDLOCK_ACCESS_NET_CONNECT_TCP
    } else {
        0
    };

    let attr = LandlockRulesetAttr {
        handled_access_fs: handled_fs,
        handled_access_net: handled_net,
    };
    let attr_size = if abi >= 4 {
        std::mem::size_of::<LandlockRulesetAttr>()
    } else {
        std::mem::size_of::<u64>()
    };

    let raw_fd = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &attr as *const LandlockRulesetAttr,
            attr_size,
            0u32,
        )
    };
    if raw_fd < 0 {
        log::warn!(
            "landlock_create_ruleset failed: {}; skipping Landlock sandbox",
            io::Error::last_os_error()
        );
        return None;
    }
    // SAFETY: `raw_fd` is a newly created kernel file descriptor.
    let ruleset = unsafe { OwnedFd::from_raw_fd(raw_fd as RawFd) };
    // Ensure the ruleset FD is closed automatically across execve.
    let _ = unsafe { libc::fcntl(ruleset.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };

    let rw_dir_access = handled_fs & !LANDLOCK_ACCESS_FS_EXECUTE;
    let rw_file_access = handled_fs & FS_WRITE_FILE_MASK;
    let ro_dir_access = handled_fs & FS_READ_DIR_EXEC;
    let ro_file_access = handled_fs & FS_READ_FILE_EXEC;

    // System read + execute paths.
    for path in SYSTEM_READ_EXEC_PATHS {
        add_path_rule(&ruleset, Path::new(path), ro_dir_access, ro_file_access);
    }

    // Engine executable and its containing directory (so sibling data/libs load).
    if !executable.is_empty() {
        let exe_path = Path::new(executable);
        if let Ok(canon) = std::fs::canonicalize(exe_path) {
            if let Some(parent) = canon.parent() {
                add_path_rule(&ruleset, parent, ro_dir_access, ro_file_access);
            }
            add_path_rule(&ruleset, &canon, ro_dir_access, ro_file_access);
        } else if let Some(parent) = exe_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            add_path_rule(&ruleset, parent, ro_dir_access, ro_file_access);
        }
    }

    // Typio-managed runtime directories: config is read-only, data/state are read-write.
    if !config_dir.is_empty() {
        add_path_rule(
            &ruleset,
            Path::new(config_dir),
            ro_dir_access,
            ro_file_access,
        );
    }
    if !data_dir.is_empty() {
        let p = Path::new(data_dir);
        let _ = std::fs::create_dir_all(p);
        add_path_rule(&ruleset, p, rw_dir_access, rw_file_access);
    }
    if !state_dir.is_empty() {
        let p = Path::new(state_dir);
        let _ = std::fs::create_dir_all(p);
        add_path_rule(&ruleset, p, rw_dir_access, rw_file_access);
    }

    // Manifest-declared read paths.
    for raw in &policy.read_paths {
        let path = expand_tilde(raw);
        add_path_rule(&ruleset, &path, ro_dir_access, ro_file_access);
    }

    // Manifest-declared write paths (create missing dirs on first run).
    for raw in &policy.write_paths {
        let path = expand_tilde(raw);
        if !path.exists() {
            let _ = std::fs::create_dir_all(&path);
        }
        add_path_rule(&ruleset, &path, rw_dir_access, rw_file_access);
    }

    Some(ruleset)
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    } else if raw == "~"
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(raw)
}

fn add_path_rule(ruleset: &OwnedFd, path: &Path, dir_access: u64, file_access: u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    let allowed_access = if meta.is_dir() {
        dir_access
    } else {
        file_access
    };
    if allowed_access == 0 {
        return;
    }
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return;
    };
    let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if fd < 0 {
        return;
    }
    let parent = unsafe { OwnedFd::from_raw_fd(fd) };
    let rule = LandlockPathBeneathAttr {
        allowed_access,
        parent_fd: parent.as_raw_fd(),
    };
    let ret = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset.as_raw_fd(),
            LANDLOCK_RULE_PATH_BENEATH,
            &rule as *const LandlockPathBeneathAttr,
            0u32,
        )
    };
    if ret < 0 {
        log::debug!(
            "landlock_add_rule({}) skipped: {}",
            path.display(),
            io::Error::last_os_error()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    #[test]
    fn landlock_blocks_unauthorized_file_read_and_allows_declared_paths() {
        if probe_landlock_abi().is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("typio-sandbox-test-{}", std::process::id()));
        let allowed = dir.join("allowed");
        let forbidden = dir.join("forbidden");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&forbidden).unwrap();
        let ok_file = allowed.join("ok.txt");
        let secret_file = forbidden.join("secret.txt");
        std::fs::write(&ok_file, "visible").unwrap();
        std::fs::write(&secret_file, "top-secret").unwrap();

        let policy = SandboxPolicy {
            network: false,
            read_paths: vec![allowed.to_string_lossy().into_owned()],
            write_paths: Vec::new(),
            max_memory_mb: None,
        };
        let sandbox = PreparedSandbox::prepare("/bin/cat", "", "", "", &policy);
        let ruleset_fd = sandbox.ruleset_raw_fd();
        let max_mem = sandbox.max_memory_bytes();

        // Reading allowed file succeeds.
        let mut cmd_ok = Command::new("/bin/cat");
        cmd_ok.arg(&ok_file);
        unsafe {
            cmd_ok.pre_exec(move || apply_in_child(ruleset_fd, max_mem));
        }
        let out_ok = cmd_ok.output().unwrap();
        assert!(out_ok.status.success(), "allowed file should be readable");
        assert_eq!(out_ok.stdout, b"visible");

        // Reading forbidden file fails with EACCES.
        let mut cmd_denied = Command::new("/bin/cat");
        cmd_denied.arg(&secret_file);
        unsafe {
            cmd_denied.pre_exec(move || apply_in_child(ruleset_fd, max_mem));
        }
        let out_denied = cmd_denied.output().unwrap();
        assert!(
            !out_denied.status.success(),
            "forbidden file must be blocked by Landlock"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn landlock_blocks_tcp_when_network_disabled() {
        if probe_landlock_abi().is_none_or(|abi| abi < 4) {
            return;
        }
        let policy = SandboxPolicy {
            network: false,
            read_paths: Vec::new(),
            write_paths: Vec::new(),
            max_memory_mb: None,
        };
        let sandbox = PreparedSandbox::prepare("/usr/bin/python3", "", "", "", &policy);
        let ruleset_fd = sandbox.ruleset_raw_fd();
        let max_mem = sandbox.max_memory_bytes();

        let mut cmd = Command::new("/usr/bin/python3");
        cmd.args([
            "-c",
            "import socket; s = socket.socket(); s.bind(('127.0.0.1', 0))",
        ]);
        unsafe {
            cmd.pre_exec(move || apply_in_child(ruleset_fd, max_mem));
        }
        let out = cmd.output().unwrap();
        assert!(
            !out.status.success(),
            "TCP bind must be blocked by Landlock when sandbox.network = false"
        );
    }
}
