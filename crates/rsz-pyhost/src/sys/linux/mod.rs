// SPDX-License-Identifier: MPL-2.0
//! The sandbox of Linux: landlock, which leaves the process the files of the interpreter and the libraries of the
//! system to read, and seccomp, which leaves it the calls an interpreter needs: no sockets, no other processes, no
//! threads. Files are opened for reading only: landlock knows emptying one only since Linux 6.2, so seccomp refuses the
//! flags for it.
//!
//! Both are put on by the process itself, before it reads anything of a stranger, and can't be taken off. The limits
//! of memory and processor time are put on before it runs. Needs Linux 5.13 or later.
//!
//! This part has never been compiled or run: there was no Linux where it was written.

mod account;
mod filter;

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use libc::{c_int, c_long, c_void};

use super::{Canary, Inherited, ProcessLimits, SandboxError, SharedMemory, Started, Usage};

/// `AUDIT_ARCH_X86_64` and `AUDIT_ARCH_AARCH64`; for others there is no list of calls yet.
const ARCHITECTURE: Option<u32> = if cfg!(target_arch = "x86_64") {
    Some(0xc000_003e)
} else if cfg!(target_arch = "aarch64") {
    Some(0xc000_00b7)
} else {
    None
};

/// The calls of an interpreter which reads files and makes pictures. What it opens is up to landlock.
const ALLOWED: &[c_long] = &[
    libc::SYS_read,
    libc::SYS_write,
    libc::SYS_readv,
    libc::SYS_writev,
    libc::SYS_pread64,
    libc::SYS_lseek,
    libc::SYS_close,
    libc::SYS_fstat,
    libc::SYS_newfstatat,
    libc::SYS_statx,
    libc::SYS_getdents64,
    libc::SYS_readlinkat,
    libc::SYS_faccessat,
    libc::SYS_faccessat2,
    libc::SYS_getcwd,
    libc::SYS_mmap,
    libc::SYS_mprotect,
    libc::SYS_mremap,
    libc::SYS_munmap,
    libc::SYS_madvise,
    libc::SYS_brk,
    libc::SYS_futex,
    libc::SYS_membarrier,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigreturn,
    libc::SYS_sigaltstack,
    libc::SYS_clock_gettime,
    libc::SYS_clock_getres,
    libc::SYS_clock_nanosleep,
    libc::SYS_nanosleep,
    libc::SYS_gettimeofday,
    libc::SYS_getrandom,
    libc::SYS_getpid,
    libc::SYS_gettid,
    libc::SYS_getuid,
    libc::SYS_geteuid,
    libc::SYS_getgid,
    libc::SYS_getegid,
    libc::SYS_sched_yield,
    libc::SYS_sched_getaffinity,
    libc::SYS_uname,
    libc::SYS_sysinfo,
    libc::SYS_restart_syscall,
    libc::SYS_exit,
    libc::SYS_exit_group,
];

/// Older forms of some of them, which newer processors have no more.
#[cfg(target_arch = "x86_64")]
const ALLOWED_TOO: &[c_long] = &[
    libc::SYS_stat,
    libc::SYS_lstat,
    libc::SYS_access,
    libc::SYS_readlink,
    libc::SYS_time,
];
#[cfg(not(target_arch = "x86_64"))]
const ALLOWED_TOO: &[c_long] = &[];

/// The calls which open a file, with the place of their flags among the arguments, from 0.
#[cfg(target_arch = "x86_64")]
const OPENING: &[(c_long, u32)] = &[(libc::SYS_openat, 2), (libc::SYS_open, 1)];
#[cfg(not(target_arch = "x86_64"))]
const OPENING: &[(c_long, u32)] = &[(libc::SYS_openat, 2)];

/// The flags with which they would do more than read. `O_ACCMODE` is both bits, for 3 is a way of opening too: one which landlock
/// takes for neither reading nor writing.
const WRITING: c_int = libc::O_ACCMODE | libc::O_CREAT | libc::O_TRUNC;

