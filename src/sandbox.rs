//! The sandbox of the parser child processes (`preview-mesh`,
//! `text-extract`, `scan-refs`, `parse-file`): what a file that takes over a parser can still reach.
//!
//! The children read files anyone with upload rights sent. They already run
//! with a cleared environment, a time limit and a memory limit – but as the
//! same system user as the server, so code running in one could read the
//! vault, `/run/secrets` or the server's `/proc/<pid>/environ`, and use the
//! network. [`confine`] takes that away before the first byte of the file is
//! read (Linux, two independent layers):
//!
//! * **Landlock** – the file system except the named files, TCP, and signals
//!   and abstract sockets to processes outside the sandbox;
//! * **seccomp** – starting programs, sockets of any kind and the system
//!   calls that reach into other processes or the kernel fail
//!   with `EPERM`.
//!
//! Both also set `no_new_privs`. A kernel without one of them runs the child
//! with what is left ([`Confined`] says what is in force, the server logs
//! [`support`] when it starts): refusing would turn off every preview on
//! older hosts. Other systems have no such sandbox here; the process
//! boundary, the cleared environment and the limits remain.
//!
//! [`protect_secrets`] is the server's side of it: other processes of the
//! same user cannot read its memory or environment.

use std::path::Path;

/// Which layers [`confine`] could put in force.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Confined {
    /// Files outside the named ones are out of reach (Landlock).
    pub files: bool,
    /// Programs, sockets and other processes are out of reach (seccomp).
    pub system_calls: bool,
}

/// Restricts the calling thread, and every thread it starts from now on, to
/// reading `read` and writing the existing files in `write`. Files that are
/// already open (standard input and output) stay usable. Cannot be undone:
/// call it in a child process only, before any other thread exists.
///
/// Paths that do not exist are left out; opening them then fails as it would
/// without a sandbox or with `EACCES`.
pub fn confine(read: &[&Path], write: &[&Path]) -> Confined {
    // no core dump of a file someone uploaded
    #[cfg(unix)]
    let _ = rlimit::setrlimit(rlimit::Resource::CORE, 0, 0);
    #[cfg(target_os = "linux")]
    {
        // Rayon counts the CPUs through /proc and /sys/fs/cgroup, which are
        // out of reach afterwards: a container's CPU limit would be missed
        // and a thread started per CPU of the host.
        if std::env::var_os("RAYON_NUM_THREADS").is_none() {
            if let Ok(n) = std::thread::available_parallelism() {
                std::env::set_var("RAYON_NUM_THREADS", n.to_string());
            }
        }
        Confined {
            files: linux::restrict_files(read, write),
            system_calls: linux::restrict_system_calls(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (read, write);
        Confined::default()
    }
}

/// Keeps other processes of the same system user (a parser child on a kernel
/// without Landlock, a second service) from reading the server's memory and
/// `/proc/<pid>/environ`, and the system from writing a core dump with the
/// secrets in it. Linux only.
pub fn protect_secrets() {
    #[cfg(target_os = "linux")]
    {
        let off: libc::c_ulong = 0;
        // SAFETY: PR_SET_DUMPABLE takes one integer and touches no memory.
        let rc = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, off) };
        if rc != 0 {
            tracing::warn!("the process memory could not be protected (PR_SET_DUMPABLE)");
        }
    }
}

/// What the running system offers for [`confine`], for the server's log.
pub fn support() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        if linux::kernel_has_landlock() {
            "files and system calls"
        } else {
            "system calls only (the kernel offers no Landlock)"
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        "none on this system"
    }
}

