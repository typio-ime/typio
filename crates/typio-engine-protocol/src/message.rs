use crate::codec::{Decoder, Encoder};
use crate::{PROTOCOL_MAJOR, PROTOCOL_MINOR, ProtocolError, Result};

/// Engine category carried by the handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineKind {
    /// Keyboard input engine.
    Keyboard = 0,
    /// Voice transcription engine.
    Voice = 1,
}

impl EngineKind {
    /// Canonical human-readable spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Voice => "voice",
        }
    }

    fn from_tag(tag: u8) -> Result<Self> {
        match tag {
            0 => Ok(Self::Keyboard),
            1 => Ok(Self::Voice),
            other => Err(ProtocolError::invalid(format!(
                "unknown engine kind tag 0x{other:02x}"
            ))),
        }
    }
}

/// Configuration field type published during the handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SchemaType {
    /// UTF-8 string.
    String = 0,
    /// Signed 32-bit integer.
    Integer = 1,
    /// Boolean.
    Boolean = 2,
    /// Finite 64-bit float.
    Float = 3,
}

/// Typed configuration default.
#[derive(Debug, Clone, PartialEq)]
pub enum SchemaDefault {
    /// String default.
    String(String),
    /// Integer default.
    Integer(i32),
    /// Boolean default.
    Boolean(bool),
    /// Float default.
    Float(f64),
}

impl SchemaDefault {
    /// Type implied by this value.
    pub const fn field_type(&self) -> SchemaType {
        match self {
            Self::String(_) => SchemaType::String,
            Self::Integer(_) => SchemaType::Integer,
            Self::Boolean(_) => SchemaType::Boolean,
            Self::Float(_) => SchemaType::Float,
        }
    }

    fn write_to(&self, enc: &mut Encoder) {
        enc.put_u8(self.field_type() as u8);
        match self {
            Self::String(value) => enc.put_str(value),
            Self::Integer(value) => enc.put_i32(*value),
            Self::Boolean(value) => enc.put_bool(*value),
            Self::Float(value) => enc.put_f64(*value),
        }
    }

    fn read_from(dec: &mut Decoder<'_>) -> Result<Self> {
        match dec.get_u8()? {
            0 => Ok(Self::String(dec.get_str()?)),
            1 => Ok(Self::Integer(dec.get_i32()?)),
            2 => Ok(Self::Boolean(dec.get_bool()?)),
            3 => {
                let value = dec.get_f64()?;
                if value.is_finite() {
                    Ok(Self::Float(value))
                } else {
                    Err(ProtocolError::invalid("non-finite float schema default"))
                }
            }
            other => Err(ProtocolError::invalid(format!(
                "unknown schema type tag 0x{other:02x}"
            ))),
        }
    }
}

/// One engine-owned configuration field.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaField {
    /// Fully-qualified `engines.<name>.*` key.
    pub key: String,
    /// Typed default value.
    pub default: SchemaDefault,
    /// Human-readable settings label.
    pub label: Option<String>,
    /// Settings section identifier.
    pub section: Option<String>,
    /// Integer UI minimum.
    pub minimum: i32,
    /// Integer UI maximum.
    pub maximum: i32,
    /// Integer UI step.
    pub step: i32,
    /// Enumerated string choices.
    pub options: Vec<String>,
    /// Optional runtime-property identifier.
    pub runtime_property: Option<String>,
}

impl SchemaField {
    fn write_to(&self, enc: &mut Encoder) {
        enc.put_str(&self.key);
        self.default.write_to(enc);
        enc.put_opt_str(self.label.as_deref());
        enc.put_opt_str(self.section.as_deref());
        enc.put_i32(self.minimum);
        enc.put_i32(self.maximum);
        enc.put_i32(self.step);
        enc.put_len(self.options.len());
        for option in &self.options {
            enc.put_str(option);
        }
        enc.put_opt_str(self.runtime_property.as_deref());
    }

