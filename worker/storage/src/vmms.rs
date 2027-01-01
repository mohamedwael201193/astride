//! Who the vmms of a worker are: each is a user of its own, and all are of one group, which the sockets of the storage
//! server are open to. So the storage server knows who asks, and serves a vmm only what its worker gave it.

use std::collections::BTreeSet;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use virtax_machine::VolumeName;

/// The group of all vmms. Systemd has a list of the ranges that are in use: this is in none, and neither are their users.
pub const GROUP: u32 = 0x7e00_0000;
const FIRST: u32 = 0x7000_0000;
/// Beside the socket for attaches: a file for each vmm with the volumes that it was given.
const GIVEN: &str = "given";

/// The user of the vmm whose orders come at `orders`: its name has a number that no other on this server has.
pub fn user_of(orders: &Path) -> u32 {
    let name = orders.file_stem().unwrap_or_default().as_bytes();
    // FNV-1a: the numbers in two names differ little, and their users are to differ at once.
    let hash = name.iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    FIRST + u32::try_from((hash ^ (hash >> 32)) % u64::from(GROUP - FIRST)).unwrap_or(0)
}

pub fn is_a_vmms(user: u32) -> bool {
    (FIRST..GROUP).contains(&user)
}

fn given(blocks: &Path, user: u32) -> PathBuf {
    let beside = blocks.parent().unwrap_or(Path::new("."));
    beside.join(GIVEN).join(user.to_string())
}

/// The vmm of `user` may have these volumes too from now on, of the storage server at `blocks`.
pub fn gives(blocks: &Path, user: u32, volumes: &BTreeSet<VolumeName>) -> io::Result<()> {
    let at = given(blocks, user);
    let directory = at.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(directory)?;
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))?;
    let has = match std::fs::read_to_string(&at) {
        Ok(has) => has,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let new = (volumes.iter())
        .filter(|volume| !has.lines().any(|one| one == volume.as_str()))
        .map(|volume| format!("{volume}\n"));
    let making = directory.join(format!(".{user}"));
    std::fs::write(&making, new.fold(has.clone(), |all, one| all + &one))?;
    std::fs::rename(&making, &at)
}

/// The vmm of `user` is gone.
pub fn takes_back(blocks: &Path, user: u32) {
    let _ = std::fs::remove_file(given(blocks, user));
}

/// Whether `user` may have `volume`: root and every other user of the host's may, as before there were users of vmms, if the
/// socket is open to them at all. A vmm may have what it was given.
pub(crate) fn may_have(blocks: &Path, user: u32, volume: &VolumeName) -> bool {
    !is_a_vmms(user)
        || std::fs::read_to_string(given(blocks, user))
            .is_ok_and(|all| all.lines().any(|one| one == volume.as_str()))
}

/// Lets the vmms reach `at`, a socket or a directory of them, and nobody else who could not before. Only root may give something to a
/// group that it is not in: a storage server of somebody else's, as in a test, has no such vmms.
pub fn lets_in(at: &Path, mode: u32) -> io::Result<()> {
    // SAFETY: takes nothing and cannot fail.
    if unsafe { libc::geteuid() } != 0 {
        return Ok(());
    }
    std::os::unix::fs::chown(at, None, Some(GROUP))?;
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_vmm_is_a_user_of_its_own_whom_no_other_program_is() {
        let name = |number: u32| format!("/run/virtax/vmm/vmm.18f6b501{number:08x}.sock");
        let users: BTreeSet<_> = (0..2_000)
            .map(|number| user_of(Path::new(&name(number))))
            .collect();
        assert!(users.len() >= 1_998, "{} of 2000", users.len());
        assert!(users.iter().all(|user| is_a_vmms(*user)));
        assert!(!is_a_vmms(0) && !is_a_vmms(1000) && !is_a_vmms(GROUP));
    }

    #[test]
    fn a_vmm_may_have_what_it_was_given_and_root_all() {
        let dir = tempfile::tempdir().expect("a directory");
        let blocks = dir.path().join("blocks.sock");
        let (one, two) = (VolumeName::from("one"), VolumeName::from("two"));
        let (vmm, other) = (FIRST + 7, FIRST + 8);
        assert!(may_have(&blocks, 0, &one));
        assert!(!may_have(&blocks, vmm, &one), "nothing was given yet");
        gives(&blocks, vmm, &BTreeSet::from([one.clone()])).expect("given");
        assert!(may_have(&blocks, vmm, &one) && !may_have(&blocks, vmm, &two));
        assert!(!may_have(&blocks, other, &one));
        gives(&blocks, vmm, &BTreeSet::from([two.clone()])).expect("given");
        assert!(may_have(&blocks, vmm, &two) && may_have(&blocks, vmm, &one));
        takes_back(&blocks, vmm);
        assert!(!may_have(&blocks, vmm, &two));
    }
}