fn check(result: c_int, step: &'static str) -> Result<c_int, SandboxError> {
    if result < 0 {
        Err(SandboxError::last(step))
    } else {
        Ok(result)
    }
}

fn check_long(result: c_long, step: &'static str) -> Result<c_int, SandboxError> {
    // no call used here gives more
    check(c_int::try_from(result).unwrap_or(-1), step)
}

fn owned(descriptor: c_int) -> OwnedFd {
    // SAFETY: just given by the system, and nobody else has it.
    unsafe { OwnedFd::from_raw_fd(descriptor) }
}

// --- landlock, for which there is no library function

/// `LANDLOCK_CREATE_RULESET_VERSION`
const ASK_VERSION: u32 = 1;
/// `LANDLOCK_RULE_PATH_BENEATH`
const PATH_BENEATH: u32 = 1;
const READ_FILE: u64 = 1 << 2;
const READ_FOLDER: u64 = 1 << 3;

/// `struct landlock_ruleset_attr`: what is refused unless a rule allows it.
#[repr(C)]
struct Refused {
    files: u64,
    network: u64,
    scope: u64,
}

/// `struct landlock_path_beneath_attr`
#[repr(C, packed)]
struct Beneath {
    allowed: u64,
    place: c_int,
}

/// The version of landlock; an error when the kernel hasn't it, or it is switched off.
fn landlock_version() -> Result<c_int, SandboxError> {
    // SAFETY: asked so, the call takes no structure.
    let version = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            null::<Refused>(),
            0_usize,
            ASK_VERSION,
        )
    };
    check_long(version, "landlock, which Linux has from 5.13 on")
}

impl Refused {
    /// All that a version of landlock can refuse.
    fn all(version: c_int) -> Self {
        let files = match version {
            ..=1 => 13,
            2 => 14,
            3 | 4 => 15,
            _ => 16,
        };
        Self {
            files: (1 << files) - 1,
            network: if version >= 4 { 0b11 } else { 0 },
            scope: if version >= 6 { 0b11 } else { 0 },
        }
    }
}

fn allow(rules: &OwnedFd, place: &Path, allowed: u64) -> Result<(), SandboxError> {
    let step = "a folder the process may read";
    let name = CString::new(place.as_os_str().as_bytes())
        .map_err(|error| SandboxError::system(step, io::Error::other(error)))?;
    // SAFETY: a text ending with 0.
    let place = owned(check(
        unsafe { libc::open(name.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) },
        step,
    )?);
    let rule = Beneath {
        allowed,
        place: place.as_raw_fd(),
    };
    // SAFETY: the structure which belongs to the kind of the rule.
    let result = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            rules.as_raw_fd(),
            PATH_BENEATH,
            &raw const rule,
            0_u32,
        )
    };
    check_long(result, step).map(drop)
}

/// From here on this process reads the interpreter and the libraries of the system, and nothing else.
fn leave_files(runtime: &Path) -> Result<(), SandboxError> {
    let refused = Refused::all(landlock_version()?);
    // SAFETY: a structure with its size. An older kernel takes a longer one as long as what it doesn't know is 0.
    let rules = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const refused,
            size_of::<Refused>(),
            0_u32,
        )
    };
    let rules = owned(check_long(rules, "the rules for files")?);
    allow(&rules, runtime, READ_FILE | READ_FOLDER)?;
    // libraries of the interpreter's modules, the same for everybody who has this Linux
    for folder in ["/lib", "/lib64", "/usr/lib", "/usr/lib64"].map(Path::new) {
        if folder.is_dir() {
            allow(&rules, folder, READ_FILE | READ_FOLDER)?;
        }
    }
    let index = Path::new("/etc/ld.so.cache");
    if index.is_file() {
        allow(&rules, index, READ_FILE)?;
    }
    // SAFETY: numbers only.
    let result = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0_u32) };
    check_long(result, "taking the rights to files away").map(drop)
}

