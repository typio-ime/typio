---
id: ADR-0070
title: "Composition Ownership at Field Handoff"
status: draft
date: 2026-12-31
superseded_by: null
scope: session
negative_knowledge: true
---

# ADR-0070: Composition Ownership at Field Handoff

- **Status**: Draft
- **Date**: 2026-12-31
- **Scope**: Input session, platform transport and daemon
- **Deciders**: Typio maintainers

## Context

A user types `ni` in one editor, moves to another editor and types `hao`.
With Rime the second editor could receive 你好 instead of 好. The compositor
delivered `deactivate → done → activate → done` before the controller ran.
Both the previous and final focus levels were active. The single change
bit from [ADR-0052](0052-ordered-keyboard-ownership.md) could not distinguish
this handoff from a repeated activation in one live session.

## Decision

Amend decision 1 of ADR-0052 and
[INV-SESSION-10](../architecture/input-session.md). Keep one unconsumed
focus boundary, represented by `FocusBoundary` in the host facts.

- An activation or deactivation records `Observed` if the boundary is empty.
- A completed active-to-inactive batch promotes `Observed` to `SessionEnded`.
  A previously observed loss stays consumed. Later batches cannot downgrade
  the recorded session end.
- The controller consumes the boundary together with the current active level.
  Only the level and resource availability determine the wanted grab.

## Rationale

A grab and keymap can span multiple editors. Composition belongs to one
protocol session. Representing the boundary as one enum makes a completed
session end and a simple reactivation mutually exclusive. No extra event
queue or timer is needed. The host crates must rebuild together. The engine
wire protocol, control interface and Wayland requests retain their formats.

## Invariants & Behavioral Boundaries

For a ready grab retained across two active observations:

| Boundary | Effects |
| --- | --- |
| None | Leave focus and composition unchanged |
| Observed | Preserve composition, fence gestures and refresh the panel anchor |
| SessionEnded | Discard composition, focus out, then focus in. Send no old-field text cleanup to the new field |

Ordinary deactivation still pauses the grab. Engine loss, suspension and
disconnect still force teardown. A compositor that repeats activation without
a completed deactivation provides no reliable evidence of an editor change.

## Rejected Alternatives & Negative Knowledge

- Final active level alone loses completed session changes during one dispatch.
- Two independent booleans permit an impossible session end without a boundary.
- Resetting on every activation disrupts composition during a legitimate
  same-session caret update.
- Adding a delay in applications makes correctness depend on dispatch timing.
  Rebuilding the grab also forces a new keymap handoff.

## Validation

Platform tests distinguish one batch from two, retain a completed session end
across text-only batches and reject replay after observation. Controller and
effect-order tests check grab retention, discard before re-entry, the absence
of old-field cleanup commits and teardown precedence. An end-to-end check
must switch directly between editors during composition and verify the
second editor receives only its own text.
