use std::fs::{self, File, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::resolve::ResolvedHooks;

const LOCK_FILE_NAME: &str = "hooks.lock";
const ACTIVE_DIR_NAME: &str = "active_sessions";
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Tracks active `gamerun` sessions on disk using an exclusive file lock (`File::lock`)
/// and per-PID marker files so `on_start` runs only when the FIRST game starts and `on_end`
/// runs only when the LAST game finishes (with optional `end_delay_ms` grace period).
pub struct ActiveSessionGuard {
    state_dir: PathBuf,
    pid: u32,
    hooks: ResolvedHooks,
    finished: bool,
}

impl ActiveSessionGuard {
    /// Registers `pid` as an active game session. If no other active sessions exist
    /// (after pruning stale PIDs), executes `hooks.on_start`.
    pub fn acquire(state_dir: PathBuf, hooks: ResolvedHooks) -> Self {
        Self::acquire_for_pid(state_dir, std::process::id(), hooks)
    }

    pub fn acquire_for_pid(state_dir: PathBuf, pid: u32, hooks: ResolvedHooks) -> Self {
        let should_run_start = Self::with_lock(&state_dir, |active_dir| {
            let active = prune_and_list_active_pids(active_dir);
            let was_empty = active.is_empty();
            let marker = active_dir.join(pid.to_string());
            let _ = fs::write(marker, b"active\n");
            was_empty
        })
        .unwrap_or(true);

        if should_run_start && !hooks.on_start.is_empty() {
            run_shell_hooks(
                "on_start",
                &hooks.on_start,
                Duration::from_millis(hooks.command_timeout_ms),
            );
        }

        Self {
            state_dir,
            pid,
            hooks,
            finished: false,
        }
    }

    /// Unregisters this session. If no other active sessions remain (including after
    /// `end_delay_ms`, if configured), executes `hooks.on_end`.
    pub fn finish(mut self) {
        let timeout = Duration::from_millis(self.hooks.command_timeout_ms);
        self.finish_inner(|cmds| run_shell_hooks("on_end", cmds, timeout));
    }

    /// Testable variant allowing a custom runner callback instead of spawning `sh -c`.
    pub fn finish_with_runner(mut self, runner: impl FnOnce(&[String])) {
        self.finish_inner(runner);
    }

    fn finish_inner(&mut self, runner: impl FnOnce(&[String])) {
        if self.finished {
            return;
        }
        self.finished = true;

        let remaining_now = Self::with_lock(&self.state_dir, |active_dir| {
            let _ = fs::remove_file(active_dir.join(self.pid.to_string()));
            prune_and_list_active_pids(active_dir).len()
        })
        .unwrap_or(0);

        if remaining_now > 0 {
            return;
        }

        if self.hooks.end_delay_ms > 0 {
            thread::sleep(Duration::from_millis(self.hooks.end_delay_ms));
            let remaining_after_delay = Self::with_lock(&self.state_dir, |active_dir| {
                prune_and_list_active_pids(active_dir).len()
            })
            .unwrap_or(0);
            if remaining_after_delay > 0 {
                return;
            }
        }

        if !self.hooks.on_end.is_empty() {
            runner(&self.hooks.on_end);
        }
    }

    fn with_lock<T>(state_dir: &Path, f: impl FnOnce(&Path) -> T) -> Option<T> {
        let active_dir = state_dir.join(ACTIVE_DIR_NAME);
        fs::create_dir_all(&active_dir).ok()?;

        let lock_path = state_dir.join(LOCK_FILE_NAME);
        let lock_file: File = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .ok()?;

        let _ = lock_file.lock();
        let result = f(&active_dir);
        let _ = lock_file.unlock();
        Some(result)
    }
}

impl Drop for ActiveSessionGuard {
    fn drop(&mut self) {
        if !self.finished {
            let timeout = Duration::from_millis(self.hooks.command_timeout_ms);
            self.finish_inner(|cmds| run_shell_hooks("on_end", cmds, timeout));
        }
    }
}

/// Runs a list of shell commands strictly in order via `sh -c` with non-interactive,
/// skip-on-fail, timeout-protected isolation:
/// - `stdin` is `/dev/null` and the child runs in a new session (`setsid`) with no controlling TTY
///   and `SUDO_ASKPASS` removed, so interactive prompts like `sudo` without `NOPASSWD` fail
///   immediately instead of hanging.
/// - Each command has a bounded `per_command_timeout`; if exceeded, the entire child process
///   group is terminated with `SIGKILL` and reaped so the chain never hangs.
/// - Any non-zero exit, spawn failure, or timeout is logged as a warning and skipped so all
///   subsequent commands in the chain still run in order.
pub fn run_shell_hooks(phase: &str, commands: &[String], per_command_timeout: Duration) {
    let timeout = per_command_timeout.max(Duration::from_millis(100));

    for cmd in commands {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut command = Command::new("sh");
        command
            .args(["-c", trimmed])
            .stdin(Stdio::null())
            .env_remove("SUDO_ASKPASS")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("DEBIAN_FRONTEND", "noninteractive");

        // Detach from any controlling terminal and start a dedicated process group so:
        // 1. `sudo` / TTY password prompts fail immediately instead of blocking.
        // 2. On timeout we can kill the entire process group (`-pgid`) with no leaked children.
        // SAFETY: `setsid()` is async-signal-safe and called in the child right before `exec`.
        unsafe {
            command.pre_exec(|| {
                let _ = libc::setsid();
                Ok(())
            });
        }

        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(err) => {
                eprintln!(
                    "gamerun: warning: failed to spawn {phase} hook (skipping): '{trimmed}': {err}"
                );
                continue;
            }
        };

        let pgid = child.id() as libc::pid_t;
        let deadline = Instant::now() + timeout;

        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        eprintln!(
                            "gamerun: warning: {phase} hook failed with {status} (skipping): {trimmed}"
                        );
                    }
                    break;
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        eprintln!(
                            "gamerun: warning: {phase} hook timed out after {}ms (killing & skipping): {trimmed}",
                            timeout.as_millis()
                        );
                        // Kill the entire process group led by `child`.
                        unsafe {
                            let _ = libc::kill(-pgid, libc::SIGKILL);
                        }
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    thread::sleep(remaining.min(POLL_INTERVAL));
                }
                Err(err) => {
                    eprintln!(
                        "gamerun: warning: failed waiting on {phase} hook (skipping): '{trimmed}': {err}"
                    );
                    unsafe {
                        let _ = libc::kill(-pgid, libc::SIGKILL);
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    }
}

fn prune_and_list_active_pids(active_dir: &Path) -> Vec<u32> {
    let Ok(entries) = fs::read_dir(active_dir) else {
        return Vec::new();
    };
    let mut alive = Vec::new();
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(s) = fname.to_str() else {
            let _ = fs::remove_file(entry.path());
            continue;
        };
        let Ok(pid) = s.parse::<u32>() else {
            let _ = fs::remove_file(entry.path());
            continue;
        };
        if is_pid_alive(pid) {
            alive.push(pid);
        } else {
            let _ = fs::remove_file(entry.path());
        }
    }
    alive
}

fn is_pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}
