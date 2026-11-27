use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Serialize)]
struct PgnFileYaml {
    pgns: Vec<PgnDefYaml>,
}

#[derive(Debug, Deserialize, Serialize)]
struct PgnDefYaml {
    pgn: u32,
    name: String,
    protocol: String,
    #[serde(default)]
    fast_packet: bool,
    #[serde(default)]
    instance_field: Option<String>,
    fields: Vec<PgnFieldYaml>,
}

#[derive(Debug, Deserialize, Serialize)]
struct PgnFieldYaml {
    id: String,
    start_bit: u16,
    bit_len: u8,
    encoding: String,
    #[serde(default = "default_sentinel")]
    sentinel: String,
    #[serde(default = "default_scale")]
    scale_to_si: f64,
    #[serde(default)]
    offset_to_si: f64,
}

fn default_sentinel() -> String {
    "j1939_unsigned".to_string()
}

fn default_scale() -> f64 {
    1.0
}

#[derive(Debug, Deserialize)]
struct DdiFileYaml {
    ddis: Vec<DdiDefYaml>,
}

#[derive(Debug, Deserialize)]
struct DdiDefYaml {
    ddi: u16,
    key: String,
    name: String,
    encoding: String,
    #[serde(default = "default_sentinel_none")]
    sentinel: String,
    #[serde(default = "default_scale")]
    scale_to_si: f64,
    #[serde(default)]
    offset_to_si: f64,
}

fn default_sentinel_none() -> String {
    "none".to_string()
}

#[derive(Debug, Deserialize)]
struct OverlayFileYaml {
    #[serde(default)]
    pgn_fields: BTreeMap<String, OverlayEntryYaml>,
    #[serde(default)]
    ddis: BTreeMap<String, OverlayEntryYaml>,
}

#[derive(Debug, Deserialize)]
struct OverlayEntryYaml {
    signal_id: String,
    label: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default = "default_decimals")]
    decimals: u8,
    #[serde(default)]
    group: Option<String>,
}

fn default_decimals() -> u8 {
    1
}

fn to_pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = String::new();
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                    out
                }
                None => String::new(),
            }
        })
        .collect()
}

fn fmt_f64(v: f64) -> String {
    let s = format!("{v:?}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

fn map_encoding(s: &str) -> Result<&'static str, String> {
    match s {
        "unsigned" => Ok("FieldEncoding::Unsigned"),
        "signed" => Ok("FieldEncoding::Signed"),
        "unsigned_int" => Ok("FieldEncoding::UnsignedInt"),
        "signed_int" => Ok("FieldEncoding::SignedInt"),
        "bool" => Ok("FieldEncoding::Bool"),
        "enum" => Ok("FieldEncoding::Enum"),
        "bitflags" => Ok("FieldEncoding::Bitflags"),
        "ieee_f32" => Ok("FieldEncoding::IeeeF32"),
        other => Err(format!("unknown field encoding '{other}'")),
    }
}

fn map_sentinel(s: &str) -> Result<&'static str, String> {
    match s {
        "none" => Ok("SentinelRule::None"),
        "j1939_unsigned" => Ok("SentinelRule::J1939Unsigned"),
        "j1939_signed" => Ok("SentinelRule::J1939Signed"),
        other => Err(format!("unknown sentinel rule '{other}'")),
    }
}

fn parse_hex_or_dec_u16(s: &str) -> Result<u16, String> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u16::from_str_radix(hex, 16).map_err(|e| format!("invalid hex u16 '{s}': {e}"))
    } else {
        trimmed
            .parse::<u16>()
            .map_err(|e| format!("invalid u16 '{s}': {e}"))
    }
}

fn load_yaml_files<T: serde::de::DeserializeOwned>(dir: &Path) -> Result<Vec<T>, String> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e == "yaml" || e == "yml")
        })
        .collect();
    paths.sort();

    let mut out = Vec::new();
    for p in paths {
        let raw = fs::read_to_string(&p)
            .map_err(|e| format!("failed to read {}: {e}", p.display()))?;
        let parsed: T = serde_yaml::from_str(&raw)
            .map_err(|e| format!("failed to parse {}: {e}", p.display()))?;
        out.push(parsed);
    }
    Ok(out)
}

