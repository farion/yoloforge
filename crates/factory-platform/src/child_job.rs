//! Kernel-owned child lifetime, including aborts and Windows stack overflows.
use anyhow::{ensure, Result};
use std::{
    ffi::OsStr,
    fs,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        },
    },
};

pub struct ChildJob(OwnedHandle);

impl ChildJob {
    pub fn new() -> Result<Self> {
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        ensure!(
            !handle.is_null(),
            "Cannot create managed child job: {}",
            std::io::Error::last_os_error()
        );
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(
            unsafe {
                SetInformationJobObject(
                    job.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&limits) as u32,
                )
            } != 0,
            "Cannot configure managed child job: {}",
            std::io::Error::last_os_error()
        );
        Ok(job)
    }

    pub fn assign(&self, pid: u32, executable: &Path) -> Result<OwnedHandle> {
        let handle = unsafe {
            OpenProcess(
                PROCESS_SET_QUOTA
                    | PROCESS_TERMINATE
                    | PROCESS_QUERY_LIMITED_INFORMATION
                    | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        ensure!(
            !handle.is_null(),
            "Cannot open managed process {pid}: {}",
            std::io::Error::last_os_error()
        );
        let process = unsafe { OwnedHandle::from_raw_handle(handle) };
        // Check the opened process handle, not just a PID from a process snapshot.
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        ensure!(
            unsafe {
                QueryFullProcessImageNameW(
                    process.as_raw_handle(),
                    0,
                    path.as_mut_ptr(),
                    &mut length,
                )
            } != 0,
            "Cannot inspect managed process {pid}: {}",
            std::io::Error::last_os_error()
        );
        let actual = std::ffi::OsString::from_wide(&path[..length as usize]);
        ensure!(
            fs::canonicalize(actual)? == executable.canonicalize()?,
            "Managed process executable differs"
        );
        ensure!(
            unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process.as_raw_handle()) }
                != 0,
            "Cannot attach managed process {pid}: {}",
            std::io::Error::last_os_error()
        );
        Ok(process)
    }
}

/// Called only while the runner holds its exclusive journal lock. Require both
/// the runner-private binary and exact service arguments before recovering it.
pub fn stop_orphan(executable: &Path, arguments: &[&str]) -> Result<bool> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let expected = executable.canonicalize()?;
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_exe(UpdateKind::Always)
            .with_cmd(UpdateKind::Always),
    );
    let mut stopped = false;
    for (pid, process) in system.processes() {
        if process
            .exe()
            .and_then(|path| path.canonicalize().ok())
            .as_ref()
            != Some(&expected)
            || !process
                .cmd()
                .iter()
                .skip(1)
                .map(|arg| arg.as_os_str())
                .eq(arguments.iter().map(OsStr::new))
        {
            continue;
        }
        let job = ChildJob::new()?;
        let process = job.assign(pid.as_u32(), &expected)?;
        drop(job); // KILL_ON_JOB_CLOSE also terminates this service's descendants.
        ensure!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 5000) } == WAIT_OBJECT_0,
            "Managed orphan did not exit within 5 seconds"
        );
        stopped = true;
    }
    Ok(stopped)
}

#[cfg(test)]
#[path = "../tests/unit/child_job/tests.rs"]
mod tests;
