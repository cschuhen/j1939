#![cfg(feature = "decode")]

use iso11783_data::decode::bitfield::{decode_field_bits, extract_bits_le};
use iso11783_data::decode::{
    decode_pgn, decode_process_data, format_reading, FieldEncoding, SentinelRule, SignalId,
    SignalValue,
};
use units::UnitProfile;

fn approx(a: f64, b: f64, eps: f64) {
    let diff = (a - b).abs();
    assert!(diff <= eps, "expected {a} ≈ {b} (diff {diff} > {eps})");
}

#[test]
fn bitfield_extraction_and_sentinels() {
    // 4-bit instance + 4-bit fluid_type in byte 0
    let data = [0x21u8, 0xE8, 0x03];
    assert_eq!(extract_bits_le(&data, 0, 4), Some(1));
    assert_eq!(extract_bits_le(&data, 4, 4), Some(2));
    assert_eq!(extract_bits_le(&data, 8, 16), Some(1000));
    assert_eq!(extract_bits_le(&data, 20, 8), None); // out of bounds

    // 2-bit sentinel: 0b10 = Error, 0b11 = NotAvailable
    assert_eq!(
        decode_field_bits(0b11, 2, FieldEncoding::Enum, SentinelRule::J1939Unsigned, 1.0, 0.0),
        SignalValue::NotAvailable
    );
    assert_eq!(
        decode_field_bits(0b10, 2, FieldEncoding::Enum, SentinelRule::J1939Unsigned, 1.0, 0.0),
        SignalValue::Error
    );

    // 16-bit unsigned sentinel
    assert_eq!(
        decode_field_bits(0xFFFF, 16, FieldEncoding::Unsigned, SentinelRule::J1939Unsigned, 0.01, 0.0),
        SignalValue::NotAvailable
    );
    assert_eq!(
        decode_field_bits(0xFFFE, 16, FieldEncoding::Unsigned, SentinelRule::J1939Unsigned, 0.01, 0.0),
        SignalValue::Error
    );

    // 16-bit signed sentinel (0x7FFF = NA, 0x7FFE = Error, -100 valid)
    assert_eq!(
        decode_field_bits(0x7FFF, 16, FieldEncoding::Signed, SentinelRule::J1939Signed, 1.0, 0.0),
        SignalValue::NotAvailable
    );
    assert_eq!(
        decode_field_bits(0x7FFE, 16, FieldEncoding::Signed, SentinelRule::J1939Signed, 1.0, 0.0),
        SignalValue::Error
    );
    assert_eq!(
        decode_field_bits((-100i16 as u16) as u64, 16, FieldEncoding::Signed, SentinelRule::J1939Signed, 0.1, 0.0),
        SignalValue::F64(-10.0)
    );
}

#[test]
fn decode_pgn_127488_engine_rapid_and_present_metric_au() {
    // Instance 0, 2400 rpm (raw = 9600 = 0x2580), boost 1200 hPa (120 kPa), trim +25%
    let rpm_raw = 9600u16.to_le_bytes();
    let boost_raw = 1200u16.to_le_bytes();
    let payload = [0u8, rpm_raw[0], rpm_raw[1], boost_raw[0], boost_raw[1], 25u8, 0xFF, 0xFF];

    let readings = decode_pgn(127488, &payload).unwrap();
    let profile = UnitProfile::metric_au();

    let rpm = readings.iter().find(|r| r.signal == SignalId::EngineRpm).unwrap();
    assert_eq!(rpm.instance, 0);
    if let SignalValue::F64(hz) = rpm.value {
        approx(hz, 40.0, 1e-9);
    } else {
        panic!("expected F64");
    }
    assert_eq!(format_reading(rpm, &profile).unwrap().to_string(), "2400 rpm");

    let boost = readings.iter().find(|r| r.signal == SignalId::BoostPressure).unwrap();
    assert_eq!(format_reading(boost, &profile).unwrap().to_string(), "120.0 kPa");

    let trim = readings.iter().find(|r| r.signal == SignalId::EngineTrim).unwrap();
    assert_eq!(format_reading(trim, &profile).unwrap().to_string(), "25 %");
}