pub fn generate_signals(crate_root: &Path, check_only: bool) -> Result<(), String> {
    let data_dir = crate_root.join("data");
    let pgn_files: Vec<PgnFileYaml> = load_yaml_files(&data_dir.join("pgns"))?;
    let ddi_files: Vec<DdiFileYaml> = load_yaml_files(&data_dir.join("ddis"))?;
    let overlay_files: Vec<OverlayFileYaml> = load_yaml_files(&data_dir.join("overlays"))?;

    let mut pgn_overlays: BTreeMap<String, OverlayEntryYaml> = BTreeMap::new();
    let mut ddi_overlays: BTreeMap<u16, OverlayEntryYaml> = BTreeMap::new();
    for ov in overlay_files {
        for (k, v) in ov.pgn_fields {
            pgn_overlays.insert(k, v);
        }
        for (k, v) in ov.ddis {
            let ddi_num = parse_hex_or_dec_u16(&k)?;
            ddi_overlays.insert(ddi_num, v);
        }
    }

    let mut pgns: BTreeMap<u32, PgnDefYaml> = BTreeMap::new();
    for file in pgn_files {
        for p in file.pgns {
            if pgns.insert(p.pgn, p).is_some() {
                return Err("duplicate PGN definition".into());
            }
        }
    }

    let mut ddis: BTreeMap<u16, DdiDefYaml> = BTreeMap::new();
    for file in ddi_files {
        for d in file.ddis {
            if ddis.insert(d.ddi, d).is_some() {
                return Err("duplicate DDI definition".into());
            }
        }
    }

    // Validate non-overlapping bitfields per PGN and collect all SignalIds
    let mut signal_descs: BTreeMap<String, (String, Option<String>, u8)> = BTreeMap::new();
    for (pgn_num, pgn) in &pgns {
        let mut ranges: Vec<(u16, u16, &str)> = Vec::new();
        for f in &pgn.fields {
            if f.bit_len == 0 || f.bit_len > 64 {
                return Err(format!(
                    "PGN {pgn_num} field '{}' has invalid bit_len {}",
                    f.id, f.bit_len
                ));
            }
            let end = f.start_bit + f.bit_len as u16;
            for (s, e, other) in &ranges {
                if f.start_bit < *e && *s < end {
                    return Err(format!(
                        "PGN {pgn_num} fields '{}' ({}..{}) and '{}' ({}..{}) overlap",
                        f.id, f.start_bit, end, other, s, e
                    ));
                }
            }
            ranges.push((f.start_bit, end, &f.id));

            let key = format!("{pgn_num}.{}", f.id);
            if let Some(ov) = pgn_overlays.get(&key) {
                if signal_descs.contains_key(&ov.signal_id) {
                    return Err(format!("duplicate signal_id '{}'", ov.signal_id));
                }
                signal_descs.insert(
                    ov.signal_id.clone(),
                    (ov.label.clone(), ov.category.clone(), ov.decimals),
                );
            }
        }
    }

    for (ddi_num, ddi) in &ddis {
        let ov = ddi_overlays.get(ddi_num).ok_or_else(|| {
            format!(
                "DDI {ddi_num:#06X} ('{}') missing from overlay YAML",
                ddi.key
            )
        })?;
        if signal_descs.contains_key(&ov.signal_id) {
            return Err(format!("duplicate signal_id '{}'", ov.signal_id));
        }
        signal_descs.insert(
            ov.signal_id.clone(),
            (ov.label.clone(), ov.category.clone(), ov.decimals),
        );
    }

    let mut out = String::new();
    writeln!(
        out,
        "// @generated by `generator generate-signals` from `data/pgns/*.yaml`, `data/ddis/*.yaml`, and `data/overlays/*.yaml`."
    )
    .unwrap();
    writeln!(out, "// Do not edit by hand.\n").unwrap();
    writeln!(
        out,
        "use crate::decode::types::{{DdiSignalSpec, FieldEncoding, PgnFieldSpec, PgnSpec, SentinelRule, SignalDescriptor}};"
    )
    .unwrap();
    writeln!(out, "use units::CategoryId;\n").unwrap();

    // SignalId enum
    writeln!(out, "#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]").unwrap();
    writeln!(
        out,
        "#[cfg_attr(feature = \"serde\", derive(serde::Serialize, serde::Deserialize))]"
    )
    .unwrap();
    writeln!(out, "#[repr(u16)]").unwrap();
    writeln!(out, "pub enum SignalId {{").unwrap();
    for (idx, sig_id) in signal_descs.keys().enumerate() {
        writeln!(out, "    {sig_id} = {idx},").unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "impl SignalId {{").unwrap();
    writeln!(out, "    pub const COUNT: usize = {};", signal_descs.len()).unwrap();
    writeln!(out, "}}\n").unwrap();

    // SIGNAL_DESCRIPTORS
    writeln!(
        out,
        "static SIGNAL_DESCRIPTORS: [SignalDescriptor; {}] = [",
        signal_descs.len()
    )
    .unwrap();
    for (sig_id, (label, cat, decimals)) in &signal_descs {
        let cat_expr = match cat {
            Some(c) => format!("Some(CategoryId::{})", to_pascal_case(c)),
            None => "None".to_string(),
        };
        writeln!(
            out,
            "    SignalDescriptor {{ id: SignalId::{sig_id}, label: {label:?}, category: {cat_expr}, default_decimals: {decimals} }},",
        )
        .unwrap();
    }
    writeln!(out, "];\n").unwrap();

    writeln!(out, "#[inline]").unwrap();
    writeln!(
        out,
        "pub const fn signal_descriptor(id: SignalId) -> &'static SignalDescriptor {{"
    )
    .unwrap();
    writeln!(out, "    &SIGNAL_DESCRIPTORS[id as usize]").unwrap();
    writeln!(out, "}}\n").unwrap();

    // Per-PGN field slices + PGN_SPECS
    for (pgn_num, pgn) in &pgns {
        writeln!(out, "static PGN_{pgn_num}_FIELDS: &[PgnFieldSpec] = &[").unwrap();
        for f in &pgn.fields {
            let key = format!("{pgn_num}.{}", f.id);
            let sig_expr = match pgn_overlays.get(&key) {
                Some(ov) => format!("Some(SignalId::{})", ov.signal_id),
                None => "None".to_string(),
            };
            let is_instance = pgn.instance_field.as_deref() == Some(f.id.as_str());
            let enc = map_encoding(&f.encoding)?;
            let sent = map_sentinel(&f.sentinel)?;
            writeln!(
                out,
                "    PgnFieldSpec {{ signal: {sig_expr}, key: {:?}, start_bit: {}, bit_len: {}, encoding: {enc}, sentinel: {sent}, scale_to_si: {}, offset_to_si: {}, is_instance: {is_instance} }},",
                f.id,
                f.start_bit,
                f.bit_len,
                fmt_f64(f.scale_to_si),
                fmt_f64(f.offset_to_si),
            )
            .unwrap();
        }
        writeln!(out, "];\n").unwrap();
    }

    writeln!(out, "pub static PGN_SPECS: &[PgnSpec] = &[").unwrap();
    for (pgn_num, pgn) in &pgns {
        writeln!(
            out,
            "    PgnSpec {{ pgn: {pgn_num}, name: {:?}, fast_packet: {}, fields: PGN_{pgn_num}_FIELDS }},",
            pgn.name, pgn.fast_packet
        )
        .unwrap();
    }
    writeln!(out, "];\n").unwrap();

    writeln!(out, "pub fn pgn_spec(pgn: u32) -> Option<&'static PgnSpec> {{").unwrap();
    writeln!(
        out,
        "    PGN_SPECS.binary_search_by_key(&pgn, |s| s.pgn).ok().map(|i| &PGN_SPECS[i])"
    )
    .unwrap();
    writeln!(out, "}}\n").unwrap();

    // DDI_SPECS
    writeln!(out, "pub static DDI_SPECS: &[DdiSignalSpec] = &[").unwrap();
    for (ddi_num, ddi) in &ddis {
        let ov = &ddi_overlays[ddi_num];
        let sent = map_sentinel(&ddi.sentinel)?;
        writeln!(
            out,
            "    DdiSignalSpec {{ ddi: {ddi_num:#06X}, signal: SignalId::{}, name: {:?}, sentinel: {sent}, scale_to_si: {}, offset_to_si: {} }},",
            ov.signal_id,
            ddi.name,
            fmt_f64(ddi.scale_to_si),
            fmt_f64(ddi.offset_to_si),
        )
        .unwrap();
    }
    writeln!(out, "];\n").unwrap();

    writeln!(
        out,
        "pub fn ddi_spec(ddi: u16) -> Option<&'static DdiSignalSpec> {{"
    )
    .unwrap();
    writeln!(
        out,
        "    DDI_SPECS.binary_search_by_key(&ddi, |s| s.ddi).ok().map(|i| &DDI_SPECS[i])"
    )
    .unwrap();
    writeln!(out, "}}").unwrap();

    let out_path = crate_root.join("src/decode/generated.rs");
    if check_only {
        let existing = fs::read_to_string(&out_path)
            .map_err(|e| format!("failed to read {}: {e}", out_path.display()))?;
        if existing != out {
            return Err("src/decode/generated.rs is out of date; run `cargo run -p generator -- generate-signals`".into());
        }
        println!("generate-signals: src/decode/generated.rs is up to date.");
    } else {
        fs::write(&out_path, out)
            .map_err(|e| format!("failed to write {}: {e}", out_path.display()))?;
        println!(
            "generate-signals: wrote {} ({} PGNs, {} DDIs, {} signals).",
            out_path.display(),
            pgns.len(),
            ddis.len(),
            signal_descs.len()
        );
    }

    Ok(())
}

