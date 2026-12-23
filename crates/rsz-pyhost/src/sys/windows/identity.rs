// SPDX-License-Identifier: MPL-2.0
//! Who the process is for Windows: the AppContainer, the tokens, and the folder granted to them.

use std::ffi::c_void;
use std::io;
use std::mem::size_of_val;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GENERIC_EXECUTE, GENERIC_READ, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GRANT_ACCESS, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID,
    TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows_sys::Win32::Security::{
    ACL, CONTAINER_INHERIT_ACE, CreateRestrictedToken, CreateWellKnownSid, DACL_SECURITY_INFORMATION,
    DISABLE_MAX_PRIVILEGE, DuplicateTokenEx, EqualSid, FreeSid, GetTokenInformation, OBJECT_INHERIT_ACE,
    PSID, SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, SecurityImpersonation, TOKEN_ALL_ACCESS,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_QUERY, TOKEN_USER, TokenCapabilities,
    TokenGroups, TokenImpersonation, TokenIsAppContainer, TokenRestrictedSids, TokenUser,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::{SandboxError, check, handle, owned, wide};

/// The name the identity of the sandbox is made of; the same name gives the same identity on every computer.
const CONTAINER: &str = "RuSzyna.Screens";

/// A second identity, `S-1-5-80-…` as those of the services of Windows, of which the numbers are made of the name in
/// the same way. The token of the process is restricted to it; the system doesn't take that of an AppContainer for
/// this.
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
pub(super) struct Identity(PSID);

impl Identity {
    pub fn new() -> Result<Self, SandboxError> {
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
    /// The documented way (`CreateAppContainerProfile` and `SECURITY_CAPABILITIES`) leaves folders in the player's
    /// profile and entries in the registry behind. This one, which browsers have used since Windows 8, leaves
    /// nothing. Whether the result is what it should be is asked of the system afterwards, so a change of Windows
    /// can't go unnoticed.
    pub fn tokens(&self) -> Result<Tokens, SandboxError> {
        let mut own: HANDLE = null_mut();
        let wanted = TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY;
        // SAFETY: a handle which stands for this process, and a place for the result.
        check(
            unsafe { OpenProcessToken(GetCurrentProcess(), wanted, &mut own) },
            "the token of the game",
        )?;
        let own = owned(own, "the token of the game")?;

        // At the start: what the player is granted, without the administrator. As the second token is a restricted
        // one, this must be one too, or the thread may not use it; restricted to all that the player is, it is as
        // good as before.
        let user = token_information(&own, TokenUser)?;
        let groups = token_information(&own, TokenGroups)?;
        // SAFETY: the structures of the two classes, just written by the system, with as many groups as they say.
        let everything: Vec<SID_AND_ATTRIBUTES> = unsafe {
            let groups = &*groups.as_ptr().cast::<TOKEN_GROUPS>();
            let list = std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize);
            let granted = list
                .iter()
                .filter(|group| group.Attributes & SE_GROUP_INTEGRITY as u32 == 0);
            [(*user.as_ptr().cast::<TOKEN_USER>()).User.Sid]
                .into_iter()
                .chain(granted.map(|group| group.Sid))
                .map(|sid| SID_AND_ATTRIBUTES {
                    Sid: sid,
                    Attributes: 0,
                })
                .collect()
        };
        let first = self.contained(&smaller(&own, &everything)?)?;
        let mut starting: HANDLE = null_mut();
        // SAFETY: a live token and a place for the result.
        let result = unsafe {
            DuplicateTokenEx(
                handle(&first),
                TOKEN_ALL_ACCESS,
                null(),
                SecurityImpersonation,
                TokenImpersonation,
                &mut starting,
            )
        };
        check(result, "the token for the start")?;
        let starting = owned(starting, "the token for the start")?;

        // For the rest: what is granted to the player and by name to the sandbox, which is the folder of the
        // interpreter.
        let only = SID_AND_ATTRIBUTES {
            Sid: name_of_its_own(),
            Attributes: 0,
        };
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
            GetProcAddress(
                GetModuleHandleW(wide("ntdll.dll").as_ptr()),
                c"NtCreateLowBoxToken".as_ptr().cast(),
            )
        };
        let function = function.ok_or(SandboxError::Unsupported("this Windows has no AppContainer"))?;
        // SAFETY: the function of that name has this type.
        let create = unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateLowBoxToken>(function)
        };
        let mut contained: HANDLE = null_mut();
        // SAFETY: as declared above; no capabilities and no handles.
        let status = unsafe {
            create(
                &mut contained,
                handle(token),
                TOKEN_ALL_ACCESS,
                null(),
                self.0,
                0,
                null(),
                0,
                null(),
            )
        };
        if status < 0 {
            let error = io::Error::other(format!("status {:#X}", status as u32));
            return Err(SandboxError::system("the token of the AppContainer", error));
        }
        owned(contained, "the token of the AppContainer")
    }
}

/// What the process may do.
pub(super) struct Tokens {
    /// Used by its first thread while the interpreter and the system's libraries are loaded, before any script.
    pub starting: OwnedHandle,
    /// That of the process.
    pub lasting: OwnedHandle,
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
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            administrators.as_mut_ptr().cast(),
            &mut size,
        )
    };
    check(result, "the identity of the administrators")?;
    let denied = SID_AND_ATTRIBUTES {
        Sid: administrators.as_mut_ptr().cast(),
        Attributes: 0,
    };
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

/// Asks the system whether a process has a token as those of [`Identity::tokens`].
pub(super) fn token_is_confined(process: HANDLE) -> Result<(), SandboxError> {
    let mut token: HANDLE = null_mut();
    // SAFETY: a live process and a place for the result.
    check(
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) },
        "the token of the process",
    )?;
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
    // SAFETY: the structure of this class, just written by the system; the first group is only looked at when there
    // is one.
    let is_narrow = unsafe {
        let only = &*only.as_ptr().cast::<TOKEN_GROUPS>();
        only.GroupCount == 1 && EqualSid(only.Groups[0].Sid, name_of_its_own()) != 0
    };
    if !is_narrow {
        return Err(SandboxError::Leaky(
            "more is granted to it than its own folder".to_owned(),
        ));
    }
    Ok(())
}
