//! Framed socketpair transport and sandboxed worker process spawning.

use super::super::{EngineError, Result};
use super::engine_protocol::{
    ENGINE_PROTOCOL_FD, Frame, PROTOCOL_MAJOR, PROTOCOL_MINOR, read_frame, write_frame,
};
use super::sandbox::{PreparedSandbox, apply_in_child};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant};
use typio_engine_manifest::SandboxPolicy;

/// Nonblocking stream adapter with one absolute deadline for a complete frame.
///
/// Socket-level `SO_RCVTIMEO`/`SO_SNDTIMEO` is process-global mutable state on
/// the file description and can be rejected by restricted runtimes. Polling a
/// nonblocking descriptor makes the deadline local to the current transaction
/// and matches the conformance runner's behavior.
struct DeadlineChannel<'a> {
    stream: &'a mut UnixStream,
    deadline: Instant,
}

impl<'a> DeadlineChannel<'a> {
    fn new(stream: &'a mut UnixStream, timeout: Duration) -> Self {
        Self {
            stream,
            deadline: Instant::now() + timeout,
        }
    }

    fn wait(&self, events: libc::c_short) -> io::Result<()> {
        loop {
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "engine protocol deadline expired",
                ));
            }
            let timeout_ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
            let mut descriptor = libc::pollfd {
                fd: self.stream.as_raw_fd(),
                events,
                revents: 0,
            };
            let result = unsafe { libc::poll(&mut descriptor, 1, timeout_ms) };
            if result > 0 {
                if descriptor.revents & libc::POLLNVAL != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "engine protocol descriptor became invalid",
                    ));
                }
                return Ok(());
            }
            if result == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "engine protocol deadline expired",
                ));
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

impl Read for DeadlineChannel<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.stream.read(buffer) {
                Ok(read) => return Ok(read),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.wait(libc::POLLIN)?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Write for DeadlineChannel<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        loop {
            match self.stream.write(buffer) {
                Ok(written) => return Ok(written),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.wait(libc::POLLOUT)?;
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Read one complete protocol frame within `timeout`.
pub(crate) fn read_frame_with_timeout(stream: &mut UnixStream, timeout: Duration) -> Result<Frame> {
    read_frame(&mut DeadlineChannel::new(stream, timeout))
}

/// Write one complete protocol frame within `timeout`.
pub(crate) fn write_frame_with_timeout(
    stream: &mut UnixStream,
    frame: &Frame,
    timeout: Duration,
) -> Result<()> {
    write_frame(&mut DeadlineChannel::new(stream, timeout), frame)
}

/// Spawn a sandboxed engine child process connected via a private `socketpair`
/// mapped to `ENGINE_PROTOCOL_FD` (fd 3).
pub(crate) fn launch_worker(
    argv: &[String],
    config_dir: &str,
    data_dir: &str,
    state_dir: &str,
    sandbox_policy: &SandboxPolicy,
) -> Result<(Child, UnixStream)> {
    let (host_stream, engine_stream) = UnixStream::pair()
        .map_err(|e| EngineError::Transport(format!("engine-protocol socketpair failed: {e}")))?;
    host_stream
        .set_nonblocking(true)
        .map_err(|e| EngineError::Transport(format!("engine-protocol nonblocking setup: {e}")))?;

    let sandbox =
        PreparedSandbox::prepare(&argv[0], config_dir, data_dir, state_dir, sandbox_policy);
    let ruleset_fd = sandbox.ruleset_raw_fd();
    let max_memory_bytes = sandbox.max_memory_bytes();

    let mut command = ProcessCommand::new(&argv[0]);
    let engine_fd = engine_stream.as_raw_fd();
    command.args(&argv[1..]);
    command
        .env(
            "TYPIO_ENGINE_PROTOCOL",
            format!("{PROTOCOL_MAJOR}.{PROTOCOL_MINOR}"),
        )
        .env("TYPIO_ENGINE_FD", ENGINE_PROTOCOL_FD.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    unsafe {
        command.pre_exec(move || {
            // Apply the sandbox before dup2 so ENGINE_PROTOCOL_FD (fd 3) cannot
            // clobber ruleset_fd if the kernel assigned fd 3 to the ruleset.
            apply_in_child(ruleset_fd, max_memory_bytes)?;
            if libc::dup2(engine_fd, ENGINE_PROTOCOL_FD) < 0 {
                return Err(io::Error::last_os_error());
            }
            if engine_fd != ENGINE_PROTOCOL_FD {
                libc::close(engine_fd);
            }
            Ok(())
        });
    }

    // ETXTBSY is transient while a package upgrade replaces an executable.
    const SPAWN_RETRIES: u32 = 10;
    let child = {
        let mut attempt = 0;
        loop {
            match command.spawn() {
                Ok(child) => break child,
                Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) && attempt < SPAWN_RETRIES => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => {
                    return Err(EngineError::Transport(format!("spawn {}: {e}", argv[0])));
                }
            }
        }
    };
    drop(sandbox);
    drop(engine_stream);
    Ok((child, host_stream))
}
