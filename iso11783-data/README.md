# `iso11783-data`

`#![no_std]` ISO 11783 / J1939 / NMEA2000 constant lookup tables and canonical SI signal decoding.

## Features

- `pgn` *(default)* — ISO 11783 / J1939 PGN string lookup (`strings::pgn`, `constants::pgn`)
- `isobus_params` *(default)* — AEF functionality parameter lookups
- `task_controller_ddi` *(default)* — ISO 11783-10 DDI metadata and physical scaling
- `name` *(default)* — J1939 NAME manufacturer/industry-group/function lookups
- `decode` — Unified YAML-generated `no_std` PGN/SPN & CANoT DDI decoder outputting canonical SI `SignalValue`s linked to `units::CategoryId`
- `serde` — Enables `serde` derives on `SignalId`, `SignalValue`, and forwarded `units` types

## Regenerating Signal Tables & Running Checks

```sh
# Regenerate src/decode/generated.rs from data/pgns/*.yaml, data/ddis/*.yaml, data/overlays/*.yaml
cargo run -p generator --bin generator -- generate-signals
cargo run -p generator --bin generator -- generate-signals --check

# Optional: import NMEA2000 PGNs from CANboat JSON
cargo run -p generator --bin generator -- import-canboat path/to/canboat.json data/pgns/imported.yaml --pgns 127488,127489

# Run tests & no_std checks
cargo test
cargo test --features decode,serde
cargo check --target thumbv7m-none-eabi --features decode,serde
source ~/export-esp.sh && cargo +esp check -Z build-std=core --target xtensa-esp32s3-none-elf --features decode,serde
```
