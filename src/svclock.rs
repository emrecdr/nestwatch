//! The service's permission list on Windows: read it, put the lock on, take it off.
//!
//! What the lock is and why it is shaped that way lives in [`crate::protection`], which also holds
//! the two permission lists as text and the check that reads one. This module is only the calls
//! that fetch and store them, so it is kept to plain sequences of Win32 calls with no decisions of
//! its own.
//!
//! **Windows-only, and excluded from mutation testing** in `.cargo/mutants.toml`, like
//! `service.rs`. The per-push mutation check runs on Linux, where none of this compiles, so every
//! mutant here would survive however good the tests were. New Windows-only code goes here rather
//! than into a mixed file for the same reason. It is verified on the PC instead, by the
//! `docs/WINDOWS-TESTING.md` section on the service lock.
//!
//! Every function opens its own handle with only the rights it needs. Windows checks rights when a
//! handle is opened, so asking for less is what lets `lift` work under the lock: an administrator
//! keeps *write DAC* there, and nothing else this module asks for.

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_MARKED_FOR_DELETE,
    HLOCAL, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ENUM_SERVICE_TYPE, OpenSCManagerW, OpenServiceW,
    QueryServiceObjectSecurity, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_AUTO_START,
    SERVICE_CHANGE_CONFIG, SERVICE_ERROR, SERVICE_NO_CHANGE, SetServiceObjectSecurity,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::protection::{LOCKED_DACL, UNLOCKED_DACL, lock_intact};

/// The standard rights to read and to replace an object's permission list. Their `windows`
/// constants live in `Win32_Storage_FileSystem`, which is not worth a feature for two numbers.
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;

/// A service-manager handle, closed when dropped.
struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful `OpenSCManagerW` or `OpenServiceW`, is owned by
        // this value alone, and is closed exactly once, here.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

/// An open service and the manager it was opened through. Fields drop in order, so the service
/// handle is closed before the manager's.
struct Opened {
    service: Handle,
    _manager: Handle,
}

/// What to do about a service that was deleted while something still held it open, the Services
/// console usually: it stays half-there until that lets go, and refuses every change meanwhile.
/// Also `install`'s explanation of Windows error 1072, so the two say the same thing.
pub const BEING_DELETED: &str = "A previous copy is still being deleted, and will not finish while \
     anything holds a handle to it. Close the Services window and Task Manager, wait a few seconds, \
     and run install again. A reboot always clears it.";

/// Whether `e` is Windows' error 1072, the state [`BEING_DELETED`] explains. Some Windows builds
/// return it when the service is opened, and the others when its permissions are changed.
fn being_deleted(e: &windows::core::Error) -> bool {
    e.code() == ERROR_SERVICE_MARKED_FOR_DELETE.to_hresult()
}

/// Open `service` with `access` only. `None` when no such service is registered.
fn open(service: &str, access: u32) -> Result<Option<Opened>> {
    // SAFETY: both names are null, meaning this machine and its active database; the call has no
    // other inputs.
    let manager = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
        .context("connecting to the service manager")?;
    let manager = Handle(manager);
    let name = HSTRING::from(service);
    // SAFETY: `manager.0` is the live handle opened above, and `name` outlives the call.
    match unsafe { OpenServiceW(manager.0, &name, access) } {
        Ok(handle) => Ok(Some(Opened {
            service: Handle(handle),
            _manager: manager,
        })),
        Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
        Err(e) if being_deleted(&e) => bail!("{service}: {BEING_DELETED}"),
        Err(e) => Err(e).with_context(|| format!("opening {service}")),
    }
}

/// The permission list of `service`, as SDDL: the DACL only, which is all
/// [`crate::protection::lock_intact`] reads.
pub fn read_dacl(service: &str) -> Result<String> {
    let Some(opened) = open(service, READ_CONTROL)? else {
        bail!("{service} is not installed");
    };
    let handle = opened.service.0;

    // Asked for the size first: the call fails with "insufficient buffer" and says how much.
    let mut needed = 0u32;
    // SAFETY: a null descriptor with a size of 0 is the documented way to ask for the size;
    // `needed` is a live `u32` for the call to write.
    match unsafe {
        QueryServiceObjectSecurity(handle, DACL_SECURITY_INFORMATION.0, None, 0, &mut needed)
    } {
        Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
        Err(e) => return Err(e).context("reading the service's permissions"),
        Ok(()) => bail!("the service reported a permission list of no size"),
    }

    // `u64`s rather than bytes, so the buffer is aligned for the descriptor's 32-bit fields.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    let descriptor = PSECURITY_DESCRIPTOR(buffer.as_mut_ptr().cast());
    // SAFETY: `descriptor` points at `buffer`, which holds at least `needed` bytes and lives until
    // the end of this function, past every use of `descriptor`.
    unsafe {
        QueryServiceObjectSecurity(
            handle,
            DACL_SECURITY_INFORMATION.0,
            Some(descriptor),
            needed,
            &mut needed,
        )
    }
    .context("reading the service's permissions")?;

    let mut text = PWSTR::null();
    // SAFETY: `descriptor` is the valid self-relative descriptor the call above filled in; `text`
    // receives a string the system allocates, freed below with `LocalFree` as documented.
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            None,
        )
    }
    .context("turning the service's permissions into text")?;
    // SAFETY: `text` is the null-terminated string the conversion above returned.
    let sddl = unsafe { text.to_string() };
    // SAFETY: `text` was allocated by the conversion with `LocalAlloc`, is not used after this,
    // and is freed once.
    let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sddl.context("the service's permissions were not valid text")
}

