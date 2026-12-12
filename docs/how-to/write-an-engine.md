# How to Write an Engine

A Typio engine is a manifest-declared executable. The daemon starts it in an
isolated process and communicates over a private fd 3 channel. Engines are not
shared libraries and do not link the host runtime.

Use this order:

1. Read the [engine contract](../explanation/engine-contract.md) for ownership
   and lifecycle.
2. Read the [`typio-engine-protocol` contract](../../crates/typio-engine-protocol/README.md).
3. Copy the minimal
   [`hello_worker`](../../crates/typio-engine-protocol/examples/hello_worker.rs) shape
   and replace its operation handling with the engine implementation.
4. Add a `typio-engine-<name>.toml` manifest. The manifest `name` and `type`
   must match `EngineHello`; `protocol` must be `typio-engine-protocol`.
5. Keep schema keys below `engines.<name>.` and publish them in `EngineHello`
   before heavyweight initialization.
6. Decode `HostHello` and use its exact config, data, and state roots. Do not
   guess host command-line overrides from XDG variables.
7. Run `typio-engine-check <manifest>` in the engine's test and packaging workflow.

Executable and manifest names use lowercase ASCII kebab case. The runtime name
is the suffix after `typio-engine-`; for example, `typio-engine-rime` has
`name = "rime"`. Engine repositories release independently from Typio, but
must pin a compatible Engine Protocol version while the contract is
experimental.

Rust engines should consume `typio-engine-protocol` directly. C and C++
engines may implement the wire format or compile an engine-local source adapter
into the executable. A source adapter must not become an installed shared
library, pkg-config dependency, or daemon-loadable ABI.

## Test a voice engine with recorded speech

Put the model files directly in a dedicated directory. The checker copies
regular files into its temporary profile and skips symlinks and subdirectories.
Convert a speech sample to the same format the daemon sends.

```bash
ffmpeg -i speech.wav -ar 16000 -ac 1 -f f32le speech.f32
typio-engine-check ./typio-engine-sherpa.toml --model-dir ./model --audio-f32 speech.f32
```

A worker declaring `voice_input` must return nonempty text. Check the words
separately when testing recognition accuracy.
