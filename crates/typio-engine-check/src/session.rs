use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use typio_engine_manifest::EngineManifest;
use typio_engine_protocol::{
    EngineHello, EngineKind, Frame, HostHello, MessageType, Reply, Request,
};
use typio_runtime::core::engine::backend::process::request_timeout_for;
use typio_runtime::core::engine::backend::transport::{
    launch_worker, read_frame_with_timeout, read_response, write_frame_with_timeout,
};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct EngineSession {
    child: Option<Child>,
    stream: File,
    next_request_id: u64,
    runtime: VetRuntime,
}

struct VetRuntime {
    _root: tempfile::TempDir,
    config_dir: PathBuf,
    data_dir: PathBuf,
    state_dir: PathBuf,
}

impl VetRuntime {
    fn create() -> Result<Self, String> {
        let root = tempfile::Builder::new()
            .prefix("typio-engine-check-")
            .tempdir()
            .map_err(|error| format!("create isolated runtime directory: {error}"))?;
        let config_home = root.path().join("config");
        let data_home = root.path().join("data");
        let state_home = root.path().join("state");
        let config_dir = config_home.join("typio");
        let data_dir = data_home.join("typio");
        let state_dir = state_home.join("typio");
        for path in [&config_dir, &data_dir, &state_dir] {
            std::fs::create_dir_all(path)
                .map_err(|error| format!("create {}: {error}", path.display()))?;
        }
        Ok(Self {
            _root: root,
            config_dir,
            data_dir,
            state_dir,
        })
    }

    fn stage_model(&self, engine: &str, source: &Path) -> std::io::Result<()> {
        // The manifest is untrusted. Only use a single ordinary path component.
        if Path::new(engine).file_name() != Some(engine.as_ref()) {
            return Err(std::io::Error::other("invalid engine name"));
        }
        let dest = self.data_dir.join(engine);
        std::fs::create_dir(&dest)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                std::fs::copy(entry.path(), dest.join(entry.file_name()))?;
            }
        }
        Ok(())
    }

    fn xdg_home(path: &std::path::Path) -> &std::path::Path {
        path.parent().expect("Typio runtime directory has a parent")
    }
}

impl EngineSession {
    pub(crate) fn spawn(
        argv: &[String],
        manifest: &EngineManifest,
        model_dir: Option<&Path>,
    ) -> Result<(Self, EngineHello), String> {
        let runtime = VetRuntime::create()?;
        if let Some(source) = model_dir {
            runtime
                .stage_model(&manifest.name, source)
                .map_err(|e| format!("stage model from {}: {e}", source.display()))?;
        }
        let (child, host_stream) = launch_worker(
            argv,
            &runtime.config_dir.to_string_lossy(),
            &runtime.data_dir.to_string_lossy(),
            &runtime.state_dir.to_string_lossy(),
            &manifest.sandbox,
            &[
                ("XDG_CONFIG_HOME", VetRuntime::xdg_home(&runtime.config_dir)),
                ("XDG_DATA_HOME", VetRuntime::xdg_home(&runtime.data_dir)),
                ("XDG_STATE_HOME", VetRuntime::xdg_home(&runtime.state_dir)),
            ],
        )
        .map_err(|e| e.to_string())?;

        let mut session = Self {
            child: Some(child),
            stream: host_stream,
            next_request_id: 1,
            runtime,
        };
        let frame = session.read_frame(HANDSHAKE_TIMEOUT).inspect_err(|_| {
            session.terminate();
        })?;
        if frame.message_type != MessageType::EngineHello || frame.request_id != 0 {
            session.terminate();
            return Err(format!(
                "expected request-id 0 ENGINE_HELLO, got id {} {:?}",
                frame.request_id, frame.message_type
            ));
        }
        let hello = EngineHello::decode(&frame.payload).inspect_err(|_| {
            session.terminate();
        });
        let hello = hello.map_err(|error| format!("invalid ENGINE_HELLO: {error}"))?;
        Ok((session, hello))
    }

    pub(crate) fn send_host_hello(&mut self, engine: &str, kind: EngineKind) -> Result<(), String> {
        let hello = HostHello {
            engine: engine.to_string(),
            kind,
            config_dir: self.runtime.config_dir.to_string_lossy().into_owned(),
            data_dir: self.runtime.data_dir.to_string_lossy().into_owned(),
            state_dir: self.runtime.state_dir.to_string_lossy().into_owned(),
        };
        self.write_frame(
            &Frame::new(MessageType::HostHello, 0, hello.encode()),
            HANDSHAKE_TIMEOUT,
        )
    }

    pub(crate) fn request(&mut self, request: &Request) -> Result<Reply, String> {
        let timeout = request_timeout_for(request);
        let request_id = self.next_request_id;
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        self.write_frame(
            &Frame::new(MessageType::Request, request_id, request.encode()),
            timeout,
        )?;
        let frame = read_response(&mut self.stream, timeout).map_err(|e| e.to_string())?;
        if frame.request_id != request_id {
            return Err(format!(
                "response id mismatch: expected {request_id}, got {}",
                frame.request_id
            ));
        }
        if frame.message_type == MessageType::Error {
            return Err(format!(
                "engine protocol error: {}",
                String::from_utf8_lossy(&frame.payload)
            ));
        }
        if frame.message_type != MessageType::Response {
            return Err(format!("expected RESPONSE, got {:?}", frame.message_type));
        }
        Reply::decode(&frame.payload).map_err(|error| format!("invalid RESPONSE: {error}"))
    }

    pub(crate) fn stop(&mut self) -> Result<ExitStatus, String> {
        if self.child.is_none() {
            return Err("engine process is already stopped".to_string());
        }
        let request_id = self.next_request_id;
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        self.write_frame(
            &Frame::new(MessageType::Request, request_id, Request::Shutdown.encode()),
            CONTROL_TIMEOUT,
        )?;

        let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
        loop {
            let child = self.child.as_mut().expect("checked above");
            match child.try_wait() {
                Ok(Some(status)) => {
                    self.child.take();
                    return Ok(status);
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    self.terminate();
                    return Err("engine did not exit within 2 seconds of shutdown".to_string());
                }
                Err(error) => {
                    self.terminate();
                    return Err(format!("wait for engine shutdown: {error}"));
                }
            }
        }
    }

    fn read_frame(&mut self, timeout: Duration) -> Result<Frame, String> {
        read_frame_with_timeout(&mut self.stream, timeout)
            .map_err(|error| format!("read engine frame: {error}"))
    }

    fn write_frame(&mut self, frame: &Frame, timeout: Duration) -> Result<(), String> {
        write_frame_with_timeout(&mut self.stream, frame, timeout)
            .map_err(|error| format!("write engine frame: {error}"))
    }

    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for EngineSession {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_regular_files_without_exposing_the_source() {
        let runtime = VetRuntime::create().unwrap();
        let source = tempfile::tempdir().unwrap();
        let file = source.path().join("model");
        std::fs::write(&file, b"fixture").unwrap();
        std::os::unix::fs::symlink(&file, source.path().join("link")).unwrap();
        for name in ["", "..", "../escape", "/tmp", "a/b"] {
            assert!(runtime.stage_model(name, source.path()).is_err());
        }
        runtime.stage_model("voice", source.path()).unwrap();
        let dest = runtime.data_dir.join("voice");
        assert!(!dest.join("link").exists());
        assert_eq!(std::fs::read(dest.join("model")).unwrap(), b"fixture");
        std::fs::write(dest.join("model"), b"changed").unwrap();
        assert_eq!(std::fs::read(file).unwrap(), b"fixture");
    }
}