    fn read_from(dec: &mut Decoder<'_>) -> Result<Self> {
        let key = dec.get_str()?;
        if key.is_empty() {
            return Err(ProtocolError::invalid("schema key is empty"));
        }
        let default = SchemaDefault::read_from(dec)?;
        let label = dec.get_opt_str()?;
        let section = dec.get_opt_str()?;
        let minimum = dec.get_i32()?;
        let maximum = dec.get_i32()?;
        let step = dec.get_i32()?;
        let option_count = dec.get_len()?;
        let mut options = Vec::with_capacity(option_count.min(1024));
        for _ in 0..option_count {
            options.push(dec.get_str()?);
        }
        let runtime_property = dec.get_opt_str()?;
        Ok(Self {
            key,
            default,
            label,
            section,
            minimum,
            maximum,
            step,
            options,
            runtime_property,
        })
    }
}

/// Metadata sent by an engine before heavy initialization.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineHello {
    /// Manifest engine identifier.
    pub engine: String,
    /// Engine category.
    pub kind: EngineKind,
    /// Engine-owned configuration schema.
    pub schema: Vec<SchemaField>,
}

impl EngineHello {
    /// Encode the current Protocol v2 handshake payload.
    pub fn encode(&self) -> Vec<u8> {
        let mut enc = Encoder::new();
        enc.put_u16(PROTOCOL_MAJOR);
        enc.put_u16(PROTOCOL_MINOR);
        enc.put_str(&self.engine);
        enc.put_u8(self.kind as u8);
        enc.put_len(self.schema.len());
        for field in &self.schema {
            field.write_to(&mut enc);
        }
        enc.into_vec()
    }

    /// Decode and validate an engine handshake payload.
    pub fn decode(payload: &[u8]) -> Result<Self> {
        let mut dec = Decoder::new(payload);
        let major = dec.get_u16()?;
        let _minor = dec.get_u16()?;
        if major != PROTOCOL_MAJOR {
            return Err(ProtocolError::invalid(format!(
                "engine hello incompatible protocol major {major} (expected {PROTOCOL_MAJOR})"
            )));
        }
        let engine = dec.get_str()?;
        if engine.is_empty() {
            return Err(ProtocolError::invalid("hello is missing engine id"));
        }
        let kind = EngineKind::from_tag(dec.get_u8()?)?;
        let schema_count = dec.get_len()?;
        let mut schema = Vec::with_capacity(schema_count.min(1024));
        for _ in 0..schema_count {
            schema.push(SchemaField::read_from(&mut dec)?);
        }
        dec.finish()?;
        Ok(Self {
            engine,
            kind,
            schema,
        })
    }
}

/// Host handshake acknowledgement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostHello {
    /// Expected manifest engine identifier.
    pub engine: String,
    /// Expected engine category.
    pub kind: EngineKind,
    /// Directory containing the host-owned `core.toml`.
    pub config_dir: String,
    /// Root directory for persistent engine data.
    pub data_dir: String,
    /// Root directory for runtime state.
    pub state_dir: String,
}

impl HostHello {
    /// Encode the current Protocol v2 host handshake payload.
    pub fn encode(&self) -> Vec<u8> {
        let mut enc = Encoder::new();
        enc.put_u16(PROTOCOL_MAJOR);
        enc.put_u16(PROTOCOL_MINOR);
        enc.put_str(&self.engine);
        enc.put_u8(self.kind as u8);
        enc.put_str(&self.config_dir);
        enc.put_str(&self.data_dir);
        enc.put_str(&self.state_dir);
        enc.into_vec()
    }

    /// Decode and validate a host handshake payload.
    pub fn decode(payload: &[u8]) -> Result<Self> {
        let mut dec = Decoder::new(payload);
        let major = dec.get_u16()?;
        let _minor = dec.get_u16()?;
        if major != PROTOCOL_MAJOR {
            return Err(ProtocolError::invalid(format!(
                "host hello incompatible protocol major {major} (expected {PROTOCOL_MAJOR})"
            )));
        }
        let engine = dec.get_str()?;
        if engine.is_empty() {
            return Err(ProtocolError::invalid("host hello is missing engine id"));
        }
        let kind = EngineKind::from_tag(dec.get_u8()?)?;
        let config_dir = dec.get_str()?;
        let data_dir = dec.get_str()?;
        let state_dir = dec.get_str()?;
        dec.finish()?;
        Ok(Self {
            engine,
            kind,
            config_dir,
            data_dir,
            state_dir,
        })
    }
}