/// From here on the process has only the calls of [`ALLOWED`].
fn leave_calls() -> Result<(), SandboxError> {
    let architecture = ARCHITECTURE.ok_or(SandboxError::Unsupported(
        "the calls of this processor aren't known",
    ))?;
    let number = |&call: &c_long| u32::try_from(call).unwrap_or(u32::MAX);
    let allowed: Vec<u32> = ALLOWED.iter().chain(ALLOWED_TOO).map(number).collect();
    let opening: Vec<(u32, u32)> = OPENING
        .iter()
        .map(|(call, flags)| (number(call), *flags))
        .collect();
    let opening = filter::Opening {
        calls: &opening,
        writing: WRITING.cast_unsigned(),
    };
    let mut program = filter::program(architecture, &allowed, opening, number(&libc::SYS_prlimit64));
    let program = libc::sock_fprog {
        len: u16::try_from(program.len()).unwrap_or(0),
        filter: program.as_mut_ptr().cast::<libc::sock_filter>(),
    };
    // SAFETY: a program which lives until the call returns, of instructions laid out as the kernel wants them.
    let result = unsafe {
        libc::prctl(
            libc::PR_SET_SECCOMP,
            libc::SECCOMP_MODE_FILTER,
            &raw const program,
            0,
            0,
        )
    };
    check(result, "taking the calls of the system away").map(drop)
}

// --- memory

