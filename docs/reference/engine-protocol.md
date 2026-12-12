# Engine Protocol Reference

## Identity

| Item | Value |
|------|-------|
| Name | Typio Engine Protocol |
| Manifest value | `typio-engine-protocol` |
| Version | `2.0` |
| Magic | `TYEP` |
| Rust contract | [`typio-engine-protocol`](../../crates/typio-engine-protocol/README.md) |
| Runtime backend | `typio_runtime::core::engine::backend::ProcessBackend` |

## Transport

| Item | Value |
|------|-------|
| Process model | Host starts one engine executable on demand |
| Protocol fd | `3` |
| Environment | `TYPIO_ENGINE_PROTOCOL=2.0`, `TYPIO_ENGINE_FD=3` |
| Standard input | Closed to engine protocol traffic |
| Standard output | Logs only |
| Standard error | Logs only |
| Host registration | `EngineRegistry::register` with `ProcessBackend` |

## Frame Header

| Offset | Size | Type | Value |
|--------|------|------|-------|
| 0 | 4 | `u32` | `TYEP` magic, network byte order |
| 4 | 2 | `u16` | Major version |
| 6 | 2 | `u16` | Minor version |
| 8 | 4 | `u32` | Message type |
| 12 | 4 | `u32` | Flags, reserved |
| 16 | 8 | `u64` | Request id |
| 24 | 4 | `u32` | Payload length |

## Message Types

| Value | Name | Direction |
|-------|------|-----------|
| 1 | `EngineHello` | Engine to host |
| 2 | `HostHello` | Host to engine |
| 3 | `Request` | Host to engine |
| 4 | `Response` | Engine to host |
| 5 | `Event` | Engine to host |
| 6 | `Error` | Either direction |

## Limits

| Item | Value |
|------|-------|
| Maximum payload | 32 MiB |
| Major version mismatch | Transport error |
| Response request id | Must echo request id |

## Binary Payloads

| Type | Encoding |
|---|---|
| Integers | Big-endian, including frame header fields |
| Boolean | One byte, 0 or 1 |
| String | `u32` byte length followed by UTF-8 |
| Optional string | Presence byte, then string when present |
| List | `u32` element count followed by the elements |
| Audio | `u32` byte length followed by raw little-endian mono `f32` samples at 16 kHz |

## Handshake

| Field | Wire order |
|---|---|
| Both hellos | Major and minor versions as two `u16` values, engine name string, kind byte (0 keyboard, 1 voice) |
| Remaining `EngineHello` fields | List of schema fields |
| Schema field | Key, typed default, optional label and section, minimum/maximum/step as three `i32` values, string options list, optional runtime property |
| Schema key | Must begin with `engines.<engine-name>.` |
| Typed default | Tag byte then value (0 string, 1 signed `i32`, 2 boolean, 3 finite `f64`) |
| Remaining `HostHello` fields | Config, data, and state directories as three strings |
| Request ID | Zero for both hellos, nonzero for requests |
| Discovery | The host may close after validating `EngineHello` |
| Activation | The worker waits for `HostHello` before loading models or opening sessions |
| Persistent files | `<data-dir>/<engine-name>/` |

## Requests

| Tag byte | Request | Arguments in wire order |
|---|---|---|
| 1 | Initialize | None |
| 2 | Shutdown | None, host waits for process exit |
| 3 | Deactivate | None |
| 4, 5, 6 | FocusIn, FocusOut, Reset | Context ID (`u64`) |
| 7 | ReloadConfig | None |
| 8 | ProcessKey | Context ID, state byte (0 press, 1 release), keycode, keysym, modifiers and Unicode as `u32`, time as `u64`, repeat boolean, base keysym as `u32` |
| 9 | Availability | None |
| 10 | ProcessAudio | Audio |
| 11 | ListModes | None |
| 12 | GetActiveMode | Context ID |
| 13 | SetActiveMode | Context ID, optional mode ID |
| 14 | CommitCandidate | Context ID, signed `i32` index |
| 15 | ListCommands | None |
| 16 | InvokeCommand | Command ID string |
| 17 | Cancel | Target request ID (`u64`) |

## Response Records

| Tag byte | Record in the ordered reply list | Value |
|---|---|---|
| 1 | Ok | None |
| 2 | Error | Message string |
| 3 | KeyResult | Byte (0 NotHandled, 1 Handled, 2 PassThrough) |
| 4 | Availability | Byte (0 Uninitialized, 1 Preparing, 2 Ready, 3 Failed) |
| 5 | Text | Transcript string |
| 6, 8 | Mode, ActiveMode | Mode metadata |
| 7 | Command | ID and label strings |
| 9 | Composition | Paging, selection, segments and candidates |
| 10 | Commit | Text string |
| 11 | Clear | None |

- [Message codec and exact nested field order](../../crates/typio-engine-protocol/src/message.rs)
- [Discovery, sandbox policy and request deadlines](engine-discovery.md)
