//! Out-of-process engine supervisor and lifecycle backend.
//!
//! Typio Engine Protocol v2 runs over a private Unix file descriptor passed to
//! the sandboxed engine process as fd 3. Standard output and standard error are
//! reserved for logs. Each request and response is carried in a bounded binary
//! frame.
//!
//! A reply may also carry an `ActiveMode` record reflecting the engine's
//! current keyboard mode after the request was applied. The backend caches the
//! latest reported mode and surfaces transitions through
//! [`KeyboardEngine::take_changed_mode`].

use super::super::{
    Command, ContextOutput, Engine, EngineAvailability, EngineError, EngineInfo, EngineMode,
    EngineType, InputContext, InstanceHandle, KeyEvent, KeyProcessResult, KeyState, KeyboardEngine,
    Result, VoiceEngine,
};
use super::convert::{
    availability_from_wire, composition_from_wire, key_result_from_wire, keysym_to_u32,
    mode_from_wire, protocol_error, schema_field_from_wire, validate_engine_hello,
    wire_engine_kind,
};
use super::engine_protocol::{
    EngineEvent, EngineHello, Frame, HostHello, KeyEvent as WireKeyEvent, KeyState as WireKeyState,
    MessageType, Reply, ReplyRecord, Request,
};
use super::transport::{launch_worker, read_frame_with_timeout, write_frame_with_timeout};
use crate::config_schema::replace_process_engine_schema;
use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError, Weak};
use std::time::{Duration, Instant};
use typio_engine_manifest::SandboxPolicy;

const ENGINE_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const ENGINE_KEY_TIMEOUT: Duration = Duration::from_millis(50);
const ENGINE_REQUEST_TIMEOUT: Duration = Duration::from_millis(100);
const ENGINE_INIT_TIMEOUT: Duration = Duration::from_secs(60);
const ENGINE_RELOAD_TIMEOUT: Duration = Duration::from_secs(5);
const ENGINE_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const ENGINE_DEFAULT_TIMEOUT: Duration = Duration::from_millis(500);
const ENGINE_VOICE_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a healthy worker may take to act on `Shutdown` before it is killed.
const ENGINE_SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
/// How long an explicit instantiation waits for a predecessor worker to exit.
const ENGINE_PREDECESSOR_TIMEOUT: Duration = Duration::from_secs(5);

/// Respawn backoff cap exponent (`2^6 = 64s`).
const RECOVERY_BACKOFF_MAX_EXP: u32 = 6;

fn request_timeout_for(request: &Request) -> Duration {
    match request.operation() {
        "init" => ENGINE_INIT_TIMEOUT,
        "reload-config" => ENGINE_RELOAD_TIMEOUT,
        "invoke-command" => ENGINE_COMMAND_TIMEOUT,
        "process-key" => ENGINE_KEY_TIMEOUT,
        "availability" | "cancel" => ENGINE_REQUEST_TIMEOUT,
        "process-audio" => ENGINE_VOICE_TIMEOUT,
        _ => ENGINE_DEFAULT_TIMEOUT,
    }
}

/// Out-of-process, OS-sandboxed engine backend.
#[derive(Debug)]
pub struct ProcessBackend {
    info: EngineInfo,
    argv: Vec<String>,
    sandbox: SandboxPolicy,
    runtime_dirs: RuntimeDirs,
    engine: Option<ProcessEngine>,
    recovery: Option<std::sync::mpsc::Receiver<Result<ProcessEngine>>>,
    recovery_failures: u32,
    recovery_not_before: Option<Instant>,
    worker_lost: bool,
    slot: Arc<WorkerSlot>,
    schema_registered: bool,
    #[cfg(test)]
    mock_engine: Option<MockProcessEngine>,
}

#[derive(Debug, Clone, Default)]
struct RuntimeDirs {
    config: String,
    data: String,
    state: String,
}

impl ProcessBackend {
    /// Construct a backend with the default least-privilege sandbox policy.
    pub fn new(info: EngineInfo, argv: Vec<String>) -> Self {
        Self::with_sandbox(info, argv, SandboxPolicy::default())
    }