// --- CANboat JSON Importer ---

#[derive(Debug, Deserialize)]
struct CanboatRoot {
    #[serde(rename = "PGNs", default)]
    pgns: Vec<CanboatPgn>,
}

#[derive(Debug, Deserialize)]
struct CanboatPgn {
    #[serde(rename = "PGN")]
    pgn: u32,
    #[serde(rename = "Description", default)]
    description: String,
    #[serde(rename = "Type", default)]
    pgn_type: String,
    #[serde(rename = "Fields", default)]
    fields: Vec<CanboatField>,
}

#[derive(Debug, Deserialize)]
struct CanboatField {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "BitLength", default)]
    bit_length: u8,
    #[serde(rename = "BitOffset", default)]
    bit_offset: u16,
    #[serde(rename = "Signed", default)]
    signed: bool,
    #[serde(rename = "Resolution", default)]
    resolution: Option<f64>,
    #[serde(rename = "Offset", default)]
    offset: Option<f64>,
    #[serde(rename = "Unit", default)]
    unit: Option<String>,
    #[serde(rename = "FieldType", default)]
    field_type: Option<String>,
}

fn canboat_unit_to_si(unit: Option<&str>, res: f64, off: f64) -> (f64, f64) {
    match unit.unwrap_or("") {
        "K" => (res, off),
        "C" => (res, off + 273.15),
        "hPa" => (res * 100.0, off * 100.0),
        "kPa" => (res * 1000.0, off * 1000.0),
        "Pa" => (res, off),
        "L/h" => (res * (1.0e-3 / 3600.0), 0.0),
        "L" | "l" => (res * 1.0e-3, 0.0),
        "m/s" | "m" | "s" | "V" | "A" | "rad" => (res, off),
        "deg" => (res * core::f64::consts::PI / 180.0, 0.0),
        "rpm" => (res / 60.0, 0.0),
        "%" => (res * 0.01, off * 0.01),
        _ => (res, off),
    }
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    let mut prev_us = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && !prev_us && !out.is_empty() {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us {
            out.push('_');
            prev_us = true;
        }
    }
    out.trim_end_matches('_').to_string()
}

