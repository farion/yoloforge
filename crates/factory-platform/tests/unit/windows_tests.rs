use super::*;

#[test]
fn restricting_an_owned_file_does_not_require_write_owner() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("secret");
    fs::write(&path, b"preserve").unwrap();
    restrict(&path).unwrap();
    let sd = descriptor().unwrap();
    let mut present = 0;
    let mut defaulted = 0;
    let mut acl = ptr::null_mut();
    assert_ne!(
        unsafe { GetSecurityDescriptorDacl(sd.0, &mut present, &mut acl, &mut defaulted) },
        0
    );
    let mut ace = ptr::null_mut();
    assert_ne!(unsafe { GetAce(acl, 0, &mut ace) }, 0);
    // Keep every existing permission except WRITE_OWNER (0x00080000).
    // The owner retains WRITE_DAC and can make the secret private.
    unsafe {
        (*ace.cast::<ACCESS_ALLOWED_ACE>()).Mask &= !0x00080000;
    }
    assert_eq!(
        unsafe {
            SetNamedSecurityInfoW(
                wide(&path).as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                acl,
                ptr::null(),
            )
        },
        0
    );
    restrict(&path).unwrap();
    ensure_private(&path).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"preserve");
}