    /// Construct a backend with an explicit manifest [`SandboxPolicy`].
    pub fn with_sandbox(info: EngineInfo, argv: Vec<String>, sandbox: SandboxPolicy) -> Self {
        let slot = WorkerSlot::for_engine(&info.name);
        Self {
            info,
            argv,
            sandbox,
            runtime_dirs: RuntimeDirs::default(),
            engine: None,
            recovery: None,
            recovery_failures: 0,
            recovery_not_before: None,
            worker_lost: false,
            slot,
            schema_registered: false,
            #[cfg(test)]
            mock_engine: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_mock(info: EngineInfo) -> Self {
        let mock = MockProcessEngine {
            info: info.clone(),
            reloads: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        };
        let mut backend = Self::new(info, Vec::new());
        backend.mock_engine = Some(mock);
        backend
    }

    #[cfg(test)]
    pub(crate) fn process_reload_count(&self) -> Option<usize> {
        self.mock_engine
            .as_ref()
            .map(|engine| engine.reloads.load(Ordering::Relaxed))
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn mock_reload_count(&self) -> usize {
        self.mock_engine
            .as_ref()
            .map(|engine| engine.reloads.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Immutable engine metadata.
    pub fn info(&self) -> &EngineInfo {
        &self.info
    }

    /// Mutable engine metadata, for registry-side enrichment (languages).
    pub(crate) fn info_mut(&mut self) -> &mut EngineInfo {
        &mut self.info
    }

    /// Set host-owned runtime directories sent in `HostHello`.
    pub(crate) fn set_runtime_dirs(&mut self, instance: &InstanceHandle) {
        let (config, data, state) = instance.runtime_dirs();
        self.runtime_dirs = RuntimeDirs {
            config: config.to_string(),
            data: data.to_string(),
            state: state.to_string(),
        };
    }

    /// Validate the worker's HELLO and register its configuration schema,
    /// then stop it before heavyweight engine initialisation begins.
    pub fn probe_schema(&mut self) -> Result<()> {
        if self.argv.is_empty() || self.argv[0].is_empty() {
            return Err(EngineError::InvalidArgument);
        }
        ProcessEngine::probe_schema(&self.info, &self.argv, &self.runtime_dirs, &self.sandbox)?;
        self.schema_registered = true;
        Ok(())
    }

    /// Start the engine process if needed.
    pub fn instantiate(&mut self) -> Result<()> {
        #[cfg(test)]
        if self.mock_engine.is_some() {
            return Ok(());
        }
        self.recovery = None;
        self.recovery_failures = 0;
        self.recovery_not_before = None;
        self.worker_lost = false;
        if let Some(poisoned) = self.engine.take_if(|engine| engine.is_poisoned()) {
            retire_off_thread(poisoned);
        }
        if self.engine.is_some() {
            return Ok(());
        }
        if self.argv.is_empty() || self.argv[0].is_empty() {
            return Err(EngineError::InvalidArgument);
        }
        let lease = self.slot.lease(Some(ENGINE_PREDECESSOR_TIMEOUT))?;
        self.engine = Some(ProcessEngine::spawn(
            self.info.clone(),
            &self.argv,
            &self.runtime_dirs,
            &self.sandbox,
            !self.schema_registered,
            lease,
        )?);
        self.schema_registered = true;
        Ok(())
    }

    /// Whether the engine process has been started and is healthy.
    pub fn is_instantiated(&self) -> bool {
        #[cfg(test)]
        if self.mock_engine.is_some() {
            return true;
        }
        self.engine
            .as_ref()
            .map(|e| !e.is_poisoned())
            .unwrap_or(false)
    }

    /// Execute a closure with a mutable reference to the engine process.
    pub fn with_engine<F, R>(&mut self, f: F) -> Option<R>
    where
        F: FnOnce(&mut dyn Engine) -> R,
    {
        #[cfg(test)]
        if let Some(engine) = self.mock_engine.as_mut() {
            return Some(f(engine));
        }
        self.recover_poisoned();
        let result = self.engine.as_mut().map(|e| f(e));
        if result.is_some() {
            self.note_recovery_success();
        }
        result
    }

    fn recover_poisoned(&mut self) {
        #[cfg(test)]
        if self.mock_engine.is_some() {
            return;
        }
        if let Some(rx) = self.recovery.as_ref() {
            match rx.try_recv() {
                Ok(Ok(engine)) => {
                    log::info!("Engine '{}' respawned asynchronously", self.info.name);
                    self.engine = Some(engine);
                    self.recovery = None;
                    self.worker_lost = false;
                }
                Ok(Err(e)) => {
                    log::error!("Engine '{}' async respawn failed: {:?}", self.info.name, e);
                    self.recovery = None;
                    self.record_recovery_failure();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    log::error!("Engine '{}' async respawn vanished", self.info.name);
                    self.recovery = None;
                    self.record_recovery_failure();
                }
            }
        }

        if let Some(poisoned) = self.engine.take_if(|engine| engine.is_poisoned()) {
            self.worker_lost = true;
            retire_off_thread(poisoned);
        }
        let respawn = self.worker_lost
            && self.recovery.is_none()
            && self.argv.first().is_some_and(|program| !program.is_empty())
            && self
                .recovery_not_before
                .is_none_or(|not_before| Instant::now() >= not_before);
        if !respawn {
            return;
        }

        let (tx, rx) = std::sync::mpsc::channel();
        let info = self.info.clone();
        let argv = self.argv.clone();
        let runtime_dirs = self.runtime_dirs.clone();
        let sandbox = self.sandbox.clone();
        let slot = Arc::clone(&self.slot);
        let _ = std::thread::Builder::new()
            .name("typio-engine-respawn".into())
            .spawn(move || {
                let name = info.name.clone();
                let result = slot
                    .lease(None)
                    .and_then(|lease| {
                        ProcessEngine::spawn(info, &argv, &runtime_dirs, &sandbox, false, lease)
                    })
                    .and_then(|engine| engine.request(&Request::Initialize, None).map(|_| engine));
                if tx.send(result).is_err() {
                    log::debug!("Engine '{name}' async respawn result discarded");
                }
            });
        self.recovery = Some(rx);
    }

    fn record_recovery_failure(&mut self) {
        self.recovery_failures = self.recovery_failures.saturating_add(1);
        let exp = (self.recovery_failures - 1).min(RECOVERY_BACKOFF_MAX_EXP);
        let secs = 1u64 << exp;
        self.recovery_not_before = Some(Instant::now() + Duration::from_secs(secs));
        log::warn!(
            "Engine '{}' recovery failed {} time(s); next respawn attempt in >= {}s",
            self.info.name,
            self.recovery_failures,
            secs
        );
    }

    fn note_recovery_success(&mut self) {
        if self.recovery_failures != 0 || self.recovery_not_before.is_some() {
            self.recovery_failures = 0;
            self.recovery_not_before = None;
        }
    }

    /// Execute a closure with an immutable reference to the engine process.
    pub fn with_engine_ref<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&dyn Engine) -> R,
    {
        #[cfg(test)]
        if let Some(engine) = self.mock_engine.as_ref() {
            return Some(f(engine));
        }
        self.engine.as_ref().map(|e| f(e))
    }

    /// Stop the engine process.
    pub fn destroy(&mut self) {
        #[cfg(test)]
        self.mock_engine.take();
        if let Some(engine) = self.engine.take() {
            retire_off_thread(engine);
        }
        self.recovery = None;
        self.recovery_failures = 0;
        self.recovery_not_before = None;
        self.worker_lost = false;
        if self.schema_registered {
            let _ = replace_process_engine_schema(&self.info.name, &[]);
            self.schema_registered = false;
        }
    }

    /// Snapshot the active voice worker for an inference job.
    pub(crate) fn voice_handle(&mut self) -> Option<VoiceProcessHandle> {
        #[cfg(test)]
        if self.mock_engine.is_some() {
            return None;
        }
        self.recover_poisoned();
        self.engine.as_ref().cloned().map(VoiceProcessHandle)
    }
}

impl Drop for ProcessBackend {
    fn drop(&mut self) {
        self.destroy();
        let _ = self
            .slot
            .wait_vacant(ENGINE_SHUTDOWN_GRACE + ENGINE_DEFAULT_TIMEOUT);
    }
}

/// Thread-safe, owned handle to one running voice worker.
pub struct VoiceProcessHandle(ProcessEngine);

impl VoiceProcessHandle {
    /// Run inference through the captured worker transport.
    pub fn process_audio(&self, samples: &[f32]) -> Option<String> {
        self.0.process_audio(samples)
    }
}

#[derive(Clone)]
struct ProcessEngine {
    info: Arc<EngineInfo>,
    shared: Arc<ProcessEngineShared>,
}

struct ProcessEngineShared {
    process: Mutex<EngineProcess>,
    poisoned: AtomicBool,
    observed: Mutex<ModeObservation>,
    _lease: WorkerLease,
}

#[derive(Default)]
struct ModeObservation {
    last: Option<EngineMode>,
    changed: bool,
}

struct EngineProcess {
    child: Child,
    stream: UnixStream,
    next_request_id: u64,
}

impl std::fmt::Debug for ProcessEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessEngine")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
struct WorkerSlot {
    occupied: Mutex<bool>,
    vacated: Condvar,
}

struct WorkerLease(Arc<WorkerSlot>);

impl WorkerSlot {
    fn for_engine(engine: &str) -> Arc<Self> {
        static SLOTS: OnceLock<Mutex<HashMap<String, Weak<WorkerSlot>>>> = OnceLock::new();
        let mut slots = SLOTS
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = slots.get(engine).and_then(Weak::upgrade) {
            return slot;
        }
        slots.retain(|_, slot| slot.strong_count() > 0);
        let slot = Arc::new(Self::default());
        slots.insert(engine.to_owned(), Arc::downgrade(&slot));
        slot
    }

    fn lease(self: &Arc<Self>, timeout: Option<Duration>) -> Result<WorkerLease> {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        let mut occupied = self.occupied.lock().unwrap_or_else(PoisonError::into_inner);
        while *occupied {
            occupied = match deadline {
                None => self
                    .vacated
                    .wait(occupied)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(EngineError::Transport(
                            "previous engine worker has not exited".into(),
                        ));
                    }
                    self.vacated
                        .wait_timeout(occupied, remaining)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
        *occupied = true;
        Ok(WorkerLease(Arc::clone(self)))
    }

    fn wait_vacant(&self, timeout: Duration) -> bool {
        let occupied = self.occupied.lock().unwrap_or_else(PoisonError::into_inner);
        let (occupied, _) = self
            .vacated
            .wait_timeout_while(occupied, timeout, |occupied| *occupied)
            .unwrap_or_else(PoisonError::into_inner);
        !*occupied
    }
}

impl Drop for WorkerLease {
    fn drop(&mut self) {
        *self
            .0
            .occupied
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = false;
        self.0.vacated.notify_all();
    }
}

fn wait_for_exit(child: &mut Child, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn retire_off_thread(engine: ProcessEngine) {
    let _ = std::thread::Builder::new()
        .name("typio-engine-reap".into())
        .spawn(move || drop(engine));
}

fn stop_child(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn read_and_register_engine_hello(info: &EngineInfo, stream: &mut UnixStream) -> Result<()> {
    let hello = read_frame_with_timeout(stream, ENGINE_HANDSHAKE_TIMEOUT)?;
    if hello.message_type != MessageType::EngineHello {
        return Err(EngineError::Transport(format!(
            "engine-protocol expected hello, got {:?}",
            hello.message_type
        )));
    }
    let hello = EngineHello::decode(&hello.payload).map_err(protocol_error)?;
    validate_engine_hello(info, &hello)?;
    let fields = hello
        .schema
        .iter()
        .map(schema_field_from_wire)
        .collect::<Vec<_>>();
    replace_process_engine_schema(&info.name, &fields).map_err(|error| {
        EngineError::Transport(format!(
            "engine-protocol rejected schema for '{}': {error:?}",
            info.name
        ))
    })
}

impl ProcessEngine {
    fn probe_schema(
        info: &EngineInfo,
        argv: &[String],
        runtime_dirs: &RuntimeDirs,
        sandbox: &SandboxPolicy,
    ) -> Result<()> {
        let (child, mut stream) = launch_worker(
            argv,
            &runtime_dirs.config,
            &runtime_dirs.data,
            &runtime_dirs.state,
            sandbox,
        )?;
        let result = read_and_register_engine_hello(info, &mut stream);
        stop_child(child);
        result
    }

    fn spawn(
        info: EngineInfo,
        argv: &[String],
        runtime_dirs: &RuntimeDirs,
        sandbox: &SandboxPolicy,
        remove_schema_on_failure: bool,
        lease: WorkerLease,
    ) -> Result<Self> {
        let (child, mut host_stream) = launch_worker(
            argv,
            &runtime_dirs.config,
            &runtime_dirs.data,
            &runtime_dirs.state,
            sandbox,
        )?;

        let handshake = (|| -> Result<()> {
            read_and_register_engine_hello(&info, &mut host_stream)?;

            let host_hello = HostHello {
                engine: info.name.clone(),
                kind: wire_engine_kind(info.engine_type),
                config_dir: runtime_dirs.config.clone(),
                data_dir: runtime_dirs.data.clone(),
                state_dir: runtime_dirs.state.clone(),
            };
            write_frame_with_timeout(
                &mut host_stream,
                &Frame::new(MessageType::HostHello, 0, host_hello.encode()),
                ENGINE_HANDSHAKE_TIMEOUT,
            )?;
            Ok(())
        })();
        if let Err(error) = handshake {
            stop_child(child);
            if remove_schema_on_failure {
                let _ = replace_process_engine_schema(&info.name, &[]);
            }
            return Err(error);
        }

        Ok(Self {
            info: Arc::new(info),
            shared: Arc::new(ProcessEngineShared {
                process: Mutex::new(EngineProcess {
                    child,
                    stream: host_stream,
                    next_request_id: 1,
                }),
                poisoned: AtomicBool::new(false),
                observed: Mutex::new(ModeObservation::default()),
                _lease: lease,
            }),
        })
    }

    fn poison(&self, process: &mut EngineProcess, op: &str, error: &EngineError) {
        if self.shared.poisoned.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = process.child.kill();
        log::warn!(
            "engine-protocol transport error during '{op}': {error:?} — \
             worker poisoned, will respawn on next request"
        );
    }

    fn is_poisoned(&self) -> bool {
        self.shared.poisoned.load(Ordering::Acquire)
    }

    fn observe_active_mode(&self, mode: &EngineMode) {
        if let Ok(mut observed) = self.shared.observed.lock() {
            let differs = observed
                .last
                .as_ref()
                .map(|prev| prev.id != mode.id)
                .unwrap_or(true);
            if differs {
                observed.last = Some(mode.clone());
                observed.changed = true;
            }
        }
    }

    fn request(&self, request: &Request, ctx: Option<&mut InputContext>) -> Result<WorkerReply> {
        let process = self
            .shared
            .process
            .lock()
            .map_err(|_| EngineError::Transport("worker lock poisoned".into()))?;
        self.request_locked(process, request, ctx)
    }

    fn try_request(
        &self,
        request: &Request,
        ctx: Option<&mut InputContext>,
    ) -> Result<Option<WorkerReply>> {
        let process = match self.shared.process.try_lock() {
            Ok(process) => process,
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Poisoned(_)) => {
                return Err(EngineError::Transport("worker lock poisoned".into()));
            }
        };
        self.request_locked(process, request, ctx).map(Some)
    }

    fn request_locked(
        &self,
        mut process: MutexGuard<'_, EngineProcess>,
        request: &Request,
        mut ctx: Option<&mut InputContext>,
    ) -> Result<WorkerReply> {
        let operation = request.operation();
        if self.is_poisoned() {
            return Err(EngineError::Transport(format!(
                "engine-protocol worker is poisoned (previous transport error); op='{operation}'"
            )));
        }

        let timeout = request_timeout_for(request);
        let request_id = process.next_request_id;
        process.next_request_id = process.next_request_id.wrapping_add(1).max(1);
        let payload = request.encode();
        let write_result = write_frame_with_timeout(
            &mut process.stream,
            &Frame::new(MessageType::Request, request_id, payload),
            timeout,
        );
        if let Err(ref e) = write_result {
            self.poison(&mut process, operation, e);
            return Err(e.clone());
        }

        let deadline = Instant::now() + timeout;
        let frame = loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let frame = match read_frame_with_timeout(&mut process.stream, remaining) {
                Ok(f) => f,
                Err(e) => {
                    self.poison(&mut process, operation, &e);
                    return Err(e);
                }
            };
            if frame.message_type == MessageType::Event {
                if let Ok(event) = EngineEvent::decode(&frame.payload) {
                    log::debug!("Engine '{}' event: {event:?}", self.info.name);
                }
                continue;
            }
            break frame;
        };

        if frame.request_id != request_id {
            let err = EngineError::Transport(format!(
                "engine-protocol response id mismatch: expected {request_id}, got {}",
                frame.request_id
            ));
            self.poison(&mut process, operation, &err);
            return Err(err);
        }
        if frame.message_type == MessageType::Error {
            let message = String::from_utf8_lossy(&frame.payload);
            return Err(EngineError::Transport(message.into_owned()));
        }
        if frame.message_type != MessageType::Response {
            let err = EngineError::Transport(format!(
                "engine-protocol expected response, got {:?}",
                frame.message_type
            ));
            self.poison(&mut process, operation, &err);
            return Err(err);
        }

        let mut reply = WorkerReply::default();
        let wire_reply = Reply::decode(&frame.payload).map_err(protocol_error)?;
        for record in wire_reply.records {
            self.handle_response_record(record, &mut reply, ctx.as_deref_mut())?;
        }
        if let Some(err) = reply.error.take() {
            return Err(match err.split('\t').next().unwrap_or("") {
                "NOT_FOUND" => EngineError::NotFound,
                "NOT_SUPPORTED" => EngineError::NotSupported,
                _ => EngineError::Transport(err),
            });
        }
        if let Some(mode) = reply.active_mode.as_ref() {
            self.observe_active_mode(mode);
        }
        Ok(reply)
    }

    fn handle_response_record(
        &self,
        record: ReplyRecord,
        reply: &mut WorkerReply,
        ctx: Option<&mut InputContext>,
    ) -> Result<()> {
        match record {
            ReplyRecord::Ok => {}
            ReplyRecord::Error(error) => reply.error = Some(error),
            ReplyRecord::KeyResult(result) => reply.key_result = Some(key_result_from_wire(result)),
            ReplyRecord::Availability(state) => {
                reply.availability = Some(availability_from_wire(state));
            }
            ReplyRecord::Text(text) => reply.text = Some(text),
            ReplyRecord::Mode(mode) => reply.modes.push(mode_from_wire(mode)),
            ReplyRecord::Command(command) => reply.commands.push(Command {
                id: command.id,
                label: command.label,
            }),
            ReplyRecord::ActiveMode(mode) => reply.active_mode = Some(mode_from_wire(mode)),
            ReplyRecord::Composition(composition) => {
                if let Some(ctx) = ctx {
                    ctx.push_output(ContextOutput::Composition(composition_from_wire(
                        composition,
                    )));
                }
            }
            ReplyRecord::Commit(text) => {
                if let Some(ctx) = ctx {
                    ctx.push_output(ContextOutput::Commit(text));
                }
            }
            ReplyRecord::Clear => {
                if let Some(ctx) = ctx {
                    ctx.push_output(ContextOutput::Clear);
                }
            }
        }
        Ok(())
    }
}

impl Drop for ProcessEngineShared {
    fn drop(&mut self) {
        let poisoned = *self.poisoned.get_mut();
        let process = self
            .process
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if !poisoned {
            let request_id = process.next_request_id;
            let sent = write_frame_with_timeout(
                &mut process.stream,
                &Frame::new(MessageType::Request, request_id, Request::Shutdown.encode()),
                ENGINE_DEFAULT_TIMEOUT,
            );
            if sent.is_ok() {
                wait_for_exit(&mut process.child, ENGINE_SHUTDOWN_GRACE);
            }
        }
        let _ = process.child.kill();
        let _ = process.child.wait();
    }
}

impl Engine for ProcessEngine {
    fn info(&self) -> &EngineInfo {
        &self.info
    }

    fn init(&mut self, _instance: &mut InstanceHandle) -> Result<()> {
        self.request(&Request::Initialize, None).map(|_| ())
    }

    fn deactivate(&mut self) {
        if self.info.engine_type == EngineType::Voice {
            let _ = self.try_request(&Request::Deactivate, None);
        } else {
            let _ = self.request(&Request::Deactivate, None);
        }
    }

    fn focus_in(&mut self, ctx: &mut InputContext) {
        let _ = self.request(&Request::FocusIn(ctx.id()), Some(ctx));
    }

    fn focus_out(&mut self, ctx: &mut InputContext) {
        let _ = self.request(&Request::FocusOut(ctx.id()), Some(ctx));
    }

    fn reset(&mut self, ctx: &mut InputContext) {
        let _ = self.request(&Request::Reset(ctx.id()), Some(ctx));
    }

    fn reload_config(&mut self) -> Result<()> {
        if self.info.engine_type == EngineType::Voice {
            return match self.try_request(&Request::ReloadConfig, None)? {
                Some(_) => Ok(()),
                None => Err(EngineError::Transport(
                    "voice worker busy; reload deferred".into(),
                )),
            };
        }
        self.request(&Request::ReloadConfig, None).map(|_| ())
    }

    fn as_keyboard(&mut self) -> Option<&mut dyn KeyboardEngine> {
        (self.info.engine_type == EngineType::Keyboard).then_some(self)
    }

    fn as_keyboard_ref(&self) -> Option<&dyn KeyboardEngine> {
        (self.info.engine_type == EngineType::Keyboard).then_some(self)
    }

    fn as_voice(&mut self) -> Option<&mut dyn VoiceEngine> {
        (self.info.engine_type == EngineType::Voice).then_some(self)
    }

    fn as_voice_ref(&self) -> Option<&dyn VoiceEngine> {
        (self.info.engine_type == EngineType::Voice).then_some(self)
    }

    fn list_commands(&self) -> Vec<Command> {
        self.request(&Request::ListCommands, None)
            .map(|reply| reply.commands)
            .unwrap_or_default()
    }

    fn invoke_command(&mut self, id: &str) -> Result<()> {
        self.request(&Request::InvokeCommand(id.to_string()), None)
            .map(|_| ())
    }

    fn on_config_change(&mut self, _key: &str, _value: &str) {
        if self.info.engine_type == EngineType::Voice {
            return;
        }
        if let Err(error) = self.request(&Request::ReloadConfig, None) {
            log::warn!("Engine '{}' config reload failed: {error}", self.info.name);
        }
    }

    fn availability(&self) -> EngineAvailability {
        match self.try_request(&Request::Availability, None) {
            Ok(Some(reply)) => reply.availability.unwrap_or(EngineAvailability::Failed),
            Ok(None) => EngineAvailability::Preparing,
            Err(_) => EngineAvailability::Failed,
        }
    }
}

impl KeyboardEngine for ProcessEngine {
    fn process_key(&mut self, ctx: &mut InputContext, event: &KeyEvent) -> KeyProcessResult {
        let request = Request::ProcessKey(WireKeyEvent {
            context_id: ctx.id(),
            state: match event.state {
                KeyState::Press => WireKeyState::Press,
                KeyState::Release => WireKeyState::Release,
            },
            keycode: event.code,
            keysym: keysym_to_u32(event.sym),
            modifiers: event.modifiers,
            unicode: event.unicode,
            time: event.time,
            is_repeat: event.is_repeat,
            base_keysym: event.base_keysym,
        });
        self.request(&request, Some(ctx))
            .map(|reply| reply.key_result.unwrap_or(KeyProcessResult::NotHandled))
            .unwrap_or(KeyProcessResult::NotHandled)
    }

    fn list_modes(&self) -> Vec<EngineMode> {
        self.request(&Request::ListModes, None)
            .map(|reply| reply.modes)
            .unwrap_or_default()
    }

    fn get_active_mode(&self, ctx: &InputContext) -> Option<EngineMode> {
        self.request(&Request::GetActiveMode(ctx.id()), None)
            .ok()
            .and_then(|reply| reply.active_mode)
    }

    fn set_active_mode(&mut self, ctx: &mut InputContext, mode_id: Option<&str>) -> Result<()> {
        let request = Request::SetActiveMode {
            context_id: ctx.id(),
            mode_id: mode_id.map(str::to_string),
        };
        self.request(&request, Some(ctx)).map(|_| ())
    }

    fn commit_candidate(&mut self, ctx: &mut InputContext, candidate_index: i32) -> Result<()> {
        let request = Request::CommitCandidate {
            context_id: ctx.id(),
            index: candidate_index,
        };
        self.request(&request, Some(ctx)).map(|_| ())
    }

    fn take_changed_mode(&mut self) -> Option<EngineMode> {
        let mut observed = self.shared.observed.lock().ok()?;
        if observed.changed {
            observed.changed = false;
            observed.last.clone()
        } else {
            None
        }
    }
}

impl VoiceEngine for ProcessEngine {
    fn process_audio(&self, samples: &[f32]) -> Option<String> {
        let mut bytes = Vec::with_capacity(std::mem::size_of_val(samples));
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        self.request(&Request::ProcessAudio(bytes), None)
            .ok()
            .and_then(|reply| reply.text)
    }
}

#[derive(Default)]
struct WorkerReply {
    error: Option<String>,
    key_result: Option<KeyProcessResult>,
    availability: Option<EngineAvailability>,
    text: Option<String>,
    modes: Vec<EngineMode>,
    commands: Vec<Command>,
    active_mode: Option<EngineMode>,
}

#[cfg(test)]
#[derive(Debug)]
struct MockProcessEngine {
    info: EngineInfo,
    reloads: Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(test)]
impl Engine for MockProcessEngine {
    fn info(&self) -> &EngineInfo {
        &self.info
    }

    fn init(&mut self, _instance: &mut InstanceHandle) -> Result<()> {
        Ok(())
    }

    fn deactivate(&mut self) {}
    fn focus_in(&mut self, _ctx: &mut InputContext) {}
    fn focus_out(&mut self, _ctx: &mut InputContext) {}
    fn reset(&mut self, _ctx: &mut InputContext) {}

    fn reload_config(&mut self) -> Result<()> {
        self.reloads.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn as_keyboard(&mut self) -> Option<&mut dyn KeyboardEngine> {
        (self.info.engine_type == EngineType::Keyboard).then_some(self as &mut dyn KeyboardEngine)
    }

    fn as_keyboard_ref(&self) -> Option<&dyn KeyboardEngine> {
        (self.info.engine_type == EngineType::Keyboard).then_some(self as &dyn KeyboardEngine)
    }

    fn as_voice(&mut self) -> Option<&mut dyn VoiceEngine> {
        (self.info.engine_type == EngineType::Voice).then_some(self as &mut dyn VoiceEngine)
    }

    fn as_voice_ref(&self) -> Option<&dyn VoiceEngine> {
        (self.info.engine_type == EngineType::Voice).then_some(self as &dyn VoiceEngine)
    }

    fn list_commands(&self) -> Vec<Command> {
        vec![Command {
            id: "diagnose".into(),
            label: "Run diagnostics".into(),
        }]
    }

    fn invoke_command(&mut self, id: &str) -> Result<()> {
        (id == "diagnose")
            .then_some(())
            .ok_or(EngineError::NotFound)
    }
}

#[cfg(test)]
impl KeyboardEngine for MockProcessEngine {
    fn process_key(&mut self, _ctx: &mut InputContext, _event: &KeyEvent) -> KeyProcessResult {
        KeyProcessResult::NotHandled
    }
}

#[cfg(test)]
impl VoiceEngine for MockProcessEngine {
    fn process_audio(&self, _samples: &[f32]) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_schema::ConfigDefault;
    use crate::core::engine::backend::engine_protocol::{EngineKind, SchemaDefault, SchemaField};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn recovery_backoff_doubles_and_caps() {
        let info = EngineInfo::new("backoff-test", EngineType::Keyboard);
        let mut backend = ProcessBackend::new(info, vec![]);
        assert!(backend.recovery_not_before.is_none());

        for want in [1u64, 2, 4, 8, 16, 32, 64, 64, 64] {
            backend.record_recovery_failure();
            let not_before = backend
                .recovery_not_before
                .expect("backoff deadline set after failure");
            let remaining = not_before
                .saturating_duration_since(Instant::now())
                .as_secs();
            assert!(
                remaining + 1 >= want && remaining <= want + 1,
                "expected ~{want}s backoff, got {remaining}s (failures = {})",
                backend.recovery_failures
            );
        }

        backend.note_recovery_success();
        assert_eq!(backend.recovery_failures, 0);
        assert!(backend.recovery_not_before.is_none());
    }

    #[test]
    fn recovery_backoff_cleared_by_destroy() {
        let info = EngineInfo::new("backoff-reset", EngineType::Keyboard);
        let mut backend = ProcessBackend::new(info, vec!["/bin/true".into()]);
        backend.record_recovery_failure();
        backend.record_recovery_failure();
        assert!(backend.recovery_not_before.is_some());

        backend.destroy();
        assert_eq!(backend.recovery_failures, 0);
        assert!(backend.recovery_not_before.is_none());
    }

    fn settle_recovery(backend: &mut ProcessBackend) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while backend.recovery.is_some() {
            assert!(Instant::now() < deadline, "respawn never resolved");
            std::thread::sleep(Duration::from_millis(5));
            backend.recover_poisoned();
        }
    }

    #[test]
    fn failed_respawn_is_retried_once_backoff_expires() {
        let info = EngineInfo::new("respawn-retry", EngineType::Keyboard);
        let mut backend = ProcessBackend::new(info, vec!["false".into()]);
        backend.worker_lost = true;

        backend.recover_poisoned();
        assert!(backend.recovery.is_some());
        settle_recovery(&mut backend);
        assert_eq!(backend.recovery_failures, 1);
        assert!(backend.engine.is_none());
        assert!(backend.worker_lost);

        backend.recover_poisoned();
        assert!(backend.recovery.is_none());

        backend.recovery_not_before = Some(Instant::now());
        backend.recover_poisoned();
        assert!(backend.recovery.is_some());
        settle_recovery(&mut backend);
        assert_eq!(backend.recovery_failures, 2);

        backend.destroy();
        assert!(!backend.worker_lost);
    }

    #[test]
    fn vanished_respawn_counts_as_a_failed_recovery() {
        let info = EngineInfo::new("respawn-vanished", EngineType::Keyboard);
        let mut backend = ProcessBackend::new(info, vec!["false".into()]);
        backend.worker_lost = true;
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx);
        backend.recovery = Some(rx);
        backend.recover_poisoned();
        assert_eq!(backend.recovery_failures, 1);
        assert!(backend.recovery.is_none());
        assert!(backend.worker_lost);
    }

    /// Protocol v2 binary scripted worker: sends EngineHello, ignores requests,
    /// exits cleanly on Shutdown (opcode 2), optionally creating argv[2].
    const SCRIPTED_WORKER: &str = r#"#!/usr/bin/env python3
import os
import struct
import sys

fd = int(os.environ.get("TYPIO_ENGINE_FD", "3"))
name = sys.argv[1].encode()
# EngineHello v2: major=2, minor=0, engine_str, kind=0(keyboard), schema_count=0
payload = struct.pack("!HHI", 2, 0, len(name)) + name + struct.pack("!BI", 0, 0)
os.write(fd, struct.pack("!IHHIIQI", 0x54594550, 2, 0, 1, 0, 0, len(payload)) + payload)

def read_exact(size):
    data = b""
    while len(data) < size:
        chunk = os.read(fd, size - len(data))
        if not chunk:
            sys.exit(0)
        data += chunk
    return data

while True:
    header = read_exact(28)
    _, _, _, msg_type, _, _, length = struct.unpack("!IHHIIQI", header)
    body = read_exact(length)
    # Request message_type == 3, Shutdown opcode == 2
    if msg_type == 3 and len(body) == 1 and body[0] == 2:
        if len(sys.argv) > 2:
            open(sys.argv[2], "w").close()
        sys.exit(0)
"#;

    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("typio-runtime-{name}-{}", std::process::id()));
            let _ = fs::remove_file(&path);
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn scripted_argv(test: &str, args: &[&str]) -> (EngineInfo, Vec<String>, TempFile) {
        let script = TempFile::new(&format!("{test}.py"));
        fs::write(&script.0, SCRIPTED_WORKER).unwrap();
        fs::set_permissions(&script.0, fs::Permissions::from_mode(0o755)).unwrap();
        let name = format!("scripted_{}", test.replace('-', "_"));
        let mut argv = vec![script.0.to_string_lossy().into_owned(), name.clone()];
        argv.extend(args.iter().map(|arg| arg.to_string()));
        let info = EngineInfo::new(&name, EngineType::Keyboard);
        (info, argv, script)
    }

    fn scripted_sandbox() -> SandboxPolicy {
        SandboxPolicy {
            network: false,
            read_paths: Vec::new(),
            write_paths: vec![std::env::temp_dir().to_string_lossy().into_owned()],
            max_memory_mb: None,
        }
    }

    fn scripted_backend(test: &str, args: &[&str]) -> (ProcessBackend, TempFile) {
        let (info, argv, script) = scripted_argv(test, args);
        let mut backend = ProcessBackend::with_sandbox(info, argv, scripted_sandbox());
        backend.instantiate().unwrap();
        (backend, script)
    }

    fn worker_pid(backend: &ProcessBackend) -> u32 {
        let engine = backend.engine.as_ref().unwrap();
        engine.shared.process.lock().unwrap().child.id()
    }

    fn process_state(pid: u32) -> Option<char> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        stat.rsplit_once(") ")?.1.chars().next()
    }

    fn wait_for_state(pid: u32, want: Option<char>) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if process_state(pid) == want {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn stalled_key_request_poisons_without_reaping_on_the_caller() {
        let (mut backend, _script) = scripted_backend("stalled-key", &[]);
        let pid = worker_pid(&backend);
        let key = Request::ProcessKey(WireKeyEvent {
            context_id: 1,
            state: WireKeyState::Release,
            keycode: 30,
            keysym: 0x61,
            modifiers: 0,
            unicode: 0x61,
            time: 0,
            is_repeat: false,
            base_keysym: 0x61,
        });
        let started = Instant::now();
        let reply = backend.engine.as_ref().unwrap().request(&key, None);
        let elapsed = started.elapsed();
        assert!(reply.is_err());
        assert!(elapsed < ENGINE_KEY_TIMEOUT + Duration::from_millis(250));
        assert!(backend.engine.as_ref().unwrap().is_poisoned());
        assert!(wait_for_state(pid, Some('Z')));

        backend.recovery_not_before = Some(Instant::now() + Duration::from_secs(60));
        backend.recover_poisoned();
        assert!(backend.engine.is_none());
        assert!(backend.worker_lost);
        assert!(backend.slot.wait_vacant(Duration::from_secs(5)));
        assert!(wait_for_state(pid, None));
    }

    #[test]
    fn destroy_lets_a_healthy_worker_finish_shutdown() {
        let marker = TempFile::new("shutdown-marker");
        let (mut backend, _script) =
            scripted_backend("graceful-shutdown", &[marker.0.to_str().unwrap()]);
        let pid = worker_pid(&backend);
        let started = Instant::now();
        backend.destroy();
        assert!(started.elapsed() < Duration::from_millis(100));
        assert!(
            backend
                .slot
                .wait_vacant(ENGINE_SHUTDOWN_GRACE + Duration::from_secs(1))
        );
        assert!(marker.0.exists());
        assert_eq!(process_state(pid), None);
    }

    #[test]
    fn reloaded_backend_waits_for_its_predecessor_worker() {
        let (info, argv, _script) = scripted_argv("reload-successor", &[]);
        let mut old = ProcessBackend::with_sandbox(info.clone(), argv.clone(), scripted_sandbox());
        old.instantiate().unwrap();
        let old_pid = worker_pid(&old);
        let mut successor = ProcessBackend::with_sandbox(info, argv, scripted_sandbox());
        assert!(
            successor
                .slot
                .lease(Some(Duration::from_millis(20)))
                .is_err()
        );
        drop(old);
        successor.instantiate().unwrap();
        assert_eq!(process_state(old_pid), None);
    }

    #[test]
    fn worker_slot_admits_one_worker_at_a_time() {
        let slot = Arc::new(WorkerSlot::default());
        let first = slot.lease(Some(Duration::ZERO)).unwrap();
        assert!(slot.lease(Some(Duration::from_millis(20))).is_err());
        assert!(!slot.wait_vacant(Duration::from_millis(20)));

        let (tx, rx) = std::sync::mpsc::channel();
        let waiter = Arc::clone(&slot);
        let handle = std::thread::spawn(move || {
            let lease = waiter.lease(None).unwrap();
            tx.send(()).unwrap();
            drop(lease);
        });
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(first);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        handle.join().unwrap();
        assert!(slot.wait_vacant(Duration::from_secs(5)));
    }

    #[test]
    fn poison_check_never_waits_for_the_transport_lock() {
        let (backend, _script) = scripted_backend("poison-check", &[]);
        let engine = backend.engine.as_ref().unwrap().clone();
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder = {
            let engine = engine.clone();
            std::thread::spawn(move || {
                let _guard = engine.shared.process.lock().unwrap();
                locked_tx.send(()).unwrap();
                let _ = release_rx.recv_timeout(Duration::from_secs(5));
            })
        };
        locked_rx.recv().unwrap();
        let started = Instant::now();
        assert!(!engine.is_poisoned());
        assert!(started.elapsed() < Duration::from_millis(100));
        release_tx.send(()).unwrap();
        holder.join().unwrap();
        drop(engine);
        drop(backend);
    }

    #[test]
    fn schema_probe_launches_worker_and_cleans_up_registration() {
        let executable = std::env::temp_dir().join(format!(
            "typio-runtime-schema-probe-{}-{}.py",
            std::process::id(),
            std::thread::current().name().unwrap_or("worker")
        ));
        let hello = EngineHello {
            engine: "probe_worker".into(),
            kind: EngineKind::Keyboard,
            schema: vec![SchemaField {
                key: "engines.probe_worker.enabled".into(),
                default: SchemaDefault::Boolean(true),
                label: Some("Enabled".into()),
                section: Some("probe_worker".into()),
                minimum: 0,
                maximum: 0,
                step: 0,
                options: Vec::new(),
                runtime_property: None,
            }],
        };
        let payload = hello.encode();
        let script = format!(
            "#!/usr/bin/env python3\nimport os, struct\npayload = bytes({payload:?})\nheader = struct.pack('!IHHIIQI', 0x54594550, 2, 0, 1, 0, 0, len(payload))\nos.write(int(os.environ.get('TYPIO_ENGINE_FD', '3')), header + payload)\n"
        );
        fs::write(&executable, script).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let mut backend = ProcessBackend::new(
            EngineInfo::new("probe_worker", EngineType::Keyboard),
            vec![executable.to_string_lossy().into_owned()],
        );
        backend.probe_schema().unwrap();

        let key = "engines.probe_worker.enabled";
        assert!(crate::config_schema::find(key).is_some());
        drop(backend);
        assert!(crate::config_schema::find(key).is_none());
        let _ = fs::remove_file(executable);
    }

    #[test]
    fn request_timeouts_match_operation_cost() {
        let key = Request::ProcessKey(WireKeyEvent {
            context_id: 1,
            state: WireKeyState::Press,
            keycode: 0,
            keysym: 0,
            modifiers: 0,
            unicode: 0,
            time: 0,
            is_repeat: false,
            base_keysym: 0,
        });
        assert_eq!(request_timeout_for(&key), ENGINE_KEY_TIMEOUT);
        assert_eq!(
            request_timeout_for(&Request::Availability),
            ENGINE_REQUEST_TIMEOUT
        );
        assert_eq!(
            request_timeout_for(&Request::Cancel(1)),
            ENGINE_REQUEST_TIMEOUT
        );
        assert_eq!(
            request_timeout_for(&Request::Initialize),
            ENGINE_INIT_TIMEOUT
        );
        assert_eq!(
            request_timeout_for(&Request::ReloadConfig),
            ENGINE_RELOAD_TIMEOUT
        );
        assert_eq!(
            request_timeout_for(&Request::InvokeCommand("diagnose".into())),
            ENGINE_COMMAND_TIMEOUT
        );
        assert_eq!(
            request_timeout_for(&Request::ProcessAudio(vec![0])),
            ENGINE_VOICE_TIMEOUT
        );
        assert_eq!(
            request_timeout_for(&Request::FocusIn(1)),
            ENGINE_DEFAULT_TIMEOUT
        );
    }

    #[test]
    fn engine_hello_parses_typed_schema() {
        let info = EngineInfo::new("demo", EngineType::Keyboard);
        let hello = EngineHello {
            engine: "demo".into(),
            kind: EngineKind::Keyboard,
            schema: vec![SchemaField {
                key: "engines.demo.mode".into(),
                default: SchemaDefault::String("alpha".into()),
                label: Some("Mode".into()),
                section: Some("demo".into()),
                minimum: 0,
                maximum: 0,
                step: 0,
                options: vec!["alpha".into(), "beta".into()],
                runtime_property: None,
            }],
        };
        validate_engine_hello(&info, &hello).unwrap();
        let schema: Vec<_> = hello.schema.iter().map(schema_field_from_wire).collect();
        assert_eq!(schema.len(), 1);
        assert_eq!(schema[0].key, "engines.demo.mode");
        assert_eq!(schema[0].default, ConfigDefault::String("alpha".into()));
        assert_eq!(schema[0].options, ["alpha", "beta"]);
    }
}
