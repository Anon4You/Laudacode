//! Long-lived process management for the agent.
//!
//! Unlike `run_command` (one-shot, 180 s hard timeout), a process started
//! here keeps running across tool calls: start once, poll output, feed
//! stdin, signal or stop. Dev servers, watchers and REPL-style programs
//! become usable. Pass `pty: true` for programs that require a TTY.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::process::Child;

const OUT_LIMIT: usize = 8 * 1024; // per-stream retained output
const MAX_PROCS: usize = 16;

/// Shared bounded output buffer fed by a background reader task.
#[derive(Clone, Default)]
struct OutBuf(Arc<Mutex<Vec<u8>>>);

impl OutBuf {
    fn push(&self, chunk: &[u8]) {
        let mut b = self.0.lock().unwrap();
        b.extend_from_slice(chunk);
        if b.len() > OUT_LIMIT {
            let excess = b.len() - OUT_LIMIT;
            b.drain(..excess);
        }
    }
    fn snapshot(&self) -> Vec<u8> {
        self.0.lock().unwrap().clone()
    }
}

/// One managed child process.
pub struct Process {
    pub command: String,
    child: Child,
    readers: Vec<tokio::task::JoinHandle<()>>,
    stdout_buf: OutBuf,
    stderr_buf: OutBuf,
    /// Master side of the PTY when started with `pty: true`; stdin writes go
    /// here verbatim.
    pty_in: Option<Arc<std::fs::File>>,
}

/// Open a pseudo-terminal pair. Returns the master and the slave path.
///
/// shortcut: fixed 80x24 window size; TUIs that query/rely on terminal size
/// need a resize ioctl (upgrade: expose cols/rows on start_process).
#[cfg(unix)]
fn open_pty() -> Result<(std::fs::File, String)> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if fd < 0 {
        bail!("posix_openpt failed: {}", std::io::Error::last_os_error());
    }
    // Own the fd immediately so every error path closes it.
    let master = unsafe { std::fs::File::from_raw_fd(fd) };
    let fd = master.as_raw_fd();
    unsafe {
        if libc::grantpt(fd) != 0 {
            bail!("grantpt failed: {}", std::io::Error::last_os_error());
        }
        if libc::unlockpt(fd) != 0 {
            bail!("unlockpt failed: {}", std::io::Error::last_os_error());
        }
    }
    // macOS/BSD lack ptsname_r; ptsname is the portable Unix spelling there.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let slave_path = {
        let p = unsafe { libc::ptsname(fd) };
        if p.is_null() {
            bail!("ptsname failed: {}", std::io::Error::last_os_error());
        }
        unsafe { std::ffi::CStr::from_ptr(p) }
            .to_string_lossy()
            .into_owned()
    };
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let slave_path = {
        let mut buf = [0 as libc::c_char; 128];
        let rc = unsafe { libc::ptsname_r(fd, buf.as_mut_ptr(), buf.len()) };
        if rc != 0 {
            bail!(
                "ptsname_r failed: {}",
                std::io::Error::from_raw_os_error(rc)
            );
        }
        unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    let ws = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    unsafe {
        libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws);
    }
    Ok((master, slave_path))
}

