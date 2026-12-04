//! Piped Java process-tree ownership and temporary `@argfile` transport.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fmt,
    io::Write,
    path::Path,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::{Arc, Weak},
};

use anyhow::{Context, Result};

use super::executable;

/// Inputs needed to spawn a managed piped Java process.
pub struct ProcessSpec<'a> {
    pub executable: &'a Path,
    pub directory: &'a Path,
    pub environment: &'a BTreeMap<OsString, OsString>,
    pub arguments: &'a [String],
    pub argument_file: bool,
}

/// Live, read-only handle to the OS process tree owned by a [`ManagedProcess`].
///
/// Cloning is cheap and never extends the lifetime of the underlying OS job handle.
#[derive(Clone)]
pub struct ProcessTree {
    root_pid: u32,
    #[cfg(unix)]
    alive: Weak<()>,
    #[cfg(windows)]
    job: Weak<platform::Job>,
}

impl ProcessTree {
    /// PID of the directly spawned root child process.
    pub fn root_pid(&self) -> u32 {
        self.root_pid
    }

    /// Captures an ownership view for matching OS process IDs.
    ///
    /// On Windows this snapshots the Job Object's current process list; on Unix it validates
    /// current process-group membership while the owning [`ManagedProcess`] stays alive.
    /// Once the owning [`ManagedProcess`] is reaped or dropped, all checks return `false`.
    pub fn snapshot(&self) -> Result<ProcessOwnership> {
        #[cfg(unix)]
        {
            Ok(ProcessOwnership {
                root_pid: self.root_pid,
                alive: self.alive.clone(),
            })
        }
        #[cfg(windows)]
        {
            let Some(job) = self.job.upgrade() else {
                return Ok(ProcessOwnership { pids: Vec::new() });
            };
            Ok(ProcessOwnership {
                pids: job.process_ids()?,
            })
        }
    }
}

impl fmt::Debug for ProcessTree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcessTree")
            .field("root_pid", &self.root_pid)
            .finish()
    }
}

/// Ownership view produced by [`ProcessTree::snapshot`].
pub struct ProcessOwnership {
    #[cfg(unix)]
    root_pid: u32,
    #[cfg(unix)]
    alive: Weak<()>,
    #[cfg(windows)]
    pids: Vec<u32>,
}

impl ProcessOwnership {
    /// Returns whether `pid` belongs to the managed process tree.
    pub fn contains(&self, pid: u32) -> bool {
        #[cfg(unix)]
        {
            // Verify liveness before and after `getpgid` so a concurrently reaped and recycled
            // root PID can never match.
            if self.alive.upgrade().is_none() {
                return false;
            }
            let matched = platform::in_process_group(pid, self.root_pid);
            matched && self.alive.upgrade().is_some()
        }
        #[cfg(windows)]
        {
            self.pids.binary_search(&pid).is_ok()
        }
    }
}

/// Owns a spawned Java process tree and any temporary `@argfile` resource.
pub struct ManagedProcess {
    child: Child,
    reaped: bool,
    _argument_file: Option<tempfile::NamedTempFile>,
    #[cfg(unix)]
    alive: Option<Arc<()>>,
    #[cfg(windows)]
    job: Arc<platform::Job>,
}

impl ManagedProcess {
    pub fn spawn(spec: ProcessSpec<'_>) -> Result<Self> {
        let mut command = Command::new(spec.executable);
        command
            .current_dir(spec.directory)
            .env_clear()
            .envs(spec.environment)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let argument_file = if spec.argument_file {
            let temporary = write_argument_file(spec.arguments)?;
            let mut argument = OsString::from("@");
            argument.push(temporary.path());
            command.arg(argument);
            Some(temporary)
        } else {
            command.args(spec.arguments);
            None
        };
        platform::configure(&mut command);
        // Create and configure the Windows Job before spawning so only AssignProcessToJobObject
        // runs after CreateProcess returns.
        #[cfg(windows)]
        let job = Arc::new(platform::Job::create()?);
        let child = command
            .spawn()
            .map_err(|source| executable::map_spawn_error(source, spec.executable, spec.directory))
            .with_context(|| {
                format!(
                    "failed to start Java {:?} in {:?}",
                    spec.executable, spec.directory
                )
            })?;
        #[cfg(windows)]
        let mut child = child;
        #[cfg(windows)]
        if let Err(error) = job.assign(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self {
            child,
            reaped: false,
            _argument_file: argument_file,
            #[cfg(unix)]
            alive: Some(Arc::new(())),
            #[cfg(windows)]
            job,
        })
    }