#[test]
fn decode_pgn_127489_engine_dynamic_fast_packet() {
    let mut p = [0xFFu8; 26];
    p[0] = 0; // instance 0
    p[1..3].copy_from_slice(&3500u16.to_le_bytes()); // 350.0 kPa oil pressure
    p[3..5].copy_from_slice(&3580u16.to_le_bytes()); // 358.0 K (84.85 C) oil temp
    p[5..7].copy_from_slice(&34815u16.to_le_bytes()); // 348.15 K (75.0 C) engine temp
    p[7..9].copy_from_slice(&1425i16.to_le_bytes()); // 14.25 V alt
    p[9..11].copy_from_slice(&185i16.to_le_bytes()); // 18.5 L/h fuel rate
    p[11..15].copy_from_slice(&7200u32.to_le_bytes()); // 2.0 h
    p[15..17].copy_from_slice(&1500u16.to_le_bytes()); // 150.0 kPa coolant
    p[17..19].copy_from_slice(&300u16.to_le_bytes()); // 300 kPa fuel
    p[20..22].copy_from_slice(&0x0004u16.to_le_bytes()); // status1 bitflag
    p[22..24].copy_from_slice(&0x0000u16.to_le_bytes()); // status2
    p[24] = 65; // 65% load
    p[25] = 70; // 70% torque

    let readings = decode_pgn(127489, &p).unwrap();
    let profile = UnitProfile::metric_au();

    let temp = readings.iter().find(|r| r.signal == SignalId::EngineTemp).unwrap();
    assert_eq!(format_reading(temp, &profile).unwrap().to_string(), "75.0 °C");

    let volts = readings.iter().find(|r| r.signal == SignalId::AlternatorVoltage).unwrap();
    assert_eq!(format_reading(volts, &profile).unwrap().to_string(), "14.25 V");

    let fuel = readings.iter().find(|r| r.signal == SignalId::FuelRate).unwrap();
    assert_eq!(format_reading(fuel, &profile).unwrap().to_string(), "18.5 L/h");

    let hours = readings.iter().find(|r| r.signal == SignalId::EngineHours).unwrap();
    assert_eq!(format_reading(hours, &profile).unwrap().to_string(), "2.0 h");

    let st1 = readings.iter().find(|r| r.signal == SignalId::EngineStatus1).unwrap();
    assert_eq!(st1.value, SignalValue::Bitflags(0x0004));
}

