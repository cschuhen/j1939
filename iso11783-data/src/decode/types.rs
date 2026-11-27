use crate::decode::generated::SignalId;

/// Canonical decoded signal value (SI coherent units for physical quantities).
#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SignalValue {
    F64(f64),
    I32(i32),
    U32(u32),
    U64(u64),
    Bool(bool),
    Enum(u16),
    Bitflags(u32),
    NotAvailable,
    Error,
}

/// Wire bit encoding for a PGN field or DDI value.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FieldEncoding {
    /// Unsigned integer converted to `SignalValue::F64` via `scale_to_si` / `offset_to_si`.
    Unsigned,
    /// Signed two's complement integer converted to `SignalValue::F64`.
    Signed,
    /// Discrete unsigned integer preserved as `U32` / `U64`.
    UnsignedInt,
    /// Discrete signed integer preserved as `I32`.
    SignedInt,
    /// Single-bit boolean.
    Bool,
    /// Discrete enum code (`u16`).
    Enum,
    /// Bitmask (`u32`).
    Bitflags,
    /// IEEE-754 32-bit float.
    IeeeF32,
}

/// J1939 / NMEA2000 special sentinel handling prior to scaling.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SentinelRule {
    None,
    J1939Unsigned,
    J1939Signed,
}

/// Static presentation & protocol metadata for a single signal.
#[derive(Copy, Clone, Debug)]
pub struct SignalDescriptor {
    pub id: SignalId,
    pub label: &'static str,
    pub category: Option<units::CategoryId>,
    pub default_decimals: u8,
}

/// Static bitfield specification for one field inside a PGN.
#[derive(Copy, Clone, Debug)]
pub struct PgnFieldSpec {
    pub signal: Option<SignalId>,
    pub key: &'static str,
    pub start_bit: u16,
    pub bit_len: u8,
    pub encoding: FieldEncoding,
    pub sentinel: SentinelRule,
    pub scale_to_si: f64,
    pub offset_to_si: f64,
    pub is_instance: bool,
}

/// Static specification for a decoded PGN.
#[derive(Copy, Clone, Debug)]
pub struct PgnSpec {
    pub pgn: u32,
    pub name: &'static str,
    pub fast_packet: bool,
    pub fields: &'static [PgnFieldSpec],
}

/// Static specification for a decoded ISO 11783-10 Process Data DDI.
#[derive(Copy, Clone, Debug)]
pub struct DdiSignalSpec {
    pub ddi: u16,
    pub signal: SignalId,
    pub name: &'static str,
    pub sentinel: SentinelRule,
    pub scale_to_si: f64,
    pub offset_to_si: f64,
}

/// Single decoded signal reading extracted from a CAN/Fast-Packet/Process-Data PDU.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SignalReading {
    pub signal: SignalId,
    pub instance: u16,
    pub value: SignalValue,
}