/// Canonical Typio modifier bitmask flags carried in [`KeyEvent::modifiers`].
/// Matches `typio_host_types::modifiers::Modifiers`.
pub const MOD_SHIFT: u32 = 1 << 0;
/// Caps Lock modifier bit.
pub const MOD_CAPSLOCK: u32 = 1 << 1;
/// Control modifier bit.
pub const MOD_CTRL: u32 = 1 << 2;
/// Alt / Mod1 modifier bit.
pub const MOD_ALT: u32 = 1 << 3;
/// Super / Meta / Mod4 modifier bit.
pub const MOD_SUPER: u32 = 1 << 4;
/// Num Lock modifier bit.
pub const MOD_NUMLOCK: u32 = 1 << 5;

/// Key state on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyState {
    /// Key press.
    Press = 0,
    /// Key release.
    Release = 1,
}

impl KeyState {
    fn from_tag(tag: u8) -> Result<Self> {
        match tag {
            0 => Ok(Self::Press),
            1 => Ok(Self::Release),
            other => Err(ProtocolError::invalid(format!(
                "invalid key state tag 0x{other:02x}"
            ))),
        }
    }
}

/// Lossless key event sent to an engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    /// Engine-context identifier.
    pub context_id: u64,
    /// Press or release.
    pub state: KeyState,
    /// Raw hardware key code.
    pub keycode: u32,
    /// Resolved keysym.
    pub keysym: u32,
    /// Modifier mask.
    pub modifiers: u32,
    /// Resolved Unicode scalar or zero.
    pub unicode: u32,
    /// Event timestamp in milliseconds.
    pub time: u64,
    /// Repeat marker.
    pub is_repeat: bool,
    /// Unshifted keysym.
    pub base_keysym: u32,
}

/// Typed host request.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Initialize heavyweight engine state.
    Initialize,
    /// Shut down the engine process.
    Shutdown,
    /// Deactivate the engine.
    Deactivate,
    /// Focus a context.
    FocusIn(u64),
    /// Unfocus a context.
    FocusOut(u64),
    /// Reset a context.
    Reset(u64),
    /// Reload engine configuration.
    ReloadConfig,
    /// Process one key.
    ProcessKey(KeyEvent),
    /// Query availability.
    Availability,
    /// Process raw little-endian `f32` PCM audio samples (zero-expansion binary).
    ProcessAudio(Vec<u8>),
    /// List keyboard modes.
    ListModes,
    /// Query the active mode for a context.
    GetActiveMode(u64),
    /// Set or cycle the active mode.
    SetActiveMode {
        /// Engine context.
        context_id: u64,
        /// `None` means cycle.
        mode_id: Option<String>,
    },
    /// Commit a candidate.
    CommitCandidate {
        /// Engine context.
        context_id: u64,
        /// Candidate index.
        index: i32,
    },
    /// List engine commands.
    ListCommands,
    /// Invoke an engine command.
    InvokeCommand(String),
    /// Request cancellation of an in-flight request by its frame `request_id`.
    Cancel(u64),
}

