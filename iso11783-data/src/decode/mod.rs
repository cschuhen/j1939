//! `#![no_std]` two-step PGN/SPN/DDI decoding into canonical SI [`SignalValue`]s,
//! linked to [`units`] semantic categories for presentation.

pub mod bitfield;
pub mod generated;
pub mod types;

pub use generated::{ddi_spec, pgn_spec, signal_descriptor, SignalId};
pub use types::{
    DdiSignalSpec, FieldEncoding, PgnFieldSpec, PgnSpec, SentinelRule, SignalDescriptor,
    SignalReading, SignalValue,
};

use bitfield::{decode_field_bits, extract_bits_le};

/// Maximum number of decoded signal readings emitted from a single PGN payload.
pub const MAX_READINGS_PER_PGN: usize = 16;

/// Decode a CAN / Fast-Packet / TP payload for `pgn` into canonical SI [`SignalReading`]s.
/// Returns `None` if `pgn` is not in the generated decoding catalog.
pub fn decode_pgn(pgn: u32, payload: &[u8]) -> Option<heapless::Vec<SignalReading, MAX_READINGS_PER_PGN>> {
    let spec = pgn_spec(pgn)?;

    let mut instance = 0u16;
    for f in spec.fields {
        if f.is_instance {
            if let Some(raw) = extract_bits_le(payload, f.start_bit, f.bit_len) {
                let val = decode_field_bits(
                    raw,
                    f.bit_len,
                    FieldEncoding::UnsignedInt,
                    f.sentinel,
                    1.0,
                    0.0,
                );
                if let SignalValue::U32(inst) = val {
                    instance = inst as u16;
                }
            }
            break;
        }
    }

    let mut readings = heapless::Vec::new();
    for f in spec.fields {
        let Some(sig_id) = f.signal else {
            continue;
        };
        let Some(raw) = extract_bits_le(payload, f.start_bit, f.bit_len) else {
            continue;
        };
        let value = decode_field_bits(
            raw,
            f.bit_len,
            f.encoding,
            f.sentinel,
            f.scale_to_si,
            f.offset_to_si,
        );
        let _ = readings.push(SignalReading {
            signal: sig_id,
            instance,
            value,
        });
    }

    Some(readings)
}

/// Decode a single ISO 11783-10 Process Data DDI reading into canonical SI.
pub fn decode_process_data_ddi(element: u16, ddi: u16, raw_value: i32) -> Option<SignalReading> {
    let spec = ddi_spec(ddi)?;
    let value = decode_field_bits(
        (raw_value as i64) as u64,
        32,
        FieldEncoding::Signed,
        spec.sentinel,
        spec.scale_to_si,
        spec.offset_to_si,
    );
    Some(SignalReading {
        signal: spec.signal,
        instance: element,
        value,
    })
}

/// Decode an 8-byte ISO 11783-10 Process Data (`PGN 0x00CB00`) Value (`cmd == 3`) payload.
pub fn decode_process_data(payload: &[u8]) -> Option<SignalReading> {
    if payload.len() < 8 {
        return None;
    }
    let cmd = payload[0] & 0x0F;
    if cmd != 3 {
        return None;
    }
    let element = ((payload[0] as u16) >> 4) | ((payload[1] as u16) << 4);
    let ddi = u16::from_le_bytes([payload[2], payload[3]]);
    let raw_value = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    decode_process_data_ddi(element, ddi, raw_value)
}

/// Format a canonical SI [`SignalReading`] using the active [`units::UnitProfile`].
/// Returns `None` if the signal has no physical unit category or holds a non-numeric value.
pub fn format_reading(
    reading: &SignalReading,
    profile: &units::UnitProfile,
) -> Option<units::FormattedMeasurement> {
    let desc = signal_descriptor(reading.signal);
    let category = desc.category?;
    match reading.value {
        SignalValue::F64(si_val) => profile.format_si(category, si_val),
        _ => None,
    }
}
