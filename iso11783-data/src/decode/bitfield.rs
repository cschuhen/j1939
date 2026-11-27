use crate::decode::types::{FieldEncoding, SentinelRule, SignalValue};

/// Extract `bit_len` (`1..=64`) little-endian bits starting at `start_bit`.
/// Returns `None` if `data` is too short or `bit_len` is invalid.
pub fn extract_bits_le(data: &[u8], start_bit: u16, bit_len: u8) -> Option<u64> {
    if bit_len == 0 || bit_len > 64 {
        return None;
    }
    let start = start_bit as usize;
    let len = bit_len as usize;
    let end = start.checked_add(len)?;
    if end > data.len() * 8 {
        return None;
    }

    let mut acc = 0u64;
    for bit in 0..len {
        let abs_bit = start + bit;
        let byte = data[abs_bit / 8];
        let b = ((byte >> (abs_bit % 8)) & 1) as u64;
        acc |= b << bit;
    }
    Some(acc)
}

/// Sign-extend an `n`-bit two's complement value (`1..=64`) to `i64`.
#[inline]
pub fn sign_extend(raw: u64, bit_len: u8) -> i64 {
    if bit_len == 0 || bit_len >= 64 {
        return raw as i64;
    }
    let shift = 64 - bit_len as u32;
    ((raw << shift) as i64) >> shift
}

/// Decode a raw bit pattern into a [`SignalValue`] applying sentinel detection and raw→SI scaling.
pub fn decode_field_bits(
    raw: u64,
    bit_len: u8,
    encoding: FieldEncoding,
    sentinel: SentinelRule,
    scale_to_si: f64,
    offset_to_si: f64,
) -> SignalValue {
    match sentinel {
        SentinelRule::None => {}
        SentinelRule::J1939Unsigned => {
            let max_u = if bit_len >= 64 {
                u64::MAX
            } else {
                (1u64 << bit_len) - 1
            };
            if raw == max_u {
                return SignalValue::NotAvailable;
            }
            if bit_len >= 2 && raw == max_u - 1 {
                return SignalValue::Error;
            }
        }
        SentinelRule::J1939Signed => {
            if bit_len >= 4 {
                let max_pos = if bit_len >= 64 {
                    i64::MAX as u64
                } else {
                    (1u64 << (bit_len - 1)) - 1
                };
                if raw == max_pos {
                    return SignalValue::NotAvailable;
                }
                if raw == max_pos - 1 {
                    return SignalValue::Error;
                }
            }
        }
    }

    match encoding {
        FieldEncoding::Unsigned => SignalValue::F64((raw as f64) * scale_to_si + offset_to_si),
        FieldEncoding::Signed => {
            let signed = sign_extend(raw, bit_len);
            SignalValue::F64((signed as f64) * scale_to_si + offset_to_si)
        }
        FieldEncoding::UnsignedInt => {
            if raw <= u32::MAX as u64 {
                SignalValue::U32(raw as u32)
            } else {
                SignalValue::U64(raw)
            }
        }
        FieldEncoding::SignedInt => {
            let signed = sign_extend(raw, bit_len);
            SignalValue::I32(signed.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
        }
        FieldEncoding::Bool => SignalValue::Bool((raw & 1) != 0),
        FieldEncoding::Enum => SignalValue::Enum(raw as u16),
        FieldEncoding::Bitflags => SignalValue::Bitflags(raw as u32),
        FieldEncoding::IeeeF32 => {
            let val = f32::from_bits(raw as u32) as f64;
            if val.is_finite() {
                SignalValue::F64(val * scale_to_si + offset_to_si)
            } else {
                SignalValue::NotAvailable
            }
        }
    }
}