impl Request {
    /// Operation name used for timeout policy and diagnostics.
    pub const fn operation(&self) -> &'static str {
        match self {
            Self::Initialize => "init",
            Self::Shutdown => "shutdown",
            Self::Deactivate => "deactivate",
            Self::FocusIn(_) => "focus-in",
            Self::FocusOut(_) => "focus-out",
            Self::Reset(_) => "reset",
            Self::ReloadConfig => "reload-config",
            Self::ProcessKey(_) => "process-key",
            Self::Availability => "availability",
            Self::ProcessAudio(_) => "process-audio",
            Self::ListModes => "list-modes",
            Self::GetActiveMode(_) => "get-active-mode",
            Self::SetActiveMode { .. } => "set-active-mode",
            Self::CommitCandidate { .. } => "commit-candidate",
            Self::ListCommands => "list-commands",
            Self::InvokeCommand(_) => "invoke-command",
            Self::Cancel(_) => "cancel",
        }
    }

    /// Encode the request payload in Protocol v2 compact binary format.
    pub fn encode(&self) -> Vec<u8> {
        let mut enc = match self {
            Self::ProcessAudio(bytes) => Encoder::with_capacity(5 + bytes.len()),
            _ => Encoder::new(),
        };
        match self {
            Self::Initialize => enc.put_u8(1),
            Self::Shutdown => enc.put_u8(2),
            Self::Deactivate => enc.put_u8(3),
            Self::FocusIn(id) => {
                enc.put_u8(4);
                enc.put_u64(*id);
            }
            Self::FocusOut(id) => {
                enc.put_u8(5);
                enc.put_u64(*id);
            }
            Self::Reset(id) => {
                enc.put_u8(6);
                enc.put_u64(*id);
            }
            Self::ReloadConfig => enc.put_u8(7),
            Self::ProcessKey(event) => {
                enc.put_u8(8);
                enc.put_u64(event.context_id);
                enc.put_u8(event.state as u8);
                enc.put_u32(event.keycode);
                enc.put_u32(event.keysym);
                enc.put_u32(event.modifiers);
                enc.put_u32(event.unicode);
                enc.put_u64(event.time);
                enc.put_bool(event.is_repeat);
                enc.put_u32(event.base_keysym);
            }
            Self::Availability => enc.put_u8(9),
            Self::ProcessAudio(bytes) => {
                enc.put_u8(10);
                enc.put_bytes(bytes);
            }
            Self::ListModes => enc.put_u8(11),
            Self::GetActiveMode(id) => {
                enc.put_u8(12);
                enc.put_u64(*id);
            }
            Self::SetActiveMode {
                context_id,
                mode_id,
            } => {
                enc.put_u8(13);
                enc.put_u64(*context_id);
                enc.put_opt_str(mode_id.as_deref());
            }
            Self::CommitCandidate { context_id, index } => {
                enc.put_u8(14);
                enc.put_u64(*context_id);
                enc.put_i32(*index);
            }
            Self::ListCommands => enc.put_u8(15),
            Self::InvokeCommand(id) => {
                enc.put_u8(16);
                enc.put_str(id);
            }
            Self::Cancel(target_id) => {
                enc.put_u8(17);
                enc.put_u64(*target_id);
            }
        }
        enc.into_vec()
    }

    /// Decode and validate a Protocol v2 binary request payload.
    pub fn decode(payload: &[u8]) -> Result<Self> {
        let mut dec = Decoder::new(payload);
        let request = match dec.get_u8()? {
            1 => Self::Initialize,
            2 => Self::Shutdown,
            3 => Self::Deactivate,
            4 => Self::FocusIn(dec.get_u64()?),
            5 => Self::FocusOut(dec.get_u64()?),
            6 => Self::Reset(dec.get_u64()?),
            7 => Self::ReloadConfig,
            8 => Self::ProcessKey(KeyEvent {
                context_id: dec.get_u64()?,
                state: KeyState::from_tag(dec.get_u8()?)?,
                keycode: dec.get_u32()?,
                keysym: dec.get_u32()?,
                modifiers: dec.get_u32()?,
                unicode: dec.get_u32()?,
                time: dec.get_u64()?,
                is_repeat: dec.get_bool()?,
                base_keysym: dec.get_u32()?,
            }),
            9 => Self::Availability,
            10 => Self::ProcessAudio(dec.get_bytes()?),
            11 => Self::ListModes,
            12 => Self::GetActiveMode(dec.get_u64()?),
            13 => Self::SetActiveMode {
                context_id: dec.get_u64()?,
                mode_id: dec.get_opt_str()?,
            },
            14 => Self::CommitCandidate {
                context_id: dec.get_u64()?,
                index: dec.get_i32()?,
            },
            15 => Self::ListCommands,
            16 => Self::InvokeCommand(dec.get_str()?),
            17 => Self::Cancel(dec.get_u64()?),
            other => {
                return Err(ProtocolError::invalid(format!(
                    "unknown request opcode 0x{other:02x}"
                )));
            }
        };
        dec.finish()?;
        Ok(request)
    }
}

