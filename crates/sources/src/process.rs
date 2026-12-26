//! Child processes that never outlive the task that started them.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::SourceError;

const MAX_STDERR: usize = 64 * 1024;

pub(crate) struct Finished {
    pub success: bool,
    pub stderr: String,
}

/// Runs a program and hands over its output line by line. Fails with `Timeout` when it stays
/// silent for longer than `silence`; an error from `on_line` stops it early.
///
/// Dropping the returned future kills the program and everything it started.
pub(crate) async fn run(
    program: &Path,
    args: &[&str],
    silence: Duration,
    on_line: &mut (dyn FnMut(&str) -> Result<(), SourceError> + Send),
) -> Result<Finished, SourceError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    prepare(&mut command);
    let mut child = command.spawn()?;
    let mut tree = tree::Tree::new(&child)?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");

    let read_lines = async {
        let mut lines = BufReader::new(stdout).lines();
        loop {
            let line = tokio::time::timeout(silence, lines.next_line());
            match line.await.map_err(|_| SourceError::Timeout)?? {
                Some(line) => on_line(&line)?,
                None => return Ok::<_, SourceError>(()),
            }
        }
    };
    let ((), stderr) = tokio::try_join!(read_lines, async { Ok(read_capped(stderr).await) })?;
    let status = tokio::time::timeout(silence, child.wait())
        .await
        .map_err(|_| SourceError::Timeout)??;
    tree.finished();
    Ok(Finished {
        success: status.success(),
        stderr,
    })
}

/// Keeps draining after the cap so the program never blocks on a full pipe.
async fn read_capped(mut input: impl AsyncRead + Unpin) -> String {
    let mut kept = Vec::new();
    let mut buffer = [0; 4096];
    while let Ok(count @ 1..) = input.read(&mut buffer).await {
        let room = MAX_STDERR.saturating_sub(kept.len()).min(count);
        kept.extend_from_slice(&buffer[..room]);
    }
    String::from_utf8_lossy(&kept).into_owned()
}

#[cfg(windows)]
fn prepare(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(unix)]
fn prepare(command: &mut Command) {
    command.process_group(0);
    // An AppImage points this at its own libraries, which breaks other programs.
    if std::env::var_os("APPIMAGE").is_some() {
        command.env_remove("LD_LIBRARY_PATH");
    }
}

/// yt-dlp starts a JavaScript runtime of its own. Killing only yt-dlp would leave it running.
#[cfg(windows)]
mod tree {
    use std::io;
    use std::mem::size_of;
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    use super::Child;

    /// A job object: Windows ends its processes when the last handle closes, even on a crash.
    pub struct Tree(HANDLE);

    // SAFETY: a job handle may be used and closed from any thread.
    unsafe impl Send for Tree {}
    // SAFETY: as above; shared references expose nothing.
    unsafe impl Sync for Tree {}

    impl Tree {
        pub fn new(child: &Child) -> io::Result<Self> {
            let process = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("the program ended at once"))?;
            // SAFETY: null arguments ask for an unnamed job with default security.
            let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let tree = Self(job);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: both handles are open, and the pointer and size describe `limits`.
            let assigned = unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    ptr::from_ref(&limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) != 0
                    && AssignProcessToJobObject(job, process) != 0
            };
            if assigned {
                Ok(tree)
            } else {
                Err(io::Error::last_os_error())
            }
        }

        pub fn finished(&mut self) {}
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and still open.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(unix)]
mod tree {
    use std::io;

    use super::Child;

    /// The process group led by the child.
    pub struct Tree(Option<libc::pid_t>);

    impl Tree {
        pub fn new(child: &Child) -> io::Result<Self> {
            Ok(Self(child.id().and_then(|id| id.try_into().ok())))
        }

        /// Once the leader was waited for, its number may belong to somebody else.
        pub fn finished(&mut self) {
            self.0 = None;
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            if let Some(group) = self.0 {
                // SAFETY: plain system call; the child was not waited for, so the id is ours.
                unsafe { libc::killpg(group, libc::SIGKILL) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[cfg(windows)]
    const SHELL: (&str, &str) = ("cmd.exe", "/C");
    #[cfg(unix)]
    const SHELL: (&str, &str) = ("sh", "-c");

    /// A command that starts another shell, which writes `file` after a second.
    #[cfg(windows)]
    fn slow_grandchild(file: &Path) -> String {
        // Batch files avoid the quoting rules of cmd.exe.
        let (outer, inner) = (file.with_extension("outer.cmd"), file.with_extension("cmd"));
        let work = format!(
            "@ping -n 2 127.0.0.1 >nul\r\n@echo done >\"{}\"\r\n",
            file.display()
        );
        std::fs::write(&inner, work).unwrap();
        std::fs::write(&outer, format!("@cmd /C \"{}\"\r\n", inner.display())).unwrap();
        outer.display().to_string()
    }
    #[cfg(unix)]
    fn slow_grandchild(file: &Path) -> String {
        format!("sh -c 'sleep 1; echo done >{}'; echo end", file.display())
    }

    fn runtime() -> tokio::runtime::Runtime {
        let mut builder = tokio::runtime::Builder::new_current_thread();
        builder.enable_all().build().unwrap()
    }

    #[test]
    fn dropping_the_future_kills_grandchildren_too() {
        let dir = TempDir::new("kill");
        for (patience, survives) in [(300, false), (10_000, true)] {
            let file = dir.path().join(format!("{patience}.txt"));
            let script = slow_grandchild(&file);
            runtime().block_on(async {
                let mut ignore = |_: &str| Ok(());
                let silence = Duration::from_secs(20);
                let args = [SHELL.1, &script];
                let work = run(Path::new(SHELL.0), &args, silence, &mut ignore);
                let _ = tokio::time::timeout(Duration::from_millis(patience), work).await;
            });
            std::thread::sleep(Duration::from_millis(1500));
            assert_eq!(file.exists(), survives, "after {patience} ms");
        }
    }

    #[test]
    fn collects_output_and_stops_silent_programs() {
        runtime().block_on(async {
            let mut lines = Vec::new();
            let mut keep = |line: &str| {
                lines.push(line.trim().to_owned());
                Ok(())
            };
            let args = [SHELL.1, "echo one& echo two 1>&2& exit 3"];
            let silence = Duration::from_secs(20);
            let done = run(Path::new(SHELL.0), &args, silence, &mut keep)
                .await
                .unwrap();
            assert!(!done.success);
            assert_eq!(done.stderr.trim(), "two");
            assert_eq!(lines, ["one"]);

            let silence = Duration::from_millis(100);
            let args = [
                SHELL.1,
                if cfg!(windows) {
                    "ping -n 5 127.0.0.1 >nul"
                } else {
                    "sleep 4"
                },
            ];
            let result = run(Path::new(SHELL.0), &args, silence, &mut |_| Ok(())).await;
            assert_eq!(result.err(), Some(SourceError::Timeout));
        });
    }
}
