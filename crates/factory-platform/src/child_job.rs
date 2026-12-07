//! Kernel-owned child lifetime, including aborts and Windows stack overflows.
use anyhow::{ensure, Result};
use std::{ffi::OsStr, fs, os::windows::{ffi::OsStringExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}},
    path::Path, ptr};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{
        JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE},
        Threading::{OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE, PROCESS_SYNCHRONIZE},
    },
};

pub struct ChildJob(OwnedHandle);

impl ChildJob {
    pub fn new() -> Result<Self> {
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        ensure!(!handle.is_null(), "Cannot create managed child job: {}", std::io::Error::last_os_error());
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(unsafe { SetInformationJobObject(job.0.as_raw_handle(), JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(), std::mem::size_of_val(&limits) as u32) } != 0,
            "Cannot configure managed child job: {}", std::io::Error::last_os_error());
        Ok(job)
    }

    pub fn assign(&self, pid: u32, executable: &Path) -> Result<OwnedHandle> {
        let handle = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE
            | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        ensure!(!handle.is_null(), "Cannot open managed process {pid}: {}", std::io::Error::last_os_error());
        let process = unsafe { OwnedHandle::from_raw_handle(handle) };
        // Check the opened process handle, not just a PID from a process snapshot.
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        ensure!(unsafe { QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut length) } != 0,
            "Cannot inspect managed process {pid}: {}", std::io::Error::last_os_error());
        let actual = std::ffi::OsString::from_wide(&path[..length as usize]);
        ensure!(fs::canonicalize(actual)? == executable.canonicalize()?, "Managed process executable differs");
        ensure!(unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process.as_raw_handle()) } != 0,
            "Cannot attach managed process {pid}: {}", std::io::Error::last_os_error());
        Ok(process)
    }
}

/// Called only while the runner holds its exclusive journal lock. Require both
/// the runner-private binary and exact service arguments before recovering it.
pub fn stop_orphan(executable: &Path, arguments: &[&str]) -> Result<bool> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let expected = executable.canonicalize()?;
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true,
        ProcessRefreshKind::nothing().without_tasks().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always));
    let mut stopped = false;
    for (pid, process) in system.processes() {
        if process.exe().and_then(|path| path.canonicalize().ok()).as_ref() != Some(&expected)
            || !process.cmd().iter().skip(1).map(|arg| arg.as_os_str())
                .eq(arguments.iter().map(OsStr::new)) {
            continue;
        }
        let job = ChildJob::new()?;
        let process = job.assign(pid.as_u32(), &expected)?;
        drop(job); // KILL_ON_JOB_CLOSE also terminates this service's descendants.
        ensure!(unsafe { WaitForSingleObject(process.as_raw_handle(), 5000) } == WAIT_OBJECT_0,
            "Managed orphan did not exit within 5 seconds");
        stopped = true;
    }
    Ok(stopped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_job_helper() {
        if std::env::var_os("YOLOFORGE_CHILD_JOB_TEST").is_some() {
            println!("CHILD_READY");
            std::io::Write::flush(&mut std::io::stdout()).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    }

    fn child(marker: &str) -> std::process::Child {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_job::tests::child_job_helper", "--nocapture"])
            .args(["--skip", marker])
            .env("YOLOFORGE_CHILD_JOB_TEST", "1").stdout(std::process::Stdio::piped())
            .spawn().unwrap();
        use std::io::BufRead;
        let output = std::io::BufReader::new(child.stdout.take().unwrap());
        assert!(output.lines().any(|line| line.unwrap() == "CHILD_READY"));
        child
    }

    #[test]
    fn closing_job_kills_only_its_assigned_child() {
        let mut owned = child("job-owned");
        let mut unrelated = child("job-unrelated");
        let job = ChildJob::new().unwrap();
        let handle = job.assign(owned.id(), &std::env::current_exe().unwrap()).unwrap();
        assert!(owned.try_wait().unwrap().is_none());
        drop(job);
        assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 5000) }, WAIT_OBJECT_0);
        owned.wait().unwrap();
        assert!(unrelated.try_wait().unwrap().is_none());
        unrelated.kill().unwrap();
        unrelated.wait().unwrap();
    }

    #[test]
    fn orphan_recovery_requires_the_exact_service_arguments() {
        let mut owned = child("orphan-owned");
        let executable = std::env::current_exe().unwrap();
        assert!(!stop_orphan(&executable, &["serve", "--port", "12345"]).unwrap());
        assert!(owned.try_wait().unwrap().is_none());
        assert!(stop_orphan(&executable,
            &["--exact", "child_job::tests::child_job_helper", "--nocapture", "--skip", "orphan-owned"]).unwrap());
        owned.wait().unwrap();
    }
}