/// Unsolicited or streaming engine event carried in `MessageType::Event` frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    /// Streaming partial transcript or candidate update associated with a request.
    PartialText {
        /// Request identifier being updated.
        request_id: u64,
        /// Partial UTF-8 text.
        text: String,
    },
    /// Engine availability changed asynchronously.
    AvailabilityChanged(Availability),
    /// Human-readable diagnostic or status update.
    Status(String),
}

impl EngineEvent {
    /// Encode an engine event payload.
    pub fn encode(&self) -> Vec<u8> {
        let mut enc = Encoder::new();
        match self {
            Self::PartialText { request_id, text } => {
                enc.put_u8(1);
                enc.put_u64(*request_id);
                enc.put_str(text);
            }
            Self::AvailabilityChanged(state) => {
                enc.put_u8(2);
                enc.put_u8(*state as u8);
            }
            Self::Status(message) => {
                enc.put_u8(3);
                enc.put_str(message);
            }
        }
        enc.into_vec()
    }

    /// Decode an engine event payload.
    pub fn decode(payload: &[u8]) -> Result<Self> {
        let mut dec = Decoder::new(payload);
        let event = match dec.get_u8()? {
            1 => Self::PartialText {
                request_id: dec.get_u64()?,
                text: dec.get_str()?,
            },
            2 => Self::AvailabilityChanged(Availability::from_tag(dec.get_u8()?)?),
            3 => Self::Status(dec.get_str()?),
            other => {
                return Err(ProtocolError::invalid(format!(
                    "unknown engine event tag 0x{other:02x}"
                )));
            }
        };
        dec.finish()?;
        Ok(event)
    }
}

/// Engine availability state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Availability {
    /// Created but not initialized.
    Uninitialized = 0,
    /// Performing bounded warm-up.
    Preparing = 1,
    /// Ready for input.
    Ready = 2,
    /// Initialization or runtime failure.
    Failed = 3,
}

impl Availability {
    fn from_tag(tag: u8) -> Result<Self> {
        match tag {
            0 => Ok(Self::Uninitialized),
            1 => Ok(Self::Preparing),
            2 => Ok(Self::Ready),
            3 => Ok(Self::Failed),
            other => Err(ProtocolError::invalid(format!(
                "unknown availability tag 0x{other:02x}"
            ))),
        }
    }
}

/// Key-processing result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyResult {
    /// Engine ignored the key.
    NotHandled = 0,
    /// Engine consumed the key.
    Handled = 1,
    /// Engine kept composition while the key passes through.
    PassThrough = 2,
}

impl KeyResult {
    fn from_tag(tag: u8) -> Result<Self> {
        match tag {
            0 => Ok(Self::NotHandled),
            1 => Ok(Self::Handled),
            2 => Ok(Self::PassThrough),
            other => Err(ProtocolError::invalid(format!(
                "unknown key result tag 0x{other:02x}"
            ))),
        }
    }
}

/// On-focus mode salience.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ModeSalience {
    /// Do not auto-reveal.
    #[default]
    Quiet = 0,
    /// Reveal because the mode changes typing semantics materially.
    Notable = 1,
}

impl ModeSalience {
    fn from_tag(tag: u8) -> Result<Self> {
        match tag {
            0 => Ok(Self::Quiet),
            1 => Ok(Self::Notable),
            other => Err(ProtocolError::invalid(format!(
                "unknown mode salience tag 0x{other:02x}"
            ))),
        }
    }
}

/// Engine mode metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    /// Stable identifier.
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Short status label.
    pub display_label: Option<String>,
    /// Icon name.
    pub icon: Option<String>,
    /// Engine profile identifier.
    pub profile_id: Option<String>,
    /// Engine profile label.
    pub profile_label: Option<String>,
    /// Detailed description.
    pub description: Option<String>,
    /// Whether the mode is active.
    pub is_active: bool,
    /// On-focus salience.
    pub salience: ModeSalience,
}

impl Mode {
    fn write_to(&self, enc: &mut Encoder) {
        enc.put_str(&self.id);
        enc.put_str(&self.label);
        enc.put_opt_str(self.display_label.as_deref());
        enc.put_opt_str(self.icon.as_deref());
        enc.put_opt_str(self.profile_id.as_deref());
        enc.put_opt_str(self.profile_label.as_deref());
        enc.put_opt_str(self.description.as_deref());
        enc.put_bool(self.is_active);
        enc.put_u8(self.salience as u8);
    }