/// Reports on stderr (in a child process) what [`confine`] could not put in
/// force. A kernel that offers no Landlock keeps the seccomp part by design
/// (see the module documentation) – that is not reported. What must not pass
/// silently is a layer the kernel *does* offer failing to apply: the server
/// forwards these lines into its log ([`crate::preview`], [`crate::pdftext`]).
pub fn warn_unconfined(confined: Confined) {
    #[cfg(target_os = "linux")]
    {
        if linux::kernel_has_landlock() && !confined.files {
            eprintln!(
                "sandbox: Landlock is available but could not be applied – file access is NOT confined"
            );
        }
        if !confined.system_calls {
            eprintln!("sandbox: seccomp could not be applied – system calls are NOT confined");
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = confined;
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{collections::BTreeMap, path::Path};

    use landlock::{
        path_beneath_rules, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, RulesetCreatedAttr,
        RulesetError, RulesetStatus, Scope, ABI,
    };
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter};

    /// The newest Landlock version whose rights are asked for (Linux 6.12);
    /// the crate leaves out what an older kernel does not know.
    const LANDLOCK: ABI = ABI::V6;

    /// System calls a parser never needs and an attacker would. `tgkill`
    /// stays: `abort` uses it, and the server tells a crash by its signal.
    const DENIED: &[libc::c_long] = &[
        // programs
        libc::SYS_execve,
        libc::SYS_execveat,
        // sockets of any kind; io_uring opens them without these calls
        libc::SYS_socket,
        libc::SYS_socketpair,
        libc::SYS_connect,
        libc::SYS_bind,
        libc::SYS_listen,
        libc::SYS_accept,
        libc::SYS_accept4,
        libc::SYS_io_uring_setup,
        // other processes
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_pidfd_open,
        libc::SYS_pidfd_getfd,
        libc::SYS_kill,
        // namespaces, mounts, keys and other ways into the kernel
        libc::SYS_unshare,
        libc::SYS_setns,
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_userfaultfd,
    ];

    /// Numbers of the x32 calls on x86-64: the same calls with this bit set …
    #[cfg(target_arch = "x86_64")]
    const X32_BIT: libc::c_long = 0x4000_0000;
    /// … and the ones with a number of their own (execve, ptrace,
    /// process_vm_readv, process_vm_writev, execveat).
    #[cfg(target_arch = "x86_64")]
    const X32_ONLY: [libc::c_long; 5] = [520, 521, 539, 540, 545];

    /// Asks the kernel for its Landlock version (the crate keeps its own answer
    /// private): an error when it is missing or switched off.
    pub fn kernel_has_landlock() -> bool {
        const VERSION: libc::c_ulong = 1; // LANDLOCK_CREATE_RULESET_VERSION
        let (no_attributes, no_size) = (std::ptr::null::<libc::c_void>(), 0usize);
        // SAFETY: with this flag the call takes no attributes (null, size 0),
        // creates nothing and only returns a number.
        let version = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                no_attributes,
                no_size,
                VERSION,
            )
        };
        version > 0
    }

    pub fn restrict_files(read: &[&Path], write: &[&Path]) -> bool {
        let rules = || -> Result<RulesetStatus, RulesetError> {
            let status = Ruleset::default()
                .handle_access(AccessFs::from_all(LANDLOCK))?
                .handle_access(AccessNet::from_all(LANDLOCK))?
                .scope(Scope::from_all(LANDLOCK))?
                .create()?
                .add_rules(path_beneath_rules(read, AccessFs::ReadFile))?
                .add_rules(path_beneath_rules(
                    write,
                    AccessFs::WriteFile | AccessFs::Truncate,
                ))?
                .restrict_self()?;
            Ok(status.ruleset)
        };
        matches!(
            rules(),
            Ok(RulesetStatus::FullyEnforced | RulesetStatus::PartiallyEnforced)
        )
    }

    fn filter() -> Option<BpfProgram> {
        // an empty rule list matches the call whatever its arguments are
        let calls = DENIED.iter().copied();
        #[cfg(target_arch = "x86_64")]
        let calls = calls.chain(DENIED.iter().chain(&X32_ONLY).map(|nr| nr | X32_BIT));
        let calls: BTreeMap<i64, Vec<seccompiler::SeccompRule>> =
            calls.map(|nr| (nr, Vec::new())).collect();
        let filter = SeccompFilter::new(
            calls,
            SeccompAction::Allow,
            SeccompAction::Errno(libc::EPERM as u32),
            std::env::consts::ARCH.try_into().ok()?,
        )
        .ok()?;
        filter.try_into().ok()
    }

    pub fn restrict_system_calls() -> bool {
        filter().is_some_and(|f| seccompiler::apply_filter(&f).is_ok())
    }
}
