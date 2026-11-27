pub const TP_DT: u32 = 0x00eb00; // 60160
pub const TP_CM: u32 = 0x00ec00; // 60416
pub const ADDRESS_CLAIMED: u32 = 0x00ee00; // 60928
pub const PROCESS_DATA: u32 = 0x00cb00; // 51968
pub const REQUEST: u32 = 0x00ea00; // 59904

// Common NMEA2000 PGNs
pub const PGN_LIST: u32 = 126464;
pub const PRODUCT_INFO: u32 = 126996;
pub const ENGINE_RAPID: u32 = 127488;
pub const ENGINE_DYNAMIC: u32 = 127489;
pub const FLUID_LEVEL: u32 = 127505;
pub const BATTERY_STATUS: u32 = 127508;
pub const SPEED_WATER: u32 = 128259;
pub const WATER_DEPTH: u32 = 128267;
pub const POSITION_RAPID: u32 = 129025;
pub const COG_SOG_RAPID: u32 = 129026;
pub const GNSS_POSITION: u32 = 129029;
pub const ENV_PARAMS_130310: u32 = 130310;
pub const ENV_PARAMS_130311: u32 = 130311;
pub const TEMPERATURE_130312: u32 = 130312;

pub fn encode(pgn: u32) -> [u8; 3] {
    [(pgn >> 0) as u8, (pgn >> 8) as u8, (pgn >> 16) as u8]
}
pub fn decode(buf: &[u8]) -> u32 {
    (buf[0] as u32) | ((buf[1] as u32) << 8) | ((buf[2] as u32) << 16)
}