    /// Identity of the owned child process.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Read-only handle for checking whether an OS PID belongs to this managed process tree.
    pub fn process_tree(&self) -> ProcessTree {
        ProcessTree {
            root_pid: self.child.id(),
            #[cfg(unix)]
            alive: self.alive.as_ref().map_or_else(Weak::new, Arc::downgrade),
            #[cfg(windows)]
            job: Arc::downgrade(&self.job),
        }
    }

    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        let Some(status) = self.child.try_wait().context("failed to wait for Java")? else {
            return Ok(None);
        };
        self.reaped = true;
        #[cfg(unix)]
        {
            self.alive = None;
        }
        Ok(Some(status))
    }

    /// Blocks until the Java child exits and marks it reaped.
    pub fn wait(&mut self) -> Result<ExitStatus> {
        let status = self.child.wait().context("failed to wait for Java")?;
        self.reaped = true;
        #[cfg(unix)]
        {
            self.alive = None;
        }
        Ok(status)
    }

    pub fn kill(&mut self) -> Result<()> {
        if self.reaped {
            return Ok(());
        }
        #[cfg(unix)]
        {
            platform::force(&mut self.child)
        }
        #[cfg(windows)]
        {
            self.job.kill()
        }
    }
}

impl Drop for ManagedProcess {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            // Release liveness before reaping so a recycled root PID cannot match concurrent probes.
            self.alive = None;
        }
        if !self.reaped {
            let _ = self.kill();
            let _ = self.child.wait();
        }
    }
}

