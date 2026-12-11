## Description

<!-- nuri accepts LLM-written pull requests. Say what the change does, how you tested it, and which
     agent or model wrote it. Never send nuri code to niri upstream: niri does not accept LLM-written
     contributions. -->

## Checklist

* [ ] `cargo build --release` has no warnings and `cargo test --all` passes.
* [ ] Changes to upstream files are small hooks; new code lives in its own `nuri` module (see CLAUDE.md).
* [ ] I tested it by hand (nested with `make nested`, a VM or real hardware) and said how above.
