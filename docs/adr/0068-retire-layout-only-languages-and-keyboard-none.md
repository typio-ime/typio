---
id: ADR-0068
title: "Retire Layout-Only Languages and `keyboard = \"none\"`"
status: accepted
date: 2026-12-15
superseded_by: null
scope: control
negative_knowledge: true
---

# ADR-0068: Retire Layout-Only Languages and `keyboard = "none"`

- **Status**: Accepted
- **Date**: 2026-12-15
- **Scope**: Control surface, engine registry, keyboard session lifecycle
- **Amends**: [ADR-0031](0031-language-first-switching-surface.md) (retires layout-only languages and `languages.<tag>.keyboard = "none"`)
- **Deciders**: Project maintainers

## Context

[ADR-0031](0031-language-first-switching-surface.md) (building on archived
libtypio ADR-0018) allowed a language to exist with no keyboard engine
("layout-only language") and introduced `languages.<tag>.keyboard = "none"` to
deactivate the keyboard slot for raw passthrough.

In the Wayland input-method session architecture, that model collides directly
with the no-engine lifecycle rule:

1. When `active_keyboard` is `None`, the focus controller derives
   `GrabWant::None` and tears down the keyboard grab so Typio does not intercept
   keys when no keyboard engine is active.
2. Activating a layout-only language or setting `keyboard = "none"` therefore
   destroys the keyboard grab, which also stops Typio from receiving the
   `Ctrl+Shift` switch chord — trapping the user out of switching back to an
   engine-backed language via keyboard.
3. Typio is a pure engine-hosted input framework:
   - With **zero** keyboard engines installed, Typio must remain completely
     passive (no keyboard grab; native compositor/application input behavior).
   - With **one** keyboard engine installed (e.g. `rime`), that engine is used
     and switching naturally has no second target (no special-case ban needed).
   - With **two or more** keyboard engines installed (e.g. `compose` + `rime`),
     `Ctrl+Shift` switches between them while standalone `Shift` is forwarded to
     the active engine to own its internal gestures (such as Rime's `ascii_mode`
     toggle).

## Decision

Formally retire layout-only languages and the `languages.<tag>.keyboard = "none"`
special value, as a clean break with no compatibility shim:

1. **Keyboard-engine backing is mandatory for language activation.**
   `EngineRegistry::activate_language` must resolve and activate a registered
   keyboard engine for the requested tag. If none resolves or keyboard
   activation fails, it returns an error (`EngineError::NotFound` or the
   activation error) without clearing the currently active keyboard or altering
   `active_language`.
2. **Remove `keyboard = "none"` semantics.**
   `EngineRegistry::resolve_language_engine` no longer treats `"none"` as a
   slot-emptying directive for `EngineType::Keyboard`. (The optional voice slot
   continues to accept `voice = "none"` to disable voice for a language.)
3. **Restrict language lists to keyboard-backed languages.**
   `EngineRegistry::known_languages` collects only concrete languages declared
   by registered keyboard engines. `TypioInstance::enabled_languages` filters
   configured `languages.enabled` entries to tags that resolve to a registered
   keyboard engine.
4. **Omit unmatched languages from the tray menu.**
   The tray menu builds language submenus only for languages with at least one
   matching keyboard engine and drops the flat layout-only radio leaf path.
5. **Preserve shortcut ownership boundaries.**
   `Ctrl+Shift` (`shortcuts.switch_language`) belongs to Typio for switching
   languages/engines; standalone `Shift` is passed through to the active engine.

## Rationale

- Eliminates the grab-teardown deadlock caused by switching into an empty
  keyboard slot.
- Keeps the framework's operational model uniform across 0, 1, and N keyboard
  engines without synthesizing fake built-in passthrough engines or adding
  single-engine special cases.
- Latin / English input participates as a real engine (e.g. `compose`), keeping
  the grab and switch cycle continuous when switching between `compose` and CJK
  engines such as `rime`.

## Invariants & Behavioral Boundaries

- Zero installed keyboard engines means no active keyboard engine and no
  Wayland keyboard grab; all key events take their native path.
- `activate_language` never transitions an active keyboard slot to `None`.
- Every language exposed in `known_languages`, `enabled_languages`, and the tray
  language section is backed by at least one registered keyboard engine.
- Standalone `Shift` is not claimed by Typio's default switch binding and is
  forwarded to the active engine.

## Rejected Alternatives & Negative Knowledge

- **Keep `keyboard = "none"` and hold the Wayland keyboard grab while forwarding
  every key through the virtual keyboard.** Rejected: grabbing the keyboard
  with no active engine reintroduces synthetic repeat, modifier ordering, and
  shortcut-forwarding risk purely to emulate native input that works best when
  Typio does not grab at all.
- **Keep `keyboard = "none"` with grab teardown and rely on tray/IPC to switch
  back.** Rejected: breaking keyboard-driven switching mid-session violates the
  core `Ctrl+Shift` switching loop and surprises users who expect reversible
  chords.
- **Synthesize a built-in dummy passthrough engine in `typio-runtime`.**
  Rejected: violates the engine-protocol-only boundary
  ([ADR-0046](0046-engine-protocol-only-runtime.md)) and reintroduces a fake
  in-process engine; real Latin input belongs to an external engine such as
  `compose`.
- **Add a special-case "disable switch shortcut" flag for single-engine
  setups.** Rejected: unnecessary special casing; when only one keyboard engine
  is registered, cycling naturally has no distinct target.

## Consequences

- **Positive**: Zero-engine installations stay completely non-intrusive;
  multi-engine switching (`compose` + `rime`, etc.) never drops the keyboard
  grab; registry and tray code lose layout-only branches.
- **Negative & Trade-offs**: Existing user configurations with
  `languages.<tag>.keyboard = "none"` or unbacked tags in `languages.enabled`
  no longer create empty-slot languages (unbacked tags are filtered out, and
  `"none"` falls back like any unregistered engine name). Users who want
  English/Latin alongside CJK install a Latin engine such as
  `typio-engine-compose`.