/// Writes Java `@argfile` arguments to a temporary file whose cleanup stays independent
/// of later working-directory renames.
pub fn write_argument_file(arguments: &[String]) -> Result<tempfile::NamedTempFile> {
    let mut temporary = tempfile::NamedTempFile::new()
        .context("failed to prepare temporary Java argument file")?;
    for argument in arguments {
        write!(temporary, "\"")?;
        for ch in argument.chars() {
            match ch {
                '\\' => write!(temporary, "\\\\")?,
                '"' => write!(temporary, "\\\"")?,
                '\n' => write!(temporary, "\\n")?,
                '\r' => write!(temporary, "\\r")?,
                '\t' => write!(temporary, "\\t")?,
                '\u{c}' => write!(temporary, "\\f")?,
                other => write!(temporary, "{other}")?,
            }
        }
        writeln!(temporary, "\"")?;
    }
    temporary.flush()?;
    Ok(temporary)
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::unix::process::CommandExt;

    pub(super) fn configure(command: &mut Command) {
        command.process_group(0);
    }

    pub(super) fn force(child: &mut Child) -> Result<()> {
        if unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) } < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error).context("failed to kill Java process group");
            }
        }
        Ok(())
    }

    pub(super) fn in_process_group(pid: u32, expected_group: u32) -> bool {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return false;
        };
        if pid <= 0 {
            return false;
        }
        let pgid = unsafe { libc::getpgid(pid) };
        pgid >= 0 && pgid as u32 == expected_group
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        mem::{align_of, offset_of, size_of, zeroed},
        os::windows::{io::AsRawHandle, process::CommandExt},
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_MORE_DATA, HANDLE},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
                QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
            },
            Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW},
        },
    };

    pub(super) fn configure(command: &mut Command) {
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }

    pub(super) struct Job(HANDLE);
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub(super) fn create() -> Result<Self> {
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(std::io::Error::last_os_error()).context("failed to create Java job");
            }
            let job = Self(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as _,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            } == 0
            {
                return Err(std::io::Error::last_os_error())
                    .context("failed to configure Java job");
            }
            Ok(job)
        }

        pub(super) fn assign(&self, child: &Child) -> Result<()> {
            if unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) } == 0 {
                return Err(std::io::Error::last_os_error())
                    .context("failed to assign Java to job");
            }
            Ok(())
        }

        pub(super) fn process_ids(&self) -> Result<Vec<u32>> {
            const {
                assert!(align_of::<usize>() >= align_of::<JOBOBJECT_BASIC_PROCESS_ID_LIST>());
                assert!(
                    offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList)
                        .is_multiple_of(align_of::<usize>())
                );
            }
            let header_bytes = offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList);
            let mut capacity = 16usize;
            for _ in 0..8 {
                let words = header_bytes.div_ceil(size_of::<usize>()) + capacity;
                let mut buffer = vec![0usize; words];
                let buffer_bytes = buffer.len() * size_of::<usize>();
                let mut returned = 0u32;
                let ok = unsafe {
                    QueryInformationJobObject(
                        self.0,
                        JobObjectBasicProcessIdList,
                        buffer.as_mut_ptr().cast(),
                        u32::try_from(buffer_bytes)
                            .context("Java job process list buffer exceeded u32")?,
                        &mut returned,
                    )
                };
                if ok == 0 {
                    let error = std::io::Error::last_os_error();
                    if error.raw_os_error() == Some(ERROR_MORE_DATA as i32) {
                        let assigned = unsafe {
                            (*buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>())
                                .NumberOfAssignedProcesses
                        } as usize;
                        capacity = assigned.max(capacity * 2);
                        continue;
                    }
                    return Err(error).context("failed to query Java job processes");
                }
                let (assigned, count) = unsafe {
                    let header = &*buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
                    (
                        header.NumberOfAssignedProcesses as usize,
                        header.NumberOfProcessIdsInList as usize,
                    )
                };
                if assigned > count {
                    capacity = assigned.max(capacity * 2);
                    continue;
                }
                anyhow::ensure!(
                    header_bytes.saturating_add(count.saturating_mul(size_of::<usize>()))
                        <= buffer_bytes,
                    "Java job process list count {count} exceeded buffer capacity"
                );
                // Derive from `buffer.as_ptr()` rather than `&header.ProcessIdList` to keep
                // full buffer provenance across all `count` entries.
                let list_ptr = unsafe {
                    buffer
                        .as_ptr()
                        .cast::<u8>()
                        .add(header_bytes)
                        .cast::<usize>()
                };
                let raw_pids = unsafe { std::slice::from_raw_parts(list_ptr, count) };
                let mut pids: Vec<u32> = raw_pids
                    .iter()
                    .filter_map(|&pid| u32::try_from(pid).ok())
                    .collect();
                pids.sort_unstable();
                pids.dedup();
                return Ok(pids);
            }
            anyhow::bail!("Java job process list kept growing while querying")
        }

        pub(super) fn kill(&self) -> Result<()> {
            if unsafe { TerminateJobObject(self.0, 1) } == 0 {
                return Err(std::io::Error::last_os_error())
                    .context("failed to terminate Java job");
            }
            Ok(())
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    #[test]
    fn process_tree_tracks_wrapper_descendants_and_fails_closed_after_drop() -> Result<()> {
        let dir = std::env::temp_dir();
        let environment: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
        #[cfg(unix)]
        let (executable, arguments) = (
            Path::new("/bin/sh"),
            vec!["-c".to_owned(), "sleep 30 & echo $!; wait".to_owned()],
        );
        #[cfg(windows)]
        let (executable, arguments) = (
            Path::new("powershell.exe"),
            vec![
                "-NoProfile".to_owned(),
                "-Command".to_owned(),
                "$p = Start-Process -FilePath powershell.exe -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 30' -PassThru -WindowStyle Hidden; Write-Output $p.Id; Wait-Process -Id $p.Id".to_owned(),
            ],
        );

        let mut process = ManagedProcess::spawn(ProcessSpec {
            executable,
            directory: &dir,
            environment: &environment,
            arguments: &arguments,
            argument_file: false,
        })?;
        let root_pid = process.id();
        let tree = process.process_tree();
        assert_eq!(tree.root_pid(), root_pid);

        let mut stdout = BufReader::new(process.take_stdout().context("missing stdout")?);
        let mut line = String::new();
        stdout.read_line(&mut line)?;
        let child_pid: u32 = line
            .trim()
            .parse()
            .with_context(|| format!("expected descendant pid, got {line:?}"))?;
        assert_ne!(child_pid, root_pid);

        let live = tree.snapshot()?;
        assert!(
            live.contains(root_pid),
            "root pid {root_pid} should be owned"
        );
        assert!(
            live.contains(child_pid),
            "descendant pid {child_pid} should be owned"
        );
        assert!(
            !live.contains(std::process::id()),
            "parent test pid must not be owned"
        );
        assert!(!live.contains(0), "pid 0 must not be owned");

        drop(process);
        let after_drop = tree.snapshot()?;
        assert!(!after_drop.contains(root_pid));
        assert!(!after_drop.contains(child_pid));
        Ok(())
    }
}