    fn read_from(dec: &mut Decoder<'_>) -> Result<Self> {
        Ok(Self {
            id: dec.get_str()?,
            label: dec.get_str()?,
            display_label: dec.get_opt_str()?,
            icon: dec.get_opt_str()?,
            profile_id: dec.get_opt_str()?,
            profile_label: dec.get_opt_str()?,
            description: dec.get_opt_str()?,
            is_active: dec.get_bool()?,
            salience: ModeSalience::from_tag(dec.get_u8()?)?,
        })
    }
}

/// Engine command metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Stable command identifier.
    pub id: String,
    /// Human-readable label.
    pub label: String,
}

/// Preedit segment formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum PreeditFormat {
    /// No decoration.
    #[default]
    None = 0,
    /// Underline decoration.
    Underline = 1,
    /// Selected/highlighted decoration.
    Highlight = 2,
}

impl PreeditFormat {
    fn from_tag(tag: u8) -> Result<Self> {
        match tag {
            0 => Ok(Self::None),
            1 => Ok(Self::Underline),
            2 => Ok(Self::Highlight),
            other => Err(ProtocolError::invalid(format!(
                "unknown preedit format tag 0x{other:02x}"
            ))),
        }
    }
}

/// Owned preedit segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreeditSegment {
    /// Segment text.
    pub text: String,
    /// Rendering hint.
    pub format: PreeditFormat,
}

/// Owned candidate entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Candidate text.
    pub text: String,
    /// Optional annotation.
    pub comment: Option<String>,
    /// Optional selection label.
    pub label: Option<String>,
}

/// Atomic preedit and candidate snapshot (100% lossless in Protocol v2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Composition {
    /// Preedit segments.
    pub segments: Vec<PreeditSegment>,
    /// UTF-8 cursor position.
    pub cursor_pos: i32,
    /// Candidate entries.
    pub candidates: Vec<Candidate>,
    /// Zero-based page number.
    pub page: i32,
    /// Candidate page size.
    pub page_size: i32,
    /// Total candidate count.
    pub total: i32,
    /// Selected candidate index.
    pub selected: i32,
    /// Previous-page availability.
    pub has_prev: bool,
    /// Next-page availability.
    pub has_next: bool,
    /// Host-managed selection flags.
    pub host_managed_selection: u32,
}

impl Composition {
    fn write_to(&self, enc: &mut Encoder) {
        enc.put_i32(self.cursor_pos);
        enc.put_i32(self.page);
        enc.put_i32(self.page_size);
        enc.put_i32(self.total);
        enc.put_i32(self.selected);
        enc.put_bool(self.has_prev);
        enc.put_bool(self.has_next);
        enc.put_u32(self.host_managed_selection);
        enc.put_len(self.segments.len());
        for segment in &self.segments {
            enc.put_str(&segment.text);
            enc.put_u8(segment.format as u8);
        }
        enc.put_len(self.candidates.len());
        for candidate in &self.candidates {
            enc.put_str(&candidate.text);
            enc.put_opt_str(candidate.comment.as_deref());
            enc.put_opt_str(candidate.label.as_deref());
        }
    }

    fn read_from(dec: &mut Decoder<'_>) -> Result<Self> {
        let cursor_pos = dec.get_i32()?;
        let page = dec.get_i32()?;
        let page_size = dec.get_i32()?;
        let total = dec.get_i32()?;
        let selected = dec.get_i32()?;
        let has_prev = dec.get_bool()?;
        let has_next = dec.get_bool()?;
        let host_managed_selection = dec.get_u32()?;

        let seg_count = dec.get_len()?;
        let mut segments = Vec::with_capacity(seg_count.min(1024));
        for _ in 0..seg_count {
            segments.push(PreeditSegment {
                text: dec.get_str()?,
                format: PreeditFormat::from_tag(dec.get_u8()?)?,
            });
        }

        let cand_count = dec.get_len()?;
        let mut candidates = Vec::with_capacity(cand_count.min(1024));
        for _ in 0..cand_count {
            candidates.push(Candidate {
                text: dec.get_str()?,
                comment: dec.get_opt_str()?,
                label: dec.get_opt_str()?,
            });
        }

        Ok(Self {
            segments,
            cursor_pos,
            candidates,
            page,
            page_size,
            total,
            selected,
            has_prev,
            has_next,
            host_managed_selection,
        })
    }
}