#[test]
fn decode_pgn_127505_128267_129026_129029_130312() {
    let profile = UnitProfile::metric_au();

    // 127505 Fluid Level: instance 1, Fuel (0), level 62.5% (15625 * 0.004%), cap 120.0 L (1200 * 0.1L)
    let mut f127505 = [0xFFu8; 8];
    f127505[0] = 0x01; // instance=1 (low nibble), fluid_type=0 (high nibble)
    f127505[1..3].copy_from_slice(&15625i16.to_le_bytes());
    f127505[3..7].copy_from_slice(&1200u32.to_le_bytes());
    let r505 = decode_pgn(127505, &f127505).unwrap();
    let lvl = r505.iter().find(|r| r.signal == SignalId::FluidLevel).unwrap();
    assert_eq!(lvl.instance, 1);
    assert_eq!(format_reading(lvl, &profile).unwrap().to_string(), "62 %"); // 62.5 rounded half-to-even @ 0 dec

    // 128267 Water Depth: 4.50 m (450 * 0.01)
    let mut f128267 = [0xFFu8; 8];
    f128267[0] = 1;
    f128267[1..5].copy_from_slice(&450u32.to_le_bytes());
    f128267[5..7].copy_from_slice(&(-300i16).to_le_bytes());
    let r267 = decode_pgn(128267, &f128267).unwrap();
    let depth = r267.iter().find(|r| r.signal == SignalId::WaterDepth).unwrap();
    assert_eq!(format_reading(depth, &profile).unwrap().to_string(), "4.5 m");

    // 129026 COG/SOG: COG=0, SOG = 10.00 m/s (1000 * 0.01) = 36.0 km/h
    let mut f129026 = [0xFFu8; 8];
    f129026[0] = 1;
    f129026[1] = 0xFC; // cog_ref=0 (True)
    f129026[2..4].copy_from_slice(&0u16.to_le_bytes());
    f129026[4..6].copy_from_slice(&1000u16.to_le_bytes());
    let r026 = decode_pgn(129026, &f129026).unwrap();
    let sog = r026.iter().find(|r| r.signal == SignalId::Sog).unwrap();
    assert_eq!(format_reading(sog, &profile).unwrap().to_string(), "36.0 km/h");

    // 129029 GNSS Position (43 bytes)
    let mut f129029 = [0xFFu8; 43];
    f129029[0] = 1;
    f129029[1..3].copy_from_slice(&20000u16.to_le_bytes());
    f129029[3..7].copy_from_slice(&432000000u32.to_le_bytes()); // 12:00 UTC
    let lat_raw = (-27_500_000_000_000_000i64).to_le_bytes(); // -27.5 deg
    let lon_raw = (153_000_000_000_000_000i64).to_le_bytes(); // 153.0 deg
    let alt_raw = (12_500_000i64).to_le_bytes(); // 12.5 m
    f129029[7..15].copy_from_slice(&lat_raw);
    f129029[15..23].copy_from_slice(&lon_raw);
    f129029[23..31].copy_from_slice(&alt_raw);
    f129029[31] = 0x10; // gnss_type=0 (GPS), method=1 (GNSS fix)
    f129029[33] = 14; // 14 satellites
    let r029 = decode_pgn(129029, &f129029).unwrap();
    let alt = r029.iter().find(|r| r.signal == SignalId::GnssAltitude).unwrap();
    assert_eq!(format_reading(alt, &profile).unwrap().to_string(), "12.5 m");
    let sats = r029.iter().find(|r| r.signal == SignalId::GnssSatellites).unwrap();
    assert_eq!(sats.value, SignalValue::F64(14.0));

    // 130312 Temperature: instance 2, sea temp 295.15 K (22.0 C)
    let mut f130312 = [0xFFu8; 8];
    f130312[0] = 1;
    f130312[1] = 2;
    f130312[2] = 0; // sea temp
    f130312[3..5].copy_from_slice(&29515u16.to_le_bytes());
    let r312 = decode_pgn(130312, &f130312).unwrap();
    let t = r312.iter().find(|r| r.signal == SignalId::ActualTemp).unwrap();
    assert_eq!(t.instance, 2);
    assert_eq!(format_reading(t, &profile).unwrap().to_string(), "22.0 °C");
}

#[test]
fn decode_canot_battery_monitor_process_data() {
    let profile = UnitProfile::metric_au();

    // Element 11, Command=Value (3) -> byte0 = (11 << 4) | 3 = 0xB3, byte1 = 0x00
    // DDI 0xE001 (Current in uA): 45_000 uA = 0.045 A -> "45.00 mA"
    let curr_bytes = 45_000i32.to_le_bytes();
    let frame_curr = [0xB3, 0x00, 0x01, 0xE0, curr_bytes[0], curr_bytes[1], curr_bytes[2], curr_bytes[3]];
    let r_curr = decode_process_data(&frame_curr).unwrap();
    assert_eq!(r_curr.signal, SignalId::CanotCurrent);
    assert_eq!(r_curr.instance, 11);
    assert_eq!(format_reading(&r_curr, &profile).unwrap().to_string(), "45.00 mA");

    // DDI 0xE002 (Voltage in uV): 13_450_000 uV = 13.45 V -> "13.45 V"
    let v_bytes = 13_450_000i32.to_le_bytes();
    let frame_v = [0xB3, 0x00, 0x02, 0xE0, v_bytes[0], v_bytes[1], v_bytes[2], v_bytes[3]];
    let r_v = decode_process_data(&frame_v).unwrap();
    assert_eq!(format_reading(&r_v, &profile).unwrap().to_string(), "13.45 V");

    // DDI 0xE000 (Total Charge in uAh): 25_500_000 uAh = 25.50 Ah
    let q_bytes = 25_500_000i32.to_le_bytes();
    let frame_q = [0xB3, 0x00, 0x00, 0xE0, q_bytes[0], q_bytes[1], q_bytes[2], q_bytes[3]];
    let r_q = decode_process_data(&frame_q).unwrap();
    assert_eq!(format_reading(&r_q, &profile).unwrap().to_string(), "25.50 Ah");
}