fn new_memory(size: usize) -> Result<OwnedFd, SandboxError> {
    let step = "the memory of the pictures";
    // SAFETY: a text ending with 0.
    let memory =
        unsafe { libc::memfd_create(c"screens".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
    let memory = owned(check(memory, step)?);
    let size =
        libc::off_t::try_from(size).map_err(|error| SandboxError::system(step, io::Error::other(error)))?;
    // SAFETY: numbers only. It stays as long as it is: were the process to shorten it, reading would end the game.
    unsafe {
        check(libc::ftruncate(memory.as_raw_fd(), size), step)?;
        let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
        check(libc::fcntl(memory.as_raw_fd(), libc::F_ADD_SEALS, seals), step)?;
    }
    Ok(memory)
}

fn map(memory: &OwnedFd, size: usize) -> Result<SharedMemory, SandboxError> {
    let access = libc::PROT_READ | libc::PROT_WRITE;
    // SAFETY: a new mapping at a place the system chooses.
    let base = unsafe { libc::mmap(null_mut(), size, access, libc::MAP_SHARED, memory.as_raw_fd(), 0) };
    let base = if base == libc::MAP_FAILED {
        None
    } else {
        NonNull::new(base.cast::<u8>())
    };
    let base = base.ok_or_else(|| SandboxError::last("mapping the memory of the pictures"))?;
    // SAFETY: a mapping of that size, which nobody else has. It begins at a page.
    Ok(unsafe { SharedMemory::from_mapping(base, size) })
}

pub(super) fn unmap(base: NonNull<u8>, size: usize) {
    // SAFETY: a mapping made by `map`, whose owner is being dropped.
    unsafe { libc::munmap(base.as_ptr().cast::<c_void>(), size) };
}

impl SharedMemory {
    /// Memory no other process has.
    #[cfg(test)]
    pub(crate) fn private(size: usize) -> Result<Self, SandboxError> {
        map(&new_memory(size)?, size)
    }

    /// Makes sure that there is memory behind a place. Here the system gives it when it is written to.
    pub(crate) fn provide(&self, offset: usize, size: usize) -> io::Result<()> {
        if self.holds(offset, size) {
            Ok(())
        } else {
            Err(io::ErrorKind::InvalidInput.into())
        }
    }
}

// --- the process

/// A process without rights.
pub(crate) struct Process {
    child: Mutex<Child>,
    number: libc::pid_t,
    memory_peak: AtomicU64,
}

fn seconds(time: Duration) -> libc::rlim_t {
    // it counts in whole ones, and 0 would be the end at once
    libc::rlim_t::from(time.as_secs()) + 1
}

/// What the child does between its birth and the start of the program: calls to the system and nothing else.
fn prepare(kept: [RawFd; 3], limits: ProcessLimits) -> io::Result<()> {
    let done = |result: c_int| {
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    let limit = |soft, hard| libc::rlimit {
        rlim_cur: soft,
        rlim_max: hard,
    };
    let nothing = limit(0, 0);
    let files = limit(64, 64);
    let memory = limit(limits.memory, limits.memory);
    // the game raises the soft one when the process has earned it; the process itself can't, once it is sealed
    let time = limit(seconds(limits.time), libc::RLIM_INFINITY);
    // SAFETY: numbers and structures of the types of the calls, all of which are allowed after a fork.
    unsafe {
        // libraries of the game may have opened files without thinking of children
        let all_others = libc::syscall(libc::SYS_close_range, 3_u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC);
        if all_others < 0 {
            return Err(io::Error::last_os_error());
        }
        for descriptor in kept {
            done(libc::fcntl(descriptor, libc::F_SETFD, 0))?;
        }
        done(libc::setrlimit(libc::RLIMIT_CORE, &nothing))?;
        done(libc::setrlimit(libc::RLIMIT_FSIZE, &nothing))?;
        done(libc::setrlimit(libc::RLIMIT_NOFILE, &files))?;
        done(libc::setrlimit(libc::RLIMIT_DATA, &memory))?;
        done(libc::setrlimit(libc::RLIMIT_CPU, &time))?;
        // there is no share of a processor without the rights of an administrator: it only gives way to the game
        done(libc::setpriority(libc::PRIO_PROCESS, 0, 10))?;
        done(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0))?;
        done(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL))
    }
}

/// Starts the program, which gets the descriptors as its first arguments, then `arguments`.
pub(crate) fn start(
    program: &Path,
    arguments: &[&OsStr],
    limits: ProcessLimits,
    pictures: usize,
) -> Result<Started, SandboxError> {
    // nothing is started where it couldn't be confined
    landlock_version()?;
    if ARCHITECTURE.is_none() {
        return Err(SandboxError::Unsupported(
            "the calls of this processor aren't known",
        ));
    }
    let pipe = || io::pipe().map_err(|error| SandboxError::system("a pipe", error));
    let (their_input, input) = pipe()?;
    let (output, their_output) = pipe()?;
    let memory = new_memory(pictures)?;
    let mapping = map(&memory, pictures)?;

    let kept = [
        their_input.as_raw_fd(),
        their_output.as_raw_fd(),
        memory.as_raw_fd(),
    ];
    let mut command = Command::new(program);
    command
        .args(kept.map(|descriptor| descriptor.to_string()))
        .arg(pictures.to_string())
        .args(arguments);
    command
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: `prepare` only makes calls to the system.
    unsafe { command.pre_exec(move || prepare(kept, limits)) };
    let child = command
        .spawn()
        .map_err(|error| SandboxError::system("starting the process of the screens", error))?;
    let number = libc::pid_t::try_from(child.id()).unwrap_or(-1);
    Ok(Started {
        input: File::from(OwnedFd::from(input)),
        output: File::from(OwnedFd::from(output)),
        pictures: mapping,
        process: Process {
            child: Mutex::new(child),
            number,
            memory_peak: AtomicU64::new(0),
        },
    })
}

impl Process {
    fn child(&self) -> MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the process now.
    pub fn end(&self) {
        // one which has ended already is none the worse
        let _ = self.child().kill();
    }

    /// Gives it so much processor time beyond what it has used.
    pub fn allow_time(&self, more: Duration, used: Usage) -> Result<(), SandboxError> {
        let time = libc::rlimit {
            rlim_cur: seconds(used.time + more),
            rlim_max: libc::RLIM_INFINITY,
        };
        // SAFETY: a structure of the type of the call, and no place for the old limits.
        let result = unsafe { libc::prlimit(self.number, libc::RLIMIT_CPU, &time, null_mut()) };
        check(result, "giving the process more time").map(drop)
    }

    /// What it has used.
    pub fn usage(&self) -> Usage {
        let read =
            |name| std::fs::read_to_string(format!("/proc/{}/{name}", self.number)).unwrap_or_default();
        let memory = account::own_memory(&read("status")).unwrap_or(0);
        // SAFETY: takes a number.
        let ticks_in_a_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        Usage {
            memory,
            memory_peak: self.memory_peak.fetch_max(memory, Ordering::Relaxed).max(memory),
            time: Duration::from_secs_f64(
                account::ticks(&read("stat")).unwrap_or(0) as f64 / ticks_in_a_second,
            ),
        }
    }

    /// How it ended, if it has.
    pub fn ending(&self, wait: Duration) -> Option<String> {
        let begin = Instant::now();
        loop {
            if let Ok(Some(status)) = self.child().try_wait() {
                return Some(match (status.signal(), status.code()) {
                    (Some(libc::SIGKILL), _) => "it was ended".to_owned(),
                    (Some(libc::SIGXCPU), _) => "it used up its processor time (SIGXCPU)".to_owned(),
                    (Some(libc::SIGSEGV | libc::SIGBUS), _) => {
                        "it read or wrote where it has no memory".to_owned()
                    }
                    (Some(signal), _) => format!("it ended with the signal {signal}"),
                    (None, Some(0)) => "it ended by itself".to_owned(),
                    (None, code) => format!("it ended with the code {}", code.unwrap_or(-1)),
                });
            }
            if begin.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.end();
        // or its number would stay in use
        let _ = self.child().wait();
    }
}

/// The copy of the interpreter for the sandbox: here folders are given as they are, and nothing has to be changed.
pub(crate) fn open_to_sandbox(_folder: &Path) -> Result<(), SandboxError> {
    Ok(())
}

/// In the process: takes what [`start`] has left for it.
pub(crate) fn inherit(arguments: &mut dyn Iterator<Item = String>) -> Result<Inherited, SandboxError> {
    let mut number = || {
        let number = arguments.next().and_then(|text| text.parse::<usize>().ok());
        number.ok_or_else(|| SandboxError::Leaky("the process wasn't started by the game".to_owned()))
    };
    let descriptors = [number()?, number()?, number()?];
    let size = number()?;
    let mut taken = [None, None, None];
    for (place, value) in taken.iter_mut().zip(descriptors) {
        let descriptor = c_int::try_from(value).unwrap_or(-1);
        // SAFETY: a number only: this asks whether there is such a descriptor.
        check(
            unsafe { libc::fcntl(descriptor, libc::F_GETFD) },
            "a descriptor from the game",
        )?;
        *place = Some(owned(descriptor));
    }
    let [Some(input), Some(output), Some(memory)] = taken else {
        return Err(SandboxError::Leaky(
            "the process wasn't started by the game".to_owned(),
        ));
    };
    Ok(Inherited {
        input: File::from(input),
        output: File::from(output),
        pictures: map(&memory, size)?,
    })
}

/// In the process, before the interpreter is loaded: takes the rights to files away.
pub(crate) fn seal(runtime: &Path) -> Result<(), SandboxError> {
    // SAFETY: numbers only.
    if unsafe { libc::prctl(libc::PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) } != 1 {
        return Err(SandboxError::Leaky(
            "it could get rights from other programs".to_owned(),
        ));
    }
    leave_files(runtime)
}

/// In the process, when the interpreter is loaded, and before anything of a stranger is read: takes most calls of the
/// system away, and makes sure that what is to be refused is refused.
pub(crate) fn seal_for_good(canary: Canary) -> Result<(), SandboxError> {
    leave_calls()?;
    for file in [canary, Path::new("/etc/passwd")] {
        match File::open(file) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
            Err(error) => return Err(SandboxError::system("trying a file it must not read", error)),
            Ok(_) => {
                return Err(SandboxError::Leaky(format!(
                    "it can read a file which it must not: {}",
                    file.display()
                )));
            }
        }
    }
    // SAFETY: numbers only.
    let socket = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if socket >= 0 {
        drop(owned(socket));
        return Err(SandboxError::Leaky("it can open a socket".to_owned()));
    }
    Ok(())
}