/// One response record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyRecord {
    /// Successful operation marker.
    Ok,
    /// Engine error code and optional detail.
    Error(String),
    /// Key-processing result.
    KeyResult(KeyResult),
    /// Availability state.
    Availability(Availability),
    /// UTF-8 text result.
    Text(String),
    /// Mode list entry.
    Mode(Mode),
    /// Command list entry.
    Command(Command),
    /// Current active mode.
    ActiveMode(Mode),
    /// Atomic composition update.
    Composition(Composition),
    /// Committed text.
    Commit(String),
    /// Clear the current composition.
    Clear,
}

impl ReplyRecord {
    fn write_to(&self, enc: &mut Encoder) {
        match self {
            Self::Ok => enc.put_u8(1),
            Self::Error(error) => {
                enc.put_u8(2);
                enc.put_str(error);
            }
            Self::KeyResult(result) => {
                enc.put_u8(3);
                enc.put_u8(*result as u8);
            }
            Self::Availability(state) => {
                enc.put_u8(4);
                enc.put_u8(*state as u8);
            }
            Self::Text(text) => {
                enc.put_u8(5);
                enc.put_str(text);
            }
            Self::Mode(mode) => {
                enc.put_u8(6);
                mode.write_to(enc);
            }
            Self::Command(command) => {
                enc.put_u8(7);
                enc.put_str(&command.id);
                enc.put_str(&command.label);
            }
            Self::ActiveMode(mode) => {
                enc.put_u8(8);
                mode.write_to(enc);
            }
            Self::Composition(composition) => {
                enc.put_u8(9);
                composition.write_to(enc);
            }
            Self::Commit(text) => {
                enc.put_u8(10);
                enc.put_str(text);
            }
            Self::Clear => enc.put_u8(11),
        }
    }

    fn read_from(dec: &mut Decoder<'_>) -> Result<Self> {
        match dec.get_u8()? {
            1 => Ok(Self::Ok),
            2 => Ok(Self::Error(dec.get_str()?)),
            3 => Ok(Self::KeyResult(KeyResult::from_tag(dec.get_u8()?)?)),
            4 => Ok(Self::Availability(Availability::from_tag(dec.get_u8()?)?)),
            5 => Ok(Self::Text(dec.get_str()?)),
            6 => Ok(Self::Mode(Mode::read_from(dec)?)),
            7 => {
                let id = dec.get_str()?;
                if id.is_empty() {
                    return Err(ProtocolError::invalid("empty command id"));
                }
                let label = dec.get_str()?;
                Ok(Self::Command(Command { id, label }))
            }
            8 => Ok(Self::ActiveMode(Mode::read_from(dec)?)),
            9 => Ok(Self::Composition(Composition::read_from(dec)?)),
            10 => Ok(Self::Commit(dec.get_str()?)),
            11 => Ok(Self::Clear),
            other => Err(ProtocolError::invalid(format!(
                "unknown reply record tag 0x{other:02x}"
            ))),
        }
    }
}

/// Typed response payload.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply {
    /// Ordered response records.
    pub records: Vec<ReplyRecord>,
}

impl Reply {
    /// Encode all response records in Protocol v2 compact binary format.
    pub fn encode(&self) -> Vec<u8> {
        let mut enc = Encoder::new();
        enc.put_len(self.records.len());
        for record in &self.records {
            record.write_to(&mut enc);
        }
        enc.into_vec()
    }