impl Process {
    /// Spawn `sh -c command`, piped stdio (or a PTY when requested), own
    /// process group/session so signals and kill() take descendants down too.
    fn spawn(
        command: &str,
        cwd: &Path,
        pty: bool,
        sandbox: &crate::config::Sandbox,
    ) -> Result<Self> {
        let prepared = crate::sandbox::prepare(sandbox, cwd, command)?;
        let mut cmd = tokio::process::Command::new(&prepared.program);
        cmd.args(&prepared.args).current_dir(cwd).kill_on_drop(true);
        prepared.apply_env(&mut cmd);
        crate::child_env::scrub_secrets(&mut cmd);
        let stdout_buf = OutBuf::default();
        let stderr_buf = OutBuf::default();
        let mut readers = Vec::new();
        let mut pty_in = None;

        if pty {
            #[cfg(unix)]
            {
                let (master, slave_path) = open_pty()?;
                let slave = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&slave_path)
                    .with_context(|| format!("opening pty slave {slave_path}"))?;
                let path_c = std::ffi::CString::new(slave_path)
                    .map_err(|_| anyhow::anyhow!("pty slave path contains NUL"))?;
                cmd.stdin(std::process::Stdio::from(slave.try_clone()?))
                    .stdout(std::process::Stdio::from(slave.try_clone()?))
                    .stderr(std::process::Stdio::from(slave));
                if std::env::var_os("TERM").is_none() {
                    cmd.env("TERM", "xterm-256color");
                }
                unsafe {
                    cmd.pre_exec(move || {
                        if libc::setsid() < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        let fd = libc::open(path_c.as_ptr(), libc::O_RDWR);
                        if fd < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        if libc::ioctl(fd, libc::TIOCSCTTY as _, 0) < 0 {
                            let e = std::io::Error::last_os_error();
                            libc::close(fd);
                            return Err(e);
                        }
                        for target in 0..3 {
                            if libc::dup2(fd, target) < 0 {
                                let e = std::io::Error::last_os_error();
                                libc::close(fd);
                                return Err(e);
                            }
                        }
                        if fd > 2 {
                            libc::close(fd);
                        }
                        Ok(())
                    });
                }
                let master = Arc::new(master);
                let read_side = master.clone();
                let buf = stdout_buf.clone();
                // Blocking read on a worker thread: the REPL runtime is
                // current-thread, so a blocking read on the reactor would stall it.
                readers.push(tokio::task::spawn_blocking(move || {
                    let mut file = read_side.as_ref();
                    let mut tmp = [0u8; 4096];
                    loop {
                        match file.read(&mut tmp) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buf.push(&tmp[..n]),
                        }
                    }
                }));
                pty_in = Some(master);
            }
            #[cfg(not(unix))]
            {
                let _ = pty_in;
                bail!("pty is only supported on unix");
            }
        } else {
            cmd.stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            #[cfg(unix)]
            unsafe {
                cmd.pre_exec(|| {
                    if libc::setpgid(0, 0) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("starting process: {command}"))?;
        if !pty {
            if let Some(out) = child.stdout.take() {
                let buf = stdout_buf.clone();
                readers.push(tokio::spawn(drain_pipe(out, buf)));
            }
            if let Some(err) = child.stderr.take() {
                let buf = stderr_buf.clone();
                readers.push(tokio::spawn(drain_pipe(err, buf)));
            }
        }
        Ok(Self {
            command: command.to_string(),
            child,
            readers,
            stdout_buf,
            stderr_buf,
            pty_in,
        })
    }

    /// Status + retained output tails. Polling never signals a process.
    async fn status(&mut self) -> String {
        // Keep the group leader unreaped until stop/drop so its PID cannot
        // be reused while descendants still belong to this process group.
        let exited = self.exited_unreaped();
        let mut report = String::new();
        match exited {
            Ok(Some(code)) => report.push_str(&format!("[status: exited, code {code}]\n")),
            Ok(None) => report.push_str("[status: running]\n"),
            Err(e) => report.push_str(&format!("[status unavailable: {e}]\n")),
        }
        report.push_str("[latest output: at most 8 KiB per stream; older bytes discarded]\n");
        let out_snap = self.stdout_buf.snapshot();
        let err_snap = self.stderr_buf.snapshot();
        let so = String::from_utf8_lossy(&out_snap);
        let se = String::from_utf8_lossy(&err_snap);
        if !so.trim().is_empty() {
            report.push_str("--- stdout ---\n");
            report.push_str(&so);
            report.push('\n');
        }
        if !se.trim().is_empty() {
            report.push_str("--- stderr ---\n");
            report.push_str(&se);
            report.push('\n');
        }
        if so.trim().is_empty() && se.trim().is_empty() {
            report.push_str("(no output yet)\n");
        }
        report
    }

    /// Write stdin; `eof=true` closes stdin ("done writing" for REPLs).
    /// In PTY mode bytes are sent verbatim (include `\n` for Enter and
    /// `\u0003` for Ctrl-C); eof sends Ctrl-D.
    async fn write_stdin(&mut self, input: &str, eof: bool) -> Result<()> {
        use tokio::io::AsyncWriteExt;
        anyhow::ensure!(input.len() <= OUT_LIMIT, "stdin input exceeds 8 KiB");
        anyhow::ensure!(!eof || input.is_empty(), "EOF requires empty input");
        if let Some(master) = self.pty_in.clone() {
            let data: Vec<u8> = if eof {
                vec![4] // Ctrl-D in canonical mode
            } else {
                input.as_bytes().to_vec()
            };
            if data.is_empty() {
                return Ok(());
            }
            tokio::task::spawn_blocking(move || -> Result<()> {
                let mut file = master.as_ref();
                file.write_all(&data).context("writing to pty")?;
                file.flush().context("flushing pty")?;
                Ok(())
            })
            .await
            .context("pty write task failed")??;
            return Ok(());
        }
        if eof {
            self.child.stdin.take();
            return Ok(());
        }
        let sin = self
            .child
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("stdin is closed"))?;
        sin.write_all(input.as_bytes())
            .await
            .context("writing to process stdin")?;
        if !input.ends_with('\n') {
            sin.write_all(b"\n").await.context("writing newline")?;
        }
        sin.flush().await.context("flushing process stdin")?;
        Ok(())
    }

    /// Kill the whole group (unix) and reap. Returns last buffered output.
    async fn kill(&mut self) -> String {
        #[cfg(unix)]
        self.signal_group(libc::SIGKILL);
        let _ = self.child.kill().await;
        let code = self
            .child
            .wait()
            .await
            .ok()
            .and_then(|s| s.code())
            .unwrap_or(-1);
        // Let readers capture the final bytes before taking the snapshot.
        // A descendant that escaped the group may still hold a pipe open,
        // so draining must be bounded; Drop aborts any remaining readers.
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), async {
            for reader in &mut self.readers {
                let _ = reader.await;
            }
        })
        .await;
        let out_snap = self.stdout_buf.snapshot();
        let err_snap = self.stderr_buf.snapshot();
        format!(
            "[stopped, exit {code}]\n{}{}",
            String::from_utf8_lossy(&out_snap),
            String::from_utf8_lossy(&err_snap)
        )
    }

    #[cfg(unix)]
    fn signal_group(&self, sig: i32) {
        if let Some(pid) = self.child.id() {
            unsafe {
                libc::kill(-(pid as i32), sig);
            }
        }
    }

    fn exited_unreaped(&mut self) -> Result<Option<i32>> {
        #[cfg(unix)]
        if let Some(pid) = self.child.id() {
            // Inspect without reaping: retain ownership of the group ID
            // until descendants have been signalled.
            unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                if libc::waitid(
                    libc::P_PID,
                    pid,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                ) != 0
                {
                    return Err(std::io::Error::last_os_error().into());
                }
                return Ok((info.si_pid() != 0).then(|| {
                    if info.si_code == libc::CLD_EXITED {
                        info.si_status()
                    } else {
                        -1
                    }
                }));
            }
        }
        Ok(self.child.try_wait()?.map(|s| s.code().unwrap_or(-1)))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(unix)]
        self.signal_group(libc::SIGKILL);
        let _ = self.child.start_kill();
        for reader in &self.readers {
            reader.abort();
        }
    }
}

