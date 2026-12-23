// SPDX-License-Identifier: MPL-2.0
//! The sandbox on Windows: a less privileged AppContainer without a single capability, in a job.
//!
//! - The AppContainer takes away files, registry, network (also that of this computer) and the objects of other processes. What
//!   is left is granted to its identity, which is the folder of the interpreter ([`open_to_sandbox`]), or to every AppContainer: the
//!   folders of Windows and of the programs.
//! - A restricted token takes away the latter. As the process has to load the system's libraries first, its first thread has a second
//!   token for that, which it lets go before it reads anything of a stranger ([`seal_for_good`]).
//! - The job allows one process, so much memory, so much processor time, and ends the process with the game.
//! - The policies of the process take away other processes, plug-ins of the system, code made while running and libraries from the
//!   network.
//!
//! One thing more would be possible: to take away the part of the kernel for windows (`win32k`). Pillow's library is linked with
//! `user32` and `gdi32`, which don't load without it, and Windows refuses to take it away afterwards. So a script can call it;
//! the job keeps it from the clipboard, the desktop and the windows of others.

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::mem::{size_of, size_of_val};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, GENERIC_EXECUTE, GENERIC_READ, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    LocalFree, SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GRANT_ACCESS, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID,
    TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows_sys::Win32::Security::{
    ACL, CONTAINER_INHERIT_ACE, CreateRestrictedToken, CreateWellKnownSid, DACL_SECURITY_INFORMATION,
    DISABLE_MAX_PRIVILEGE, DuplicateTokenEx, EqualSid, FreeSid, GetTokenInformation, OBJECT_INHERIT_ACE, PSID, RevertToSelf,
    SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, SecurityImpersonation, TOKEN_ALL_ACCESS, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_QUERY, TOKEN_USER, TokenCapabilities, TokenGroups, TokenImpersonation,
    TokenIsAppContainer, TokenRestrictedSids, TokenUser, WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, IsProcessInJob, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE, JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
    JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PRIORITY_CLASS, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_LIMIT_PROCESS_TIME, JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
    JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
    JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectBasicUIRestrictions, JobObjectCpuRateControlInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEM_COMMIT, MapViewOfFile, PAGE_READWRITE, SEC_RESERVE,
    UnmapViewOfFile, VirtualAlloc,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows_sys::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcessToken,
    PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
    PROCESS_INFORMATION, ResumeThread, STARTUPINFOEXW, SetThreadToken,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::{Canary, Inherited, ProcessLimits, SandboxError, SharedMemory, Started, Usage};

/// The name the identity of the sandbox is made of; the same name gives the same identity on every computer.
const CONTAINER: &str = "RuSzyna.Screens";

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED`
const NO_CHILD_PROCESSES: u32 = 1;
/// `PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT`: not even what is granted to all AppContainers.
const LESS_PRIVILEGED: u32 = 1;

/// `PROCESS_CREATION_MITIGATION_POLICY_*_ALWAYS_ON`, each a field of four bits.
const MITIGATIONS: u64 = 1 // no execution of data
    | 1 << 12 // the heap ends the process when damaged
    | 1 << 16 // addresses at random, from the bottom
    | 1 << 20 // and with many bits
    | 1 << 24 // a wrong handle ends the process
    | 1 << 32 // no plug-ins of the system
    | 1 << 36 // no code made while running
    | 1 << 48 // no other fonts than those of the system
    | 1 << 52 // no libraries from the network
    | 1 << 56 // nor from places a restricted process writes to
    | 1 << 60; // the system's libraries before others

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn check(result: i32, step: &'static str) -> Result<(), SandboxError> {
    if result == 0 { Err(SandboxError::last(step)) } else { Ok(()) }
}

fn handle(owner: &impl AsRawHandle) -> HANDLE {
    owner.as_raw_handle()
}

/// Takes a handle a call has just given.
fn owned(handle: HANDLE, step: &'static str) -> Result<OwnedHandle, SandboxError> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(SandboxError::last(step));
    }
    // SAFETY: a handle just made for us, which nobody else closes.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// A second identity, `S-1-5-80-…` as those of the services of Windows, of which the numbers are made of the name in the same way. The
/// token of the process is restricted to it; the system doesn't take that of an AppContainer for this.
static NAME_OF_ITS_OWN: [u32; 8] = [
    u32::from_le_bytes([1, 6, 0, 0]),
    u32::from_le_bytes([0, 0, 0, 5]),
    80,
    1657458157,
    1102333018,
    3274191973,
    1850440594,
    4026770349,
];

fn name_of_its_own() -> PSID {
    // the system takes a pointer it could write to, and doesn't
    NAME_OF_ITS_OWN.as_ptr().cast_mut().cast()
}

/// The identity of the sandbox.
struct Identity(PSID);

impl Identity {
    fn new() -> Result<Self, SandboxError> {
        let mut sid: PSID = null_mut();
        // SAFETY: a text ending with 0, and a place for the result.
        let result = unsafe { DeriveAppContainerSidFromAppContainerName(wide(CONTAINER).as_ptr(), &mut sid) };
        if result != 0 || sid.is_null() {
            let error = io::Error::from_raw_os_error(result & 0xffff);
            return Err(SandboxError::system("the identity of the AppContainer", error));
        }
        Ok(Self(sid))
    }

    /// The two tokens of the process, both in the AppContainer.
    ///
    /// The documented way (`CreateAppContainerProfile` and `SECURITY_CAPABILITIES`) leaves folders in the player's profile
    /// and entries in the registry behind. This one, which browsers have used since Windows 8, leaves nothing. Whether the
    /// result is what it should be is asked of the system afterwards, so a change of Windows can't go unnoticed.
    fn tokens(&self) -> Result<Tokens, SandboxError> {
        let mut own: HANDLE = null_mut();
        let wanted = TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY;
        // SAFETY: a handle which stands for this process, and a place for the result.
        check(unsafe { OpenProcessToken(GetCurrentProcess(), wanted, &mut own) }, "the token of the game")?;
        let own = owned(own, "the token of the game")?;

        // At the start: what the player is granted, without the administrator. As the second token is a restricted one, this must be one too,
        // or the thread may not use it; restricted to all that the player is, it is as good as before.
        let user = token_information(&own, TokenUser)?;
        let groups = token_information(&own, TokenGroups)?;
        // SAFETY: the structures of the two classes, just written by the system, with as many groups as they say.
        let everything: Vec<SID_AND_ATTRIBUTES> = unsafe {
            let groups = &*groups.as_ptr().cast::<TOKEN_GROUPS>();
            let list = std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize);
            let granted = list.iter().filter(|group| group.Attributes & SE_GROUP_INTEGRITY as u32 == 0);
            [(*user.as_ptr().cast::<TOKEN_USER>()).User.Sid]
                .into_iter()
                .chain(granted.map(|group| group.Sid))
                .map(|sid| SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0 })
                .collect()
        };
        let first = self.contained(&smaller(&own, &everything)?)?;
        let mut starting: HANDLE = null_mut();
        // SAFETY: a live token and a place for the result.
        let result = unsafe {
            DuplicateTokenEx(handle(&first), TOKEN_ALL_ACCESS, null(), SecurityImpersonation, TokenImpersonation, &mut starting)
        };
        check(result, "the token for the start")?;
        let starting = owned(starting, "the token for the start")?;

        // For the rest: what is granted to the player and by name to the sandbox, which is the folder of the interpreter.
        let only = SID_AND_ATTRIBUTES { Sid: name_of_its_own(), Attributes: 0 };
        let lasting = self.contained(&smaller(&own, &[only])?)?;
        Ok(Tokens { starting, lasting })
    }

    /// Puts a token into the AppContainer, without a single capability.
    fn contained(&self, token: &OwnedHandle) -> Result<OwnedHandle, SandboxError> {
        type CreateLowBoxToken = unsafe extern "system" fn(
            *mut HANDLE,
            HANDLE,
            u32,
            *const c_void,
            PSID,
            u32,
            *const SID_AND_ATTRIBUTES,
            u32,
            *const HANDLE,
        ) -> i32;
        // SAFETY: a library every process has, and names ending with 0.
        let function = unsafe {
            GetProcAddress(GetModuleHandleW(wide("ntdll.dll").as_ptr()), c"NtCreateLowBoxToken".as_ptr().cast())
        };
        let function = function.ok_or(SandboxError::Unsupported("this Windows has no AppContainer"))?;
        // SAFETY: the function of that name has this type.
        let create = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateLowBoxToken>(function) };
        let mut contained: HANDLE = null_mut();
        // SAFETY: as declared above; no capabilities and no handles.
        let status = unsafe {
            create(&mut contained, handle(token), TOKEN_ALL_ACCESS, null(), self.0, 0, null(), 0, null())
        };
        if status < 0 {
            let error = io::Error::other(format!("status {:#X}", status as u32));
            return Err(SandboxError::system("the token of the AppContainer", error));
        }
        owned(contained, "the token of the AppContainer")
    }
}

/// What the process may do.
struct Tokens {
    /// Used by its first thread while the interpreter and the system's libraries are loaded, before any script.
    starting: OwnedHandle,
    /// That of the process.
    lasting: OwnedHandle,
}

/// What the system says of a token.
fn token_information(token: &OwnedHandle, class: i32) -> Result<Vec<u64>, SandboxError> {
    let mut size = 0;
    // SAFETY: asks for the size only, which is told as an error.
    unsafe { GetTokenInformation(handle(token), class, null_mut(), 0, &mut size) };
    let mut buffer = vec![0_u64; (size as usize).div_ceil(8).max(8)];
    let size = size_of_val(buffer.as_slice()) as u32;
    // SAFETY: a buffer of the size given, aligned as the structures want it.
    let result =
        unsafe { GetTokenInformation(handle(token), class, buffer.as_mut_ptr().cast(), size, &mut { 0 }) };
    check(result, "asking what a token is")?;
    Ok(buffer)
}

/// A token without the administrator and every privilege, for which only counts what is granted to one of `only`, too.
fn smaller(token: &OwnedHandle, only: &[SID_AND_ATTRIBUTES]) -> Result<OwnedHandle, SandboxError> {
    let mut administrators = [0_u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut size = size_of_val(&administrators) as u32;
    // SAFETY: a buffer of the size given, as large as the largest identity.
    let result = unsafe {
        CreateWellKnownSid(WinBuiltinAdministratorsSid, null_mut(), administrators.as_mut_ptr().cast(), &mut size)
    };
    check(result, "the identity of the administrators")?;
    let denied = SID_AND_ATTRIBUTES { Sid: administrators.as_mut_ptr().cast(), Attributes: 0 };
    let mut smaller: HANDLE = null_mut();
    // SAFETY: a live token, lists of the lengths given, and a place for the result.
    let result = unsafe {
        CreateRestrictedToken(
            handle(token),
            DISABLE_MAX_PRIVILEGE,
            1,
            &denied,
            0,
            null(),
            only.len() as u32,
            only.as_ptr(),
            &mut smaller,
        )
    };
    check(result, "taking away the privileges")?;
    owned(smaller, "taking away the privileges")
}

impl Drop for Identity {
    fn drop(&mut self) {
        // SAFETY: allocated by the system for us, freed once.
        unsafe { FreeSid(self.0) };
    }
}

/// Lets the sandbox read what is in the folder, and what will be put into it. The folder is ours, never the player's
/// installation.
pub(crate) fn open_to_sandbox(folder: &Path) -> Result<(), SandboxError> {
    let identity = Identity::new()?;
    let name = wide(folder);
    let mut old: *mut ACL = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: the name ends with 0, the pointers are places for the results.
    let error = unsafe {
        windows_sys::Win32::Security::Authorization::GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut old,
            null_mut(),
            &mut descriptor,
        )
    };
    if error != 0 {
        return Err(SandboxError::system(
            "reading the rights of the interpreter's folder",
            io::Error::from_raw_os_error(error as i32),
        ));
    }
    let entry = |sid: PSID| EXPLICIT_ACCESS_W {
        grfAccessPermissions: GENERIC_READ | GENERIC_EXECUTE,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstrName: sid.cast(),
            ..TRUSTEE_W::default()
        },
    };
    // both are asked for: that of the AppContainer, and the one the token is restricted to
    let entries = [entry(identity.0), entry(name_of_its_own())];
    let mut new: *mut ACL = null_mut();
    // SAFETY: two entries, the list just read, a place for the result.
    let mut error = unsafe { SetEntriesInAclW(entries.len() as u32, entries.as_ptr(), old, &mut new) };
    if error == 0 {
        // SAFETY: a name ending with 0 and the list just made.
        error = unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new,
                null(),
            )
        };
    }
    // SAFETY: both allocated by the system for us; null is allowed.
    unsafe {
        LocalFree(new.cast());
        LocalFree(descriptor);
    }
    if error != 0 {
        return Err(SandboxError::system(
            "opening the interpreter's folder to the sandbox",
            io::Error::from_raw_os_error(error as i32),
        ));
    }
    Ok(())
}

/// The attributes a process is made with.
struct Attributes {
    list: Vec<usize>,
}

impl Attributes {
    fn new(count: u32) -> Result<Self, SandboxError> {
        let mut size = 0;
        // SAFETY: asks for the size only, which is told as an error.
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        let mut list = vec![0_usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: as many bytes as asked for, aligned as a pointer.
        let result = unsafe { InitializeProcThreadAttributeList(list.as_mut_ptr().cast(), count, 0, &mut size) };
        check(result, "the attributes of the process")?;
        Ok(Self { list })
    }

    /// # Safety
    /// `value` lives until the process is made: the list keeps the pointer.
    unsafe fn set<T: ?Sized>(&mut self, attribute: u32, value: &T, step: &'static str) -> Result<(), SandboxError> {
        // SAFETY: an initialised list; the value is of the size given and lives as long as the caller says.
        let result = unsafe {
            UpdateProcThreadAttribute(
                self.pointer(),
                0,
                attribute as usize,
                (&raw const *value).cast(),
                size_of_val(value),
                null_mut(),
                null(),
            )
        };
        check(result, step)
    }

    fn pointer(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.list.as_mut_ptr().cast()
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: an initialised list.
        unsafe { DeleteProcThreadAttributeList(self.pointer()) };
    }
}

/// The process and the job it lives in. Dropping it ends the process.
pub(crate) struct Process {
    process: OwnedHandle,
    job: OwnedHandle,
    limits: ProcessLimits,
}

fn ticks(time: Duration) -> i64 {
    i64::try_from(time.as_nanos() / 100).unwrap_or(i64::MAX)
}

fn set_job<T>(job: &OwnedHandle, class: i32, value: &T, step: &'static str) -> Result<(), SandboxError> {
    // SAFETY: the value is of the type which belongs to the class.
    let result = unsafe {
        SetInformationJobObject(handle(job), class, (&raw const *value).cast(), size_of::<T>() as u32)
    };
    check(result, step)
}

fn set_limits(job: &OwnedHandle, limits: &ProcessLimits) -> Result<(), SandboxError> {
    let mut value = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let basic = &mut value.BasicLimitInformation;
    basic.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        | JOB_OBJECT_LIMIT_JOB_MEMORY
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_PRIORITY_CLASS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_PROCESS_TIME;
    basic.ActiveProcessLimit = 1;
    basic.PerProcessUserTimeLimit = ticks(limits.time);
    basic.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS;
    let memory = usize::try_from(limits.memory).unwrap_or(usize::MAX);
    value.ProcessMemoryLimit = memory;
    value.JobMemoryLimit = memory;
    set_job(job, JobObjectExtendedLimitInformation, &value, "the limits of the job")
}

fn new_job(limits: &ProcessLimits) -> Result<OwnedHandle, SandboxError> {
    // SAFETY: without a name and with the default rights.
    let job = owned(unsafe { CreateJobObjectW(null(), null()) }, "the job")?;
    set_limits(&job, limits)?;
    let windows = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    set_job(&job, JobObjectBasicUIRestrictions, &windows, "keeping the job from the windows")?;
    let processors = std::thread::available_parallelism().map_or(1, |count| count.get() as u32);
    let mut rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
        ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
        ..JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default()
    };
    // in hundredths of a percent of all processors
    rate.Anonymous.CpuRate = (limits.processor * 10 / processors).clamp(1, 10_000);
    set_job(&job, JobObjectCpuRateControlInformation, &rate, "the share of the processor")?;
    Ok(job)
}

/// A pipe of which the process gets the end `theirs`.
fn pipe() -> Result<(io::PipeReader, io::PipeWriter), SandboxError> {
    io::pipe().map_err(|error| SandboxError::system("a pipe", error))
}

fn let_inherit(owner: &impl AsRawHandle) -> Result<(), SandboxError> {
    // SAFETY: a live handle.
    let result = unsafe { SetHandleInformation(handle(owner), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    check(result, "a handle for the process")
}

fn new_mapping(size: usize) -> Result<(OwnedHandle, SharedMemory), SandboxError> {
    let size64 = size as u64;
    // SAFETY: memory of the page file, without a name; only reserved, so that it costs nothing until it is used.
    let section = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            null(),
            PAGE_READWRITE | SEC_RESERVE,
            (size64 >> 32) as u32,
            size64 as u32,
            null(),
        )
    };
    let section = owned(section, "the memory of the pictures")?;
    let memory = map(&section, size)?;
    Ok((section, memory))
}

fn map(section: &OwnedHandle, size: usize) -> Result<SharedMemory, SandboxError> {
    // SAFETY: maps the whole section at a place of the system's choice.
    let view = unsafe { MapViewOfFile(handle(section), FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, size) };
    let base = NonNull::new(view.Value.cast::<u8>())
        .ok_or_else(|| SandboxError::last("mapping the memory of the pictures"))?;
    // SAFETY: a mapping of that size, aligned to 64 KiB, which nobody else unmaps.
    Ok(unsafe { SharedMemory::from_mapping(base, size) })
}

pub(super) fn unmap(base: NonNull<u8>, _size: usize) {
    // SAFETY: the address MapViewOfFile gave; unmapped once, by the owner.
    unsafe {
        UnmapViewOfFile(windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
            Value: base.as_ptr().cast(),
        })
    };
}

impl SharedMemory {
    /// Memory only this process sees.
    #[cfg(test)]
    pub(crate) fn private(size: usize) -> Result<Self, SandboxError> {
        Ok(new_mapping(size)?.1)
    }

    /// Puts memory behind that place, for both processes.
    pub(crate) fn provide(&self, offset: usize, size: usize) -> io::Result<()> {
        if !self.holds(offset, size) {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        if size == 0 {
            return Ok(());
        }
        // SAFETY: inside of our view of a reserved section, as just checked; doing it again changes nothing.
        let result = unsafe {
            VirtualAlloc(self.base().as_ptr().add(offset).cast(), size, MEM_COMMIT, PAGE_READWRITE)
        };
        if result.is_null() { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}

/// Variables of the process: what the system's libraries can't do without, and nothing which tells of the player.
fn environment() -> Vec<u16> {
    let mut folder = [0_u16; 260];
    // SAFETY: a buffer of the size given.
    let length = unsafe { GetWindowsDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
    let folder = folder.get(..length).unwrap_or_default();
    let mut block = Vec::new();
    for name in ["SystemRoot=", "windir="] {
        block.extend(name.encode_utf16());
        block.extend(folder);
        block.push(0);
    }
    block.push(0);
    block
}

/// An argument in quotes, as the C library of the process takes it apart.
fn quoted(argument: &OsStr) -> Vec<u16> {
    let mut result = vec![u16::from(b'"')];
    let mut slashes = 0;
    for unit in argument.encode_wide() {
        if unit == u16::from(b'\\') {
            slashes += 1;
        } else {
            if unit == u16::from(b'"') {
                result.extend(std::iter::repeat_n(u16::from(b'\\'), slashes + 1));
            }
            slashes = 0;
        }
        result.push(unit);
    }
    result.extend(std::iter::repeat_n(u16::from(b'\\'), slashes));
    result.push(u16::from(b'"'));
    result
}

/// Starts the program without rights. It gets the handles as its first arguments, then `arguments`.
pub(crate) fn start(
    program: &Path,
    arguments: &[&OsStr],
    limits: ProcessLimits,
    pictures: usize,
) -> Result<Started, SandboxError> {
    let identity = Identity::new()?;
    let job = new_job(&limits)?;
    let (their_input, input) = pipe()?;
    let (output, their_output) = pipe()?;
    let (section, memory) = new_mapping(pictures)?;
    let_inherit(&their_input)?;
    let_inherit(&their_output)?;
    let_inherit(&section)?;

    let tokens = identity.tokens()?;
    let handles = [handle(&their_input), handle(&their_output), handle(&section)];
    let jobs = [handle(&job)];
    let mitigations = MITIGATIONS;
    let mut attributes = Attributes::new(5)?;
    // SAFETY: all the values live until the end of this function, and the process is made in it.
    unsafe {
        attributes.set(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            &LESS_PRIVILEGED,
            "the smaller AppContainer",
        )?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles, "the handles of the process")?;
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs, "the job of the process")?;
        attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &mitigations, "the policies of the process")?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            &NO_CHILD_PROCESSES,
            "the policy on other processes",
        )?;
    }

    let mut line = quoted(program.as_os_str());
    let values = [
        handles[0].addr().to_string(),
        handles[1].addr().to_string(),
        handles[2].addr().to_string(),
        pictures.to_string(),
    ];
    for argument in values.iter().map(OsStr::new).chain(arguments.iter().copied()) {
        line.push(u16::from(b' '));
        line.extend(quoted(argument));
    }
    line.push(0);

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.lpAttributeList = attributes.pointer();
    let mut made = PROCESS_INFORMATION::default();
    let mut windows_folder = environment();
    let system = {
        // the folder the process starts in: not that of the game, which it can't open
        let end = windows_folder.iter().position(|&unit| unit == 0).unwrap_or(0);
        let start = "SystemRoot=".len();
        let mut folder = windows_folder.get(start..end).unwrap_or_default().to_vec();
        folder.extend("\\System32".encode_utf16());
        folder.push(0);
        folder
    };
    // SAFETY: texts ending with 0, a command line which may be written to, an environment in UTF-16 ending with two zeros, and
    // a startup structure with its attributes.
    let result = unsafe {
        CreateProcessAsUserW(
            handle(&tokens.lasting),
            wide(program).as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS | CREATE_SUSPENDED,
            windows_folder.as_mut_ptr().cast::<c_void>(),
            system.as_ptr(),
            &startup.StartupInfo,
            &mut made,
        )
    };
    check(result, "starting the process of the screens")?;
    let process = Process { process: owned(made.hProcess, "the process")?, job, limits };
    let thread = owned(made.hThread, "the thread of the process")?;
    // it hasn't run yet: only a process which is confined ever does
    process.confirm()?;
    load_with_one_thread(&process.process)?;
    // SAFETY: the thread just made, and a token for it.
    let result = unsafe { SetThreadToken(&handle(&thread), handle(&tokens.starting)) };
    check(result, "the rights for the start")?;
    // SAFETY: the thread just made.
    if unsafe { ResumeThread(handle(&thread)) } == u32::MAX {
        return Err(SandboxError::last("letting the process run"));
    }
    Ok(Started {
        input: File::from(OwnedHandle::from(input)),
        output: File::from(OwnedHandle::from(output)),
        pictures: memory,
        process,
    })
}

/// Tells the loader of a process which hasn't run yet to use its first thread only. Otherwise it loads libraries with several, and
/// only the first has the rights for the start.
///
/// The number is in the parameters of the process, at a place which has been the same since Windows 10. Would it ever
/// move, the process wouldn't start, which is told; it would never run with more rights.
fn load_with_one_thread(process: &OwnedHandle) -> Result<(), SandboxError> {
    type Query = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
    /// `PEB.ProcessParameters`
    const PARAMETERS: usize = 0x20;
    /// `RTL_USER_PROCESS_PARAMETERS.Length`
    const LENGTH: usize = 0x4;
    /// `RTL_USER_PROCESS_PARAMETERS.LoaderThreads`
    const LOADER_THREADS: usize = 0x40c;
    const STEP: &str = "keeping the loader of the process to one thread";

    fn peek<T: Default>(process: &OwnedHandle, address: usize) -> Result<T, SandboxError> {
        let mut value = T::default();
        // SAFETY: reads the memory of the other process into a number, or fails.
        let result = unsafe {
            ReadProcessMemory(
                handle(process),
                std::ptr::without_provenance(address),
                (&raw mut value).cast(),
                size_of::<T>(),
                null_mut(),
            )
        };
        check(result, STEP)?;
        Ok(value)
    }

    // SAFETY: a library every process has, and names ending with 0.
    let function = unsafe {
        GetProcAddress(GetModuleHandleW(wide("ntdll.dll").as_ptr()), c"NtQueryInformationProcess".as_ptr().cast())
    };
    let function = function.ok_or(SandboxError::Unsupported("this Windows doesn't tell of processes"))?;
    // `PROCESS_BASIC_INFORMATION`, of which the second is the address of the PEB
    let mut basic = [0_usize; 6];
    // SAFETY: the function of that name has this type; a buffer of the size of the structure.
    let status = unsafe {
        let query = std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(function);
        query(handle(process), 0, basic.as_mut_ptr().cast(), size_of_val(&basic) as u32, null_mut())
    };
    if status < 0 {
        return Err(SandboxError::system(STEP, io::Error::other(format!("status {:#X}", status as u32))));
    }
    let parameters: usize = peek(process, basic[1] + PARAMETERS)?;
    let length: u32 = peek(process, parameters + LENGTH)?;
    let threads: u32 = peek(process, parameters + LOADER_THREADS)?;
    if (length as usize) < LOADER_THREADS + 4 || threads > 64 {
        return Err(SandboxError::Unsupported("this Windows starts processes in another way"));
    }
    let one = 1_u32;
    // SAFETY: writes the number into the memory of the other process, or fails.
    let result = unsafe {
        WriteProcessMemory(
            handle(process),
            std::ptr::without_provenance(parameters + LOADER_THREADS),
            (&raw const one).cast(),
            size_of_val(&one),
            null_mut(),
        )
    };
    check(result, STEP)
}

fn token_is_confined(process: HANDLE) -> Result<(), SandboxError> {
    let mut token: HANDLE = null_mut();
    // SAFETY: a live process and a place for the result.
    check(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }, "the token of the process")?;
    let token = owned(token, "the token of the process")?;
    // a number of 4 bytes, with zeros behind it
    if token_information(&token, TokenIsAppContainer)?.first() == Some(&0) {
        return Err(SandboxError::Leaky("it isn't in an AppContainer".to_owned()));
    }
    let capabilities = token_information(&token, TokenCapabilities)?;
    // SAFETY: the structure of this class, just written by the system.
    let count = unsafe { (*capabilities.as_ptr().cast::<TOKEN_GROUPS>()).GroupCount };
    if count != 0 {
        return Err(SandboxError::Leaky(format!("it has {count} capabilities")));
    }
    let only = token_information(&token, TokenRestrictedSids)?;
    // SAFETY: the structure of this class, just written by the system; the first group is only looked at when there is one.
    let is_narrow = unsafe {
        let only = &*only.as_ptr().cast::<TOKEN_GROUPS>();
        only.GroupCount == 1 && EqualSid(only.Groups[0].Sid, name_of_its_own()) != 0
    };
    if !is_narrow {
        return Err(SandboxError::Leaky("more is granted to it than its own folder".to_owned()));
    }
    Ok(())
}

impl Process {
    /// Asks the system, from outside, whether the process is what it was to be.
    fn confirm(&self) -> Result<(), SandboxError> {
        token_is_confined(handle(&self.process))?;
        let mut inside = 0;
        // SAFETY: live handles and a place for the result.
        let result = unsafe { IsProcessInJob(handle(&self.process), handle(&self.job), &mut inside) };
        check(result, "asking for the job of the process")?;
        if inside == 0 {
            return Err(SandboxError::Leaky("it isn't in its job".to_owned()));
        }
        Ok(())
    }

    /// Ends the process now.
    pub fn end(&self) {
        // SAFETY: our own job, in which there is this process only.
        unsafe { TerminateJobObject(handle(&self.job), 1) };
    }

    /// Gives it so much processor time beyond what it has used.
    pub fn allow_time(&self, more: Duration, used: Usage) -> Result<(), SandboxError> {
        let limits = ProcessLimits { time: used.time + more, ..self.limits };
        set_limits(&self.job, &limits)
    }

    /// What it has used.
    pub fn usage(&self) -> Usage {
        let mut usage = Usage::default();
        let mut times = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: structures which belong to the classes, of their sizes.
        unsafe {
            if QueryInformationJobObject(
                handle(&self.job),
                JobObjectBasicAccountingInformation,
                (&raw mut times).cast(),
                size_of_val(&times) as u32,
                null_mut(),
            ) != 0
            {
                let ticks = times.TotalUserTime.max(0) as u64 + times.TotalKernelTime.max(0) as u64;
                usage.time = Duration::from_nanos(ticks.saturating_mul(100));
            }
            if QueryInformationJobObject(
                handle(&self.job),
                JobObjectExtendedLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                null_mut(),
            ) != 0
            {
                usage.memory_peak = limits.PeakProcessMemoryUsed as u64;
            }
        }
        let mut memory: PROCESS_MEMORY_COUNTERS_EX = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of_val(&memory) as u32;
        // SAFETY: the longer structure, told by its size.
        let result = unsafe {
            GetProcessMemoryInfo(
                handle(&self.process),
                (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            )
        };
        if result != 0 {
            usage.memory = memory.PrivateUsage as u64;
        }
        usage
    }

    /// How it ended, if it has.
    pub fn ending(&self, wait: Duration) -> Option<String> {
        let milliseconds = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: a live handle.
        if unsafe { WaitForSingleObject(handle(&self.process), milliseconds) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0;
        // SAFETY: a live handle and a place for the result.
        unsafe { GetExitCodeProcess(handle(&self.process), &mut code) };
        Some(match code {
            0 => "it ended by itself".to_owned(),
            1 => "it was ended".to_owned(),
            0xc000_0005 => "it read or wrote where it has no memory (0xC0000005)".to_owned(),
            0xc000_0017 | 0xc000_012d => format!("it ran out of memory ({code:#X})"),
            0xc000_0044 | 0xc000_0113 | 0x0000_0718 => format!("it used up its processor time ({code:#X})"),
            0xc000_0135 | 0xc000_007b | 0xc000_0022 => format!("a library of the system is missing ({code:#X})"),
            _ => format!("it ended with the code {code:#X}"),
        })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.end();
    }
}

/// In the process: takes what [`start`] has left for it.
pub(crate) fn inherit(arguments: &mut dyn Iterator<Item = String>) -> Result<Inherited, SandboxError> {
    let missing = || SandboxError::Leaky("the process wasn't started by the game".to_owned());
    let mut number = || arguments.next().and_then(|text| text.parse::<usize>().ok());
    let input = number().ok_or_else(missing)?;
    let output = number().ok_or_else(missing)?;
    let section = number().ok_or_else(missing)?;
    let size = number().ok_or_else(missing)?;
    let take = |value: usize| owned(std::ptr::with_exposed_provenance_mut::<c_void>(value) as RawHandle, "a handle");
    let section = take(section)?;
    Ok(Inherited {
        input: File::from(take(input)?),
        output: File::from(take(output)?),
        pictures: map(&section, size)?,
    })
}

/// Libraries may name others by a manifest. The lookup asks for more than the sandbox has, and the interpreter's names only
/// those for windows, so the loader is told not to look.
fn without_manifests() {
    type SetProber = unsafe extern "system" fn(*const c_void, *const c_void, *const c_void);
    // SAFETY: a library every process has, and names ending with 0.
    let function = unsafe {
        GetProcAddress(GetModuleHandleW(wide("ntdll.dll").as_ptr()), c"LdrSetDllManifestProber".as_ptr().cast())
    };
    // without it the interpreter doesn't load, and that is told
    if let Some(function) = function {
        // SAFETY: the function of that name has this type, and takes nothing for no lookup; no other thread runs yet.
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, SetProber>(function)(null(), null(), null()) };
    }
}

/// In the process, before the interpreter is loaded: makes sure that it is confined.
pub(crate) fn seal(_runtime: &Path) -> Result<(), SandboxError> {
    // SAFETY: a handle which stands for this process.
    let process = unsafe { GetCurrentProcess() };
    token_is_confined(process)?;
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: no job named means that of this process; a structure which belongs to the class.
    let result = unsafe {
        QueryInformationJobObject(
            null_mut(),
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            size_of_val(&limits) as u32,
            null_mut(),
        )
    };
    check(result, "asking for the limits of the process")?;
    if limits.BasicLimitInformation.ActiveProcessLimit != 1 || limits.ProcessMemoryLimit == 0 {
        return Err(SandboxError::Leaky("the job has no limits".to_owned()));
    }
    without_manifests();
    Ok(())
}

/// In the process, when the interpreter and all the libraries of the system it needs are loaded, and before anything of a stranger is
/// read: lets go of the rights for the start, and makes sure that they are gone.
pub(crate) fn seal_for_good(canary: Canary) -> Result<(), SandboxError> {
    // SAFETY: takes nothing. The rights of this thread are then those of the process, for ever: it can open no other token.
    check(unsafe { RevertToSelf() }, "letting go of the rights for the start")?;
    let of_the_system = std::env::var_os("SystemRoot").map(|folder| Path::new(&folder).join("System32\\kernel32.dll"));
    let of_the_system = of_the_system.ok_or_else(|| SandboxError::Leaky("it doesn't know the system".to_owned()))?;
    for file in [canary, &of_the_system] {
        match File::open(file) {
            Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {}
            Err(error) => return Err(SandboxError::system("trying a file it must not read", error)),
            Ok(_) => {
                return Err(SandboxError::Leaky(format!("it can read a file which it must not: {}", file.display())));
            }
        }
    }
    Ok(())
}