    /// Decode ordered response records.
    pub fn decode(payload: &[u8]) -> Result<Self> {
        let mut dec = Decoder::new(payload);
        let count = dec.get_len()?;
        let mut records = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            records.push(ReplyRecord::read_from(&mut dec)?);
        }
        dec.finish()?;
        Ok(Self { records })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_round_trip_preserves_schema_and_directories() {
        let engine = EngineHello {
            engine: "rime".to_string(),
            kind: EngineKind::Keyboard,
            schema: vec![SchemaField {
                key: "engines.rime.page_size".to_string(),
                default: SchemaDefault::Integer(5),
                label: Some("Page Size".to_string()),
                section: Some("General".to_string()),
                minimum: 1,
                maximum: 9,
                step: 1,
                options: vec!["5".to_string(), "7".to_string()],
                runtime_property: Some("page_size".to_string()),
            }],
        };
        assert_eq!(EngineHello::decode(&engine.encode()).unwrap(), engine);

        let host = HostHello {
            engine: "rime".to_string(),
            kind: EngineKind::Keyboard,
            config_dir: "/tmp/cfg dir".to_string(),
            data_dir: "/tmp/data".to_string(),
            state_dir: "/tmp/state".to_string(),
        };
        assert_eq!(HostHello::decode(&host.encode()).unwrap(), host);
    }

    #[test]
    fn request_reply_and_event_round_trip() {
        let raw_pcm = vec![0, 1, 0xfe, 0xff, 0x42, 0x00];
        let audio_encoded = Request::ProcessAudio(raw_pcm.clone()).encode();
        // Compact binary: 1 byte opcode + 4 bytes length + raw PCM bytes (zero hex expansion).
        assert_eq!(audio_encoded.len(), 5 + raw_pcm.len());

        let requests = [
            Request::Initialize,
            Request::FocusIn(42),
            Request::ProcessKey(KeyEvent {
                context_id: 7,
                state: KeyState::Press,
                keycode: 38,
                keysym: b'a' as u32,
                modifiers: 1,
                unicode: b'A' as u32,
                time: 99,
                is_repeat: true,
                base_keysym: b'a' as u32,
            }),
            Request::ProcessAudio(raw_pcm),
            Request::SetActiveMode {
                context_id: 7,
                mode_id: Some("native".to_string()),
            },
            Request::CommitCandidate {
                context_id: 7,
                index: 2,
            },
            Request::InvokeCommand("deploy".to_string()),
            Request::Cancel(99),
        ];
        for request in requests {
            assert_eq!(Request::decode(&request.encode()).unwrap(), request);
        }

        let reply = Reply {
            records: vec![
                ReplyRecord::KeyResult(KeyResult::Handled),
                ReplyRecord::Composition(Composition {
                    segments: vec![
                        PreeditSegment {
                            text: "ni".to_string(),
                            format: PreeditFormat::Highlight,
                        },
                        PreeditSegment {
                            text: "hao".to_string(),
                            format: PreeditFormat::Underline,
                        },
                    ],
                    cursor_pos: 5,
                    candidates: vec![Candidate {
                        text: "你好".to_string(),
                        comment: Some("ni hao".to_string()),
                        label: Some("1".to_string()),
                    }],
                    page: 0,
                    page_size: 5,
                    total: 1,
                    selected: 0,
                    has_prev: false,
                    has_next: false,
                    host_managed_selection: 0x0f,
                }),
                ReplyRecord::ActiveMode(Mode {
                    id: "native".to_string(),
                    label: "中文".to_string(),
                    display_label: Some("中".to_string()),
                    icon: Some("typio-rime".to_string()),
                    profile_id: Some("luna_pinyin".to_string()),
                    profile_label: Some("朙月拼音".to_string()),
                    description: None,
                    is_active: true,
                    salience: ModeSalience::Notable,
                }),
                ReplyRecord::Commit("你好".to_string()),
                ReplyRecord::Clear,
            ],
        };
        assert_eq!(Reply::decode(&reply.encode()).unwrap(), reply);

        let events = [
            EngineEvent::PartialText {
                request_id: 12,
                text: "正在识别".to_string(),
            },
            EngineEvent::AvailabilityChanged(Availability::Ready),
            EngineEvent::Status("model loaded".to_string()),
        ];
        for event in events {
            assert_eq!(EngineEvent::decode(&event.encode()).unwrap(), event);
        }
    }
}