/// Replace the permission list of `service` with `sddl`. `false` when there is no such service.
fn apply(service: &str, sddl: &str) -> Result<bool> {
    let Some(opened) = open(service, WRITE_DAC)? else {
        return Ok(false);
    };
    let text = HSTRING::from(sddl);
    let mut descriptor = PSECURITY_DESCRIPTOR(std::ptr::null_mut());
    // SAFETY: `text` is a valid null-terminated string that outlives the call; `descriptor`
    // receives a descriptor the system allocates, freed below with `LocalFree` as documented.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &text,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .context("reading the permission list to apply")?;
    // SAFETY: the handle was opened with WRITE_DAC, and `descriptor` is the valid descriptor the
    // conversion above returned.
    let set = unsafe {
        SetServiceObjectSecurity(opened.service.0, DACL_SECURITY_INFORMATION, descriptor)
    };
    // SAFETY: `descriptor` was allocated by the conversion with `LocalAlloc`, is not used after
    // this, and is freed once.
    let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    match set {
        Ok(()) => Ok(true),
        Err(e) if being_deleted(&e) => bail!("{service}: {BEING_DELETED}"),
        Err(e) => Err(e).with_context(|| format!("changing {service}'s permissions")),
    }
}

/// `Ok` when [`apply`] found `service`, else the error that it is not installed.
fn installed(service: &str, found: bool) -> Result<()> {
    if found {
        return Ok(());
    }
    bail!("{service} is not installed")
}

/// Put the lock on `service`: [`crate::protection::LOCKED_DACL`].
pub fn lock(service: &str) -> Result<()> {
    installed(service, apply(service, LOCKED_DACL)?)
}

/// Take the lock off `service`, restoring Windows' own permissions for a new service
/// ([`crate::protection::UNLOCKED_DACL`]). Succeeds when there is no such service: there is
/// nothing to lift.
pub fn lift(service: &str) -> Result<()> {
    apply(service, UNLOCKED_DACL).map(|_| ())
}

/// [`lift`] for `nestwatch unlock`, which fails when there is no such service rather than report
/// that it unlocked one.
pub fn unlock(service: &str) -> Result<()> {
    installed(service, apply(service, UNLOCKED_DACL)?)
}

/// Set `service` to start automatically, changing nothing else about it.
///
/// Raw `ChangeServiceConfigW` with "no change" for every other field, not the `windows-service`
/// crate's `change_config`: that one rewrites the program path too, and quotes a path that is
/// already quoted, which leaves a service that cannot start.
pub fn set_auto_start(service: &str) -> Result<()> {
    let Some(opened) = open(service, SERVICE_CHANGE_CONFIG)? else {
        bail!("{service} is not installed");
    };
    // SAFETY: the handle was opened with SERVICE_CHANGE_CONFIG; every string is null and the tag
    // pointer is absent, which the API documents as "leave unchanged".
    unsafe {
        ChangeServiceConfigW(
            opened.service.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            SERVICE_AUTO_START,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
    .with_context(|| format!("setting {service} to start automatically"))
}

/// Put the lock back on `service` if it is off. `true` when it was off and is now on.
///
/// The service calls this once as it starts. The installer always locks before it starts the
/// service, so finding it off means someone lifted it since.
pub fn relock_if_lifted(service: &str) -> Result<bool> {
    if lock_intact(&read_dacl(service)?) {
        return Ok(false);
    }
    lock(service)?;
    Ok(true)
}

/// Say that one lock step failed, and what that leaves, without failing the run that asked for it.
///
/// Used where the step is not worth stopping an install for: a service that runs but is not
/// locked is the state every install before this one left, and it locks itself at its next start.
/// `then` is that consequence, in a sentence, because it differs by step: a failed lock heals
/// itself, a failed lift may leave a removal unfinished.
pub fn report(what: &str, result: Result<()>, then: &str) {
    if let Err(e) = result {
        println!("Note: could not {what} ({e:#}). {then}");
    }
}

/// What a failed lock leaves, for [`report`].
pub const LOCKS_AT_NEXT_START: &str =
    "The service still runs, and puts its lock on itself the next time it starts.";
