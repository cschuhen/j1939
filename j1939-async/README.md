# `j1939-async`

`#![no_std]` J1939 / ISO 11783 / NMEA2000 protocol library with optional `embassy` async synchronization and `defmt` support.

## Features

- `embassy` — Enables `SharedStack` (`embassy_sync::mutex::Mutex`)
- `defmt` — Enables `defmt::Format` derives and debug logging (forwards `defmt` to `embassy-sync` if enabled)
- `js1` — Board-specific option

## Modules

- `can` — 29-bit J1939/NMEA2000 CAN ID encoding/decoding (`Id`, `MutableId`, `new_id`, supporting both `DP=0` and `DP=1`)
- `name` — ISO 11783-5 / J1939 Address Claiming (`Name`, `Manager`, `NameTable`)
- `pgn` — Common J1939, ISO 11783, and NMEA2000 PGN constants and 3-byte encode/decode helpers
- `process_data` — ISO 11783-10 Task Controller Process Data (`PGN 0x00CB00`)
- `transport` — Zero-allocation `no_std` NMEA2000 Fast-Packet (`FastPacketReassembler`, `encode_fast_packet`) and J1939 TP (`J1939TpReassembler`) reassemblers
- `stack` — Top-level `Stack` and async `SharedStack`

## Checks

```sh
cargo test
cargo check --target thumbv7em-none-eabi --features embassy,defmt
source ~/export-esp.sh && cargo +esp check -Z build-std=core --target xtensa-esp32s3-none-elf --features embassy
```