async fn drain_pipe<R>(mut pipe: R, buf: OutBuf)
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt;
    let mut tmp = [0u8; 4096];
    loop {
        match pipe.read(&mut tmp).await {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.push(&tmp[..n]),
        }
    }
}

// Each agent owns its registry; no handles are shared between conversations.

#[derive(Default)]
pub struct ProcessManager {
    processes: HashMap<u64, Process>,
}

impl ProcessManager {
    /// One-line summary for `/status`: `none` or `#id: cmd; ...`.
    pub fn summary(&self) -> String {
        if self.processes.is_empty() {
            return "none".to_string();
        }
        let mut ids: Vec<u64> = self.processes.keys().copied().collect();
        ids.sort_unstable();
        ids.iter()
            .map(|id| format!("#{id}: {}", self.processes[id].command))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Start a managed process; returns its id (monotonic, 1-based).
    #[cfg(test)]
    pub async fn start(&mut self, command: &str, cwd: &Path, pty: bool) -> Result<u64> {
        let sandbox = crate::config::Sandbox::default();
        self.start_with_sandbox(command, cwd, pty, &sandbox).await
    }

    /// [`start`] with the configured `[sandbox]` policy applied.
    pub async fn start_with_sandbox(
        &mut self,
        command: &str,
        cwd: &Path,
        pty: bool,
        sandbox: &crate::config::Sandbox,
    ) -> Result<u64> {
        static NEXT_PID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let map = &mut self.processes;
        if map.len() >= MAX_PROCS {
            let ids: Vec<String> = map
                .iter()
                .map(|(id, p)| format!("#{id}: {}", p.command))
                .collect();
            anyhow::bail!(
                "process limit reached ({MAX_PROCS}); stop one first. Running: {}",
                ids.join("; ")
            );
        }
        let id = NEXT_PID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        map.insert(id, Process::spawn(command, cwd, pty, sandbox)?);
        Ok(id)
    }

    /// Poll: status + bounded output tails (not a complete transcript).
    pub async fn poll(&mut self, id: u64) -> Result<String> {
        let map = &mut self.processes;
        Ok(map
            .get_mut(&id)
            .ok_or_else(|| anyhow::anyhow!("no process #{id} — start one with start_process"))?
            .status()
            .await)
    }

    /// Send stdin, then report the reaction (short settle delay) in one call.
    pub async fn send_input(&mut self, id: u64, input: &str, eof: bool) -> Result<String> {
        let map = &mut self.processes;
        let p = map
            .get_mut(&id)
            .ok_or_else(|| anyhow::anyhow!("no process #{id}"))?;
        tokio::time::timeout(std::time::Duration::from_secs(1), p.write_stdin(input, eof))
        .await.context("stdin write timed out; input may have been partially delivered; do not blindly retry")??;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        Ok(p.status().await)
    }

    /// Deliver a signal to the process group, then report the reaction.
    pub async fn send_signal(&mut self, id: u64, signal: &str) -> Result<String> {
        let sig = parse_signal(signal)?;
        let map = &mut self.processes;
        let p = map
            .get_mut(&id)
            .ok_or_else(|| anyhow::anyhow!("no process #{id}"))?;
        #[cfg(unix)]
        p.signal_group(sig);
        #[cfg(not(unix))]
        {
            let _ = sig;
            anyhow::bail!("signals are only supported on unix");
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        Ok(p.status().await)
    }

    /// Kill and remove a managed process.
    pub async fn stop(&mut self, id: u64) -> Result<String> {
        let map = &mut self.processes;
        let mut p = map
            .remove(&id)
            .ok_or_else(|| anyhow::anyhow!("no process #{id}"))?;
        Ok(p.kill().await)
    }
}

/// Map a signal name (`SIGINT`, `INT`, ...) to its number.
#[cfg(unix)]
fn parse_signal(name: &str) -> Result<i32> {
    let up = name.trim().to_ascii_uppercase();
    let short = up.strip_prefix("SIG").unwrap_or(&up);
    match short {
        "INT" => Ok(libc::SIGINT),
        "TERM" => Ok(libc::SIGTERM),
        "HUP" => Ok(libc::SIGHUP),
        "KILL" => Ok(libc::SIGKILL),
        _ => bail!("unsupported signal '{name}' — use SIGINT, SIGTERM, SIGHUP or SIGKILL"),
    }
}

#[cfg(not(unix))]
fn parse_signal(_name: &str) -> Result<i32> {
    bail!("signals are only supported on unix")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stopped_ids_are_never_reused() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::current_dir().unwrap();
        let first = pm.start("cat", &cwd, false).await.unwrap();
        pm.stop(first).await.unwrap();
        let second = pm.start("cat", &cwd, false).await.unwrap();
        pm.stop(second).await.unwrap();
        assert!(second > first, "stale id {first} was reused as {second}");
    }

    #[tokio::test]
    async fn start_poll_stop_lifecycle() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm.start("echo hello-process", &cwd, false).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let s = pm.poll(id).await.unwrap();
        assert!(s.contains("hello-process"), "{s}");
        assert!(s.contains("exited"), "{s}");
        let stop_out = pm.stop(id).await.unwrap();
        assert!(stop_out.contains("stopped"), "{stop_out}");
        assert!(pm.poll(id).await.is_err());
    }

