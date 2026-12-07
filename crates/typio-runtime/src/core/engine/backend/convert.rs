//! Pure conversions between Protocol v2 wire types and runtime domain types.

use super::super::{
    Candidate, Composition, EngineAvailability, EngineError, EngineInfo, EngineMode, EngineType,
    KeyProcessResult, KeySym, ModeSalience, PreeditFormat, PreeditSegment, Result,
};
use super::engine_protocol::{
    Availability as WireAvailability, Composition as WireComposition, EngineHello, EngineKind,
    KeyResult as WireKeyResult, Mode as WireMode, ModeSalience as WireModeSalience,
    PreeditFormat as WirePreeditFormat, SchemaDefault, SchemaField,
};
use crate::config_schema::{ConfigDefault, ConfigSchemaField};

pub(crate) fn key_result_from_wire(result: WireKeyResult) -> KeyProcessResult {
    match result {
        WireKeyResult::NotHandled => KeyProcessResult::NotHandled,
        WireKeyResult::Handled => KeyProcessResult::Handled,
        WireKeyResult::PassThrough => KeyProcessResult::PassThrough,
    }
}

pub(crate) fn availability_from_wire(state: WireAvailability) -> EngineAvailability {
    match state {
        WireAvailability::Uninitialized => EngineAvailability::Uninitialized,
        WireAvailability::Preparing => EngineAvailability::Preparing,
        WireAvailability::Ready => EngineAvailability::Ready,
        WireAvailability::Failed => EngineAvailability::Failed,
    }
}

pub(crate) fn wire_engine_kind(engine_type: EngineType) -> EngineKind {
    match engine_type {
        EngineType::Keyboard => EngineKind::Keyboard,
        EngineType::Voice => EngineKind::Voice,
    }
}

pub(crate) fn mode_from_wire(mode: WireMode) -> EngineMode {
    EngineMode {
        id: mode.id,
        label: mode.label,
        display_label: mode.display_label,
        icon: mode.icon,
        profile_id: mode.profile_id,
        profile_label: mode.profile_label,
        description: mode.description,
        is_active: mode.is_active,
        salience: match mode.salience {
            WireModeSalience::Quiet => ModeSalience::Quiet,
            WireModeSalience::Notable => ModeSalience::Notable,
        },
    }
}

pub(crate) fn protocol_error(error: typio_engine_protocol::ProtocolError) -> EngineError {
    EngineError::Transport(format!("engine-protocol invalid payload: {error}"))
}

pub(crate) fn schema_field_from_wire(field: &SchemaField) -> ConfigSchemaField {
    let default = match &field.default {
        SchemaDefault::String(value) => ConfigDefault::String(value.clone()),
        SchemaDefault::Integer(value) => ConfigDefault::Integer(*value),
        SchemaDefault::Boolean(value) => ConfigDefault::Boolean(*value),
        SchemaDefault::Float(value) => ConfigDefault::Float(*value),
    };
    ConfigSchemaField {
        key: field.key.clone(),
        default,
        label: field.label.clone(),
        section: field.section.clone(),
        minimum: field.minimum,
        maximum: field.maximum,
        step: field.step,
        options: field.options.clone(),
        runtime_property: field.runtime_property.clone(),
    }
}

pub(crate) fn validate_engine_hello(info: &EngineInfo, hello: &EngineHello) -> Result<()> {
    if hello.engine != info.name {
        return Err(EngineError::Transport(format!(
            "engine-protocol engine mismatch: manifest '{}' engine '{}'",
            info.name, hello.engine
        )));
    }
    let expected_kind = wire_engine_kind(info.engine_type);
    if hello.kind != expected_kind {
        return Err(EngineError::Transport(format!(
            "engine-protocol type mismatch: manifest '{}' engine '{}'",
            expected_kind.as_str(),
            hello.kind.as_str()
        )));
    }
    Ok(())
}

pub(crate) fn keysym_to_u32(sym: KeySym) -> u32 {
    match sym {
        KeySym::Ascii(c) => c as u32,
        KeySym::ShiftL => 0xffe1,
        KeySym::ShiftR => 0xffe2,
        KeySym::ControlL => 0xffe3,
        KeySym::ControlR => 0xffe4,
        KeySym::AltL => 0xffe9,
        KeySym::AltR => 0xffea,
        KeySym::MetaL => 0xffeb,
        KeySym::MetaR => 0xffec,
        KeySym::BackSpace => 0xff08,
        KeySym::Tab => 0xff09,
        KeySym::Return => 0xff0d,
        KeySym::Escape => 0xff1b,
        KeySym::Left => 0xff51,
        KeySym::Up => 0xff52,
        KeySym::Right => 0xff53,
        KeySym::Down => 0xff54,
        KeySym::Home => 0xff50,
        KeySym::End => 0xff57,
        KeySym::PageUp => 0xff55,
        KeySym::PageDown => 0xff56,
        KeySym::F(n) => 0xffbd + u32::from(n),
        KeySym::Raw(v) => v,
    }
}

pub(crate) fn composition_from_wire(wire: WireComposition) -> Composition {
    Composition {
        segments: wire
            .segments
            .into_iter()
            .map(|segment| PreeditSegment {
                text: segment.text,
                format: match segment.format {
                    WirePreeditFormat::None => PreeditFormat::None,
                    WirePreeditFormat::Underline => PreeditFormat::Underline,
                    WirePreeditFormat::Highlight => PreeditFormat::Highlight,
                },
            })
            .collect(),
        cursor_pos: wire.cursor_pos,
        candidates: wire
            .candidates
            .into_iter()
            .map(|candidate| Candidate {
                text: candidate.text,
                comment: candidate.comment,
                label: candidate.label,
            })
            .collect(),
        page: wire.page,
        page_size: wire.page_size,
        total: wire.total,
        selected: wire.selected,
        has_prev: wire.has_prev,
        has_next: wire.has_next,
        host_managed_selection: wire.host_managed_selection,
    }
}