pub fn import_canboat(
    canboat_path: &Path,
    output_yaml: &Path,
    filter_pgns: Option<&HashSet<u32>>,
) -> Result<(), String> {
    let raw = fs::read_to_string(canboat_path)
        .map_err(|e| format!("failed to read {}: {e}", canboat_path.display()))?;
    let root: CanboatRoot = serde_json::from_str(&raw)
        .map_err(|e| format!("failed to parse CANboat JSON {}: {e}", canboat_path.display()))?;

    let mut out_pgns = Vec::new();
    let mut seen = HashSet::new();
    for cp in root.pgns {
        if let Some(filter) = filter_pgns {
            if !filter.contains(&cp.pgn) {
                continue;
            }
        }
        if !seen.insert(cp.pgn) {
            continue;
        }
        let mut fields = Vec::new();
        for f in cp.fields {
            if f.bit_length == 0 || f.bit_length > 64 {
                continue;
            }
            let ft = f.field_type.as_deref().unwrap_or("");
            if ft == "RESERVED" || ft == "SPARE" {
                continue;
            }
            let id = if !f.id.is_empty() {
                to_snake_case(&f.id)
            } else {
                to_snake_case(&f.name)
            };
            let encoding = match ft {
                "LOOKUP" => "enum",
                "BITLOOKUP" => "bitflags",
                _ if f.signed => "signed",
                _ => "unsigned",
            }
            .to_string();
            let sentinel = match encoding.as_str() {
                "signed" => "j1939_signed",
                "bitflags" => "none",
                _ => "j1939_unsigned",
            }
            .to_string();
            let res = f.resolution.unwrap_or(1.0);
            let off = f.offset.unwrap_or(0.0);
            let (scale_to_si, offset_to_si) = canboat_unit_to_si(f.unit.as_deref(), res, off);
            fields.push(PgnFieldYaml {
                id,
                start_bit: f.bit_offset,
                bit_len: f.bit_length,
                encoding,
                sentinel,
                scale_to_si,
                offset_to_si,
            });
        }
        out_pgns.push(PgnDefYaml {
            pgn: cp.pgn,
            name: cp.description,
            protocol: "nmea2000".to_string(),
            fast_packet: cp.pgn_type.eq_ignore_ascii_case("Fast"),
            instance_field: None,
            fields,
        });
    }

    let yaml = serde_yaml::to_string(&PgnFileYaml { pgns: out_pgns })
        .map_err(|e| format!("failed to serialize YAML: {e}"))?;
    fs::write(output_yaml, yaml)
        .map_err(|e| format!("failed to write {}: {e}", output_yaml.display()))?;
    println!("import-canboat: wrote {}", output_yaml.display());
    Ok(())
}