    #[tokio::test]
    async fn interactive_stdin_and_eof() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm.start("read line; echo got:$line", &cwd, false).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        let s = pm.send_input(id, "ping", false).await.unwrap();
        assert!(s.contains("got:ping"), "{s}");
        let s2 = pm.send_input(id, "", true).await.unwrap();
        assert!(s2.contains("exited"), "{s2}");
        pm.stop(id).await.unwrap();
    }

    #[tokio::test]
    async fn stdin_after_eof_errors() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm.start("cat", &cwd, false).await.unwrap();
        assert!(pm.send_input(id, "", true).await.is_ok());
        assert!(pm.send_input(id, "more", false).await.is_err());
        pm.stop(id).await.unwrap();
    }

    #[tokio::test]
    async fn started_process_does_not_inherit_api_key_env() {
        let name = "LAUDACODE_TEST_PROC_API_KEY";
        std::env::set_var(name, "top-secret-value");
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm
            .start(
                "sleep 0.2; printf '%s' \"${LAUDACODE_TEST_PROC_API_KEY:-unset}\"",
                &cwd,
                false,
            )
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(450)).await;
        let s = pm.poll(id).await.unwrap();
        std::env::remove_var(name);
        assert!(!s.contains("top-secret-value"), "{s}");
        assert!(s.contains("unset"), "{s}");
        pm.stop(id).await.ok();
    }

    #[tokio::test]
    async fn unknown_id_is_a_clean_error() {
        let mut pm = ProcessManager::default();
        assert!(pm.poll(999_999).await.is_err());
        assert!(pm.stop(999_999).await.is_err());
    }

    #[tokio::test]
    async fn kill_takes_down_sleep() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm.start("sleep 30", &cwd, false).await.unwrap();
        let out = pm.stop(id).await.unwrap();
        assert!(out.contains("stopped"), "{out}");
    }

    #[test]
    fn output_is_bounded() {
        let buf = OutBuf::default();
        buf.push(&[b'x'; 10_000]);
        assert_eq!(buf.snapshot().len(), OUT_LIMIT);
    }

    #[test]
    fn summary_lists_running_processes() {
        let pm = ProcessManager::default();
        assert_eq!(pm.summary(), "none");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_drains_pipes_after_group_leader_exits() {
        let cwd = std::env::current_dir().unwrap();
        let mut process = Process::spawn(
            "sleep 30 & printf final-output",
            &cwd,
            false,
            &crate::config::Sandbox::default(),
        )
        .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while process.exited_unreaped().unwrap().is_none() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("shell should exit without waiting for its descendant");

        let output = process.kill().await;
        assert!(output.contains("final-output"), "{output}");
        assert!(
            process.readers.iter().all(|reader| reader.is_finished()),
            "stop must kill descendants holding pipes open and finish draining"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pty_allocates_a_tty_and_accepts_input() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm
            .start(
                "if [ -t 0 ] && [ -t 1 ]; then echo TTY-OK; fi; read -r line; echo got:$line",
                &cwd,
                true,
            )
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        let s = pm.send_input(id, "hello\n", false).await.unwrap();
        assert!(s.contains("TTY-OK"), "{s}");
        assert!(s.contains("got:hello"), "{s}");
        pm.stop(id).await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn send_signal_terminates_process_group() {
        let mut pm = ProcessManager::default();
        let cwd = std::env::temp_dir();
        let id = pm.start("sleep 30", &cwd, false).await.unwrap();
        let out = pm.send_signal(id, "TERM").await.unwrap();
        assert!(out.contains("exited"), "{out}");
        assert!(pm.stop(id).await.unwrap().contains("stopped"));
        assert!(pm.send_signal(id, "TERM").await.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn signal_names_accept_optional_sig_prefix() {
        assert_eq!(parse_signal("int").unwrap(), libc::SIGINT);
        assert_eq!(parse_signal("SIGTERM").unwrap(), libc::SIGTERM);
        assert_eq!(parse_signal("HUP").unwrap(), libc::SIGHUP);
        assert_eq!(parse_signal("SIGKILL").unwrap(), libc::SIGKILL);
        assert!(parse_signal("SIGBOGUS").is_err());
    }
}
