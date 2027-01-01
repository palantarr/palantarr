//! A key file only its owner can read, on Windows: its access list, as
//! `chmod 600` and the mode check are on Unix.

use std::{os::windows::ffi::OsStrExt as _, path::Path, ptr};

use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, AddAccessAllowedAce, Authorization::GetNamedSecurityInfoW,
        Authorization::SE_FILE_OBJECT, Authorization::SetNamedSecurityInfoW, DACL_SECURITY_INFORMATION, EqualSid,
        GetAce, GetLengthSid, INHERIT_ONLY_ACE, InitializeAcl, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, WinBuiltinAdministratorsSid,
        WinLocalSystemSid,
    },
    Storage::FileSystem::{FILE_ALL_ACCESS, FILE_READ_ATTRIBUTES, FILE_READ_EA, READ_CONTROL, SYNCHRONIZE},
};

/// An entry granting access (`ACCESS_ALLOWED_ACE_TYPE`).
const ALLOWED: u8 = 0;
/// What others may hold on a key file: seeing that it's there and who may
/// open it. Anything more reads it, writes it (another key, which whoever
/// wrote it knows), or lets them give themselves either.
const HARMLESS: u32 = SYNCHRONIZE | READ_CONTROL | FILE_READ_ATTRIBUTES | FILE_READ_EA;

/// A file's security descriptor, freed when dropped, with its owner and
/// access list (pointers into it).
struct Descriptor {
    sd: PSECURITY_DESCRIPTOR,
    owner: PSID,
    dacl: *mut ACL,
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: `sd` came from GetNamedSecurityInfoW, to be freed once.
        unsafe { LocalFree(self.sd) };
    }
}

impl Descriptor {
    fn of(path: &Path) -> Result<Self, String> {
        let wide = wide(path);
        let mut d = Descriptor { sd: ptr::null_mut(), owner: ptr::null_mut(), dacl: ptr::null_mut() };
        // SAFETY: `wide` is a NUL-terminated path; the out-pointers are valid,
        // and what they're given lives in `sd`, freed by Drop.
        let err = unsafe {
            GetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut d.owner,
                ptr::null_mut(),
                &mut d.dacl,
                ptr::null_mut(),
                &mut d.sd,
            )
        };
        if err != ERROR_SUCCESS {
            return Err(format!("{}: can't read who may open it (error {err})", path.display()));
        }
        Ok(d)
    }

    /// Whether anyone but its owner, the system and administrators may do
    /// more than [`HARMLESS`] with it.
    fn others_may(&self) -> bool {
        if self.dacl.is_null() {
            // No access list: everyone may.
            return true;
        }
        // SAFETY: a non-null DACL from the descriptor; each entry index is
        // below its count, and an allowed entry's SID starts at `SidStart`.
        unsafe {
            (0..u32::from((*self.dacl).AceCount)).any(|i| {
                let mut ace: *mut core::ffi::c_void = ptr::null_mut();
                if GetAce(self.dacl, i, &mut ace) == 0 {
                    return true;
                }
                let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
                let header = (*ace).Header;
                if header.AceType != ALLOWED || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0 {
                    return false;
                }
                let sid: PSID = ptr::addr_of_mut!((*ace).SidStart).cast();
                (*ace).Mask & !HARMLESS != 0
                    && EqualSid(sid, self.owner) == 0
                    && IsWellKnownSid(sid, WinLocalSystemSid) == 0
                    && IsWellKnownSid(sid, WinBuiltinAdministratorsSid) == 0
            })
        }
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Refuses a file others can read or change.
pub(super) fn check(path: &Path) -> Result<(), String> {
    if Descriptor::of(path)?.others_may() {
        return Err(format!(
            "{} can be read or changed by others: let only its owner have it (icacls \"{}\" /inheritance:r /grant:r \"%USERNAME%:F\")",
            path.display(),
            path.display()
        ));
    }
    Ok(())
}

/// Makes a file its owner's alone: an access list of one entry, not
/// inheriting its folder's.
pub(super) fn restrict(path: &Path) -> std::io::Result<()> {
    let d = Descriptor::of(path).map_err(std::io::Error::other)?;
    // SAFETY: `owner` is a valid SID in `d`; the buffer is sized for the ACL
    // header and one entry with that SID, and aligned for ACL (u32s).
    unsafe {
        let size = size_of::<ACL>() + size_of::<ACCESS_ALLOWED_ACE>() + GetLengthSid(d.owner) as usize;
        let mut buf = vec![0u32; size.div_ceil(4)];
        let acl = buf.as_mut_ptr().cast::<ACL>();
        let len = u32::try_from(buf.len() * 4).map_err(std::io::Error::other)?;
        if InitializeAcl(acl, len, ACL_REVISION) == 0
            || AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, d.owner) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let wide = wide(path);
        let err = SetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            acl,
            ptr::null(),
        );
        if err != ERROR_SUCCESS {
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }
    }
    Ok(())
}
