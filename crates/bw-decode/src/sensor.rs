//! Live readings from BLE sensors that put them in their advertisements: thermometers,
//! air-quality meters, plant sensors, a toothbrush and a beer hydrometer. Heard, never
//! asked for.
//!
//! Port of Python 2.1 `sensordecode.py`. Layouts come from each maker's published format
//! or the open firmware that defines it (Ruuvi RAWv1/RAWv2, ATC1441/pvvx, Xiaomi
//! MiBeacon unencrypted objects, Govee, Qingping FDCD TLVs, SwitchBot BLE API, Inkbird,
//! ThermoPro, Aranet4, Oral-B, Tilt). Encrypted payloads are left alone. Theengs' GPL
//! decoders are not used.

#![expect(
    clippy::many_single_char_names,
    reason = "byte layouts read clearest with the field letters the format docs use"
)]

use crate::adv::Advert;
use crate::bytes::{arr, be_i16, be_u16, le_i16, le_u16, u8_at};
use bw_model::AdvBlock;

const SENSOR_KIND: &str = "sensor";
const COMPANY_ID_RUUVI: u16 = 0x0499;
const COMPANY_ID_ARANET: u16 = 0x0702; // SAF Tehnika
const COMPANY_ID_SWITCHBOT: u16 = 0x0969; // Woan Technology
const COMPANY_ID_PG: u16 = 0x00DC; // Procter & Gamble (Oral-B)
const GOVEE_KEY: u16 = 0xEC88; // not a SIG id: Govee's own marker
const GOVEE_H5179_KEY: u16 = 0x8801;

/// A sensor block; rows whose value is `None` are dropped, as in 2.1.
fn block(
    title: impl Into<String>,
    rows: Vec<(&str, Option<String>)>,
    chip: Option<String>,
    model: Option<String>,
) -> AdvBlock {
    let rows = rows
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| [k.to_owned(), v]))
        .collect();
    let mut b = AdvBlock::new(SENSOR_KIND, title, rows).with_chip(chip, false);
    b.model = model;
    b
}

fn celsius(v: Option<f64>) -> Option<String> {
    v.map(|v| format!("{v:.1} °C"))
}

fn pct(v: Option<f64>) -> Option<String> {
    v.map(|v| format!("{v:.0} %"))
}

fn chip(temp: Option<f64>, hum: Option<f64>, extra: Option<&str>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(t) = temp {
        parts.push(format!("{t:.1} °C"));
    }
    if let Some(h) = hum {
        parts.push(format!("{h:.0} %"));
    }
    if let Some(e) = extra.filter(|e| !e.is_empty()) {
        parts.push(e.to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn sane(temp: Option<f64>, hum: Option<f64>) -> bool {
    temp.is_none_or(|t| (-60.0..=100.0).contains(&t))
        && hum.is_none_or(|h| (0.0..=100.0).contains(&h))
}

/// A thermometer/hygrometer block, or `None` when the reading is out of range.
fn climate(
    title: &str,
    temp: Option<f64>,
    hum: Option<f64>,
    battery: Option<f64>,
    volt: Option<f64>,
    model: &str,
) -> Option<AdvBlock> {
    if !sane(temp, hum) {
        return None;
    }
    let rows = vec![
        ("Temperature", celsius(temp)),
        ("Humidity", pct(hum)),
        ("Battery", pct(battery)),
        ("Battery voltage", volt.map(|v| format!("{v:.2} V"))),
    ];
    Some(block(
        title,
        rows,
        chip(temp, hum, None),
        Some(model.to_owned()),
    ))
}

fn f(v: impl Into<f64>) -> f64 {
    v.into()
}

// --- Ruuvi (manufacturer 0x0499) ------------------------------------------------------------

fn decode_ruuvi(p: &[u8]) -> Option<AdvBlock> {
    match u8_at(p, 0)? {
        5 if p.len() >= 18 => {
            let t = be_i16(p, 1)?;
            let h = be_u16(p, 3)?;
            let pr = be_u16(p, 5)?;
            let power = be_u16(p, 13)?;
            let moves = u8_at(p, 15)?;
            let temp = (t != i16::MIN).then(|| f(t) * 0.005);
            let hum = (h != 0xFFFF).then(|| f(h) * 0.0025);
            let press = (pr != 0xFFFF).then(|| (f(pr) + 50000.0) / 100.0);
            let volt = (power >> 5 != 0x7FF).then(|| (f(power >> 5) + 1600.0) / 1000.0);
            if !sane(temp, hum) {
                return None;
            }
            let rows = vec![
                ("Temperature", celsius(temp)),
                ("Humidity", pct(hum)),
                ("Pressure", press.map(|v| format!("{v:.1} hPa"))),
                ("Battery voltage", volt.map(|v| format!("{v:.2} V"))),
                ("Movements", (moves != 0xFF).then(|| moves.to_string())),
            ];
            Some(block(
                "Ruuvi tag",
                rows,
                chip(temp, hum, None),
                Some("RuuviTag".to_owned()),
            ))
        }
        3 if p.len() >= 14 => {
            let [_, h, t_whole, t_frac] = arr::<4>(p, 0)?;
            let hum = f(h) * 0.5;
            let magnitude = f(t_whole & 0x7F) + f(t_frac) / 100.0;
            let temp = if t_whole & 0x80 != 0 {
                -magnitude
            } else {
                magnitude
            };
            let press = (f(be_u16(p, 4)?) + 50000.0) / 100.0;
            let volt = f(be_u16(p, 12)?) / 1000.0;
            if !sane(Some(temp), Some(hum)) {
                return None;
            }
            let rows = vec![
                ("Temperature", celsius(Some(temp))),
                ("Humidity", pct(Some(hum))),
                ("Pressure", Some(format!("{press:.1} hPa"))),
                ("Battery voltage", Some(format!("{volt:.2} V"))),
            ];
            Some(block(
                "Ruuvi tag",
                rows,
                chip(Some(temp), Some(hum), None),
                Some("RuuviTag".to_owned()),
            ))
        }
        _ => None,
    }
}

// --- Xiaomi thermometers on ATC1441 / pvvx firmware (service data 0x181A) -------------------

const LYWSD03MMC_CUSTOM: &str = "Xiaomi LYWSD03MMC (custom firmware)";

fn decode_atc(p: &[u8]) -> Option<AdvBlock> {
    match p.len() {
        15 | 16 => {
            // pvvx custom format, little-endian.
            let t = le_i16(p, 6)?;
            let h = le_u16(p, 8)?;
            let mv = le_u16(p, 10)?;
            let batt = u8_at(p, 12)?;
            climate(
                "Thermometer (pvvx firmware)",
                Some(f(t) / 100.0),
                Some(f(h) / 100.0),
                Some(f(batt)),
                Some(f(mv) / 1000.0),
                LYWSD03MMC_CUSTOM,
            )
        }
        13 => {
            // ATC1441 format, big-endian.
            let t = be_i16(p, 6)?;
            let mv = be_u16(p, 10)?;
            climate(
                "Thermometer (ATC firmware)",
                Some(f(t) / 10.0),
                Some(f(u8_at(p, 8)?)),
                Some(f(u8_at(p, 9)?)),
                Some(f(mv) / 1000.0),
                LYWSD03MMC_CUSTOM,
            )
        }
        _ => None,
    }
}

// --- Xiaomi MiBeacon (service data 0xFE95), unencrypted objects ----------------------------

fn mibeacon_product(id: u16) -> Option<&'static str> {
    Some(match id {
        0x0098 => "MiFlora plant sensor",
        0x01AA => "Mijia thermometer (MJ_HT_V1)",
        0x045B => "Mijia clock (LYWSD02)",
        0x055B => "Mijia thermometer (LYWSD03MMC)",
        0x0347 => "Qingping thermometer (CGG1)",
        0x0576 => "Qingping thermometer (CGD1)",
        0x03BC => "Grow care garden (MiFlora pot)",
        0x015D => "Smart kettle",
        0x0153 => "Yeelight remote",
        _ => return None,
    })
}

fn decode_mibeacon(p: &[u8]) -> Option<AdvBlock> {
    if p.len() < 5 {
        return None;
    }
    let ctrl = le_u16(p, 0)?;
    let product = le_u16(p, 2)?;
    if ctrl & 0x0008 != 0 || ctrl & 0x0040 == 0 {
        return None; // encrypted, or no object in this packet
    }
    let mut i = 5usize;
    if ctrl & 0x0010 != 0 {
        i = i.checked_add(6)?;
    }
    if ctrl & 0x0020 != 0 {
        let cap = u8_at(p, i)?;
        i = i.checked_add(1)?;
        if cap & 0x20 != 0 {
            i = i.checked_add(2)?;
        }
    }
    let (mut temp, mut hum) = (None, None);
    let mut extra: Vec<(&str, Option<String>)> = Vec::new();
    while i.checked_add(3)? <= p.len() {
        let oid = le_u16(p, i)?;
        let n = usize::from(u8_at(p, i.checked_add(2)?)?);
        let start = i.checked_add(3)?;
        let end = start.checked_add(n)?;
        i = end;
        let Some(v) = p.get(start..end) else { break };
        match (oid, n) {
            (0x1004, 2) => temp = Some(f(le_i16(v, 0)?) / 10.0),
            (0x1006, 2) => hum = Some(f(le_u16(v, 0)?) / 10.0),
            (0x100D, 4) => {
                temp = Some(f(le_i16(v, 0)?) / 10.0);
                hum = Some(f(le_u16(v, 2)?) / 10.0);
            }
            (0x100A, 1..) => extra.push(("Battery", pct(Some(f(u8_at(v, 0)?))))),
            (0x1007, 3) => {
                let [a, b, c] = arr::<3>(v, 0)?;
                let lux = u32::from_le_bytes([a, b, c, 0]);
                extra.push(("Light", Some(format!("{lux} lx"))));
            }
            (0x1008, 1) => extra.push(("Soil moisture", pct(Some(f(u8_at(v, 0)?))))),
            (0x1009, 2) => extra.push(("Soil fertility", Some(format!("{} µS/cm", le_u16(v, 0)?)))),
            (0x1010, 2) => {
                extra.push((
                    "Formaldehyde",
                    Some(format!("{:.2} mg/m³", f(le_u16(v, 0)?) / 100.0)),
                ));
            }
            _ => {}
        }
    }
    if temp.is_none() && hum.is_none() && extra.is_empty() {
        return None;
    }
    if !sane(temp, hum) {
        return None;
    }
    let name = mibeacon_product(product);
    let soil = extra
        .iter()
        .find(|(k, _)| *k == "Soil moisture")
        .and_then(|(_, v)| v.as_ref())
        .map(|v| format!("soil {v}"));
    let chip_text = chip(temp, hum, soil.as_deref());
    let mut rows = vec![("Temperature", celsius(temp)), ("Humidity", pct(hum))];
    rows.extend(extra);
    rows.push(("Product id", Some(format!("0x{product:04X}"))));
    Some(block(
        name.unwrap_or("Xiaomi sensor"),
        rows,
        chip_text,
        name.map(str::to_owned),
    ))
}

// --- Govee ----------------------------------------------------------------------------------

/// 24-bit big-endian packed temperature and humidity.
fn govee_packed(b: [u8; 3]) -> (f64, f64) {
    let [x, y, z] = b;
    let v = u32::from_be_bytes([0, x, y, z]);
    let neg = v & 0x80_0000 != 0;
    let v = v & 0x7F_FFFF;
    let temp = f(v / 1000) / 10.0;
    (if neg { -temp } else { temp }, f(v % 1000) / 10.0)
}

fn decode_govee(adv: &Advert<'_>) -> Option<AdvBlock> {
    if let Some(p) = adv.manufacturer(GOVEE_KEY) {
        if p.len() == 9 && u8_at(p, 0)? == 0x00 {
            // H5074
            let t = le_i16(p, 1)?;
            let h = le_u16(p, 3)?;
            return climate(
                "Govee thermometer",
                Some(f(t) / 100.0),
                Some(f(h) / 100.0),
                Some(f(u8_at(p, 5)?)),
                None,
                "Govee H5074",
            );
        }
        if matches!(p.len(), 6 | 7) && u8_at(p, 0)? == 0x00 {
            // H5072/H5075/H5101/H5102/H5174/H5177
            let (temp, hum) = govee_packed(arr(p, 1)?);
            let batt = f(u8_at(p, 4)? & 0x7F);
            return climate(
                "Govee thermometer",
                Some(temp),
                Some(hum),
                Some(batt),
                None,
                "Govee H507x/H51xx",
            );
        }
    }
    if let Some(p) = adv.manufacturer(GOVEE_H5179_KEY).filter(|p| p.len() >= 9) {
        let t = le_i16(p, 4)?;
        let h = le_u16(p, 6)?;
        return climate(
            "Govee thermometer",
            Some(f(t) / 100.0),
            Some(f(h) / 100.0),
            Some(f(u8_at(p, 8)?)),
            None,
            "Govee H5179",
        );
    }
    let name = adv
        .name
        .filter(|n| n.starts_with("GVH51") || n.starts_with("Govee_H51"));
    if let (Some(p), Some(_)) = (adv.manufacturer(0x0001).filter(|p| p.len() >= 6), name) {
        let (temp, hum) = govee_packed(arr(p, 2)?);
        let batt = f(u8_at(p, 5)? & 0x7F);
        return climate(
            "Govee thermometer",
            Some(temp),
            Some(hum),
            Some(batt),
            None,
            "Govee H51xx",
        );
    }
    None
}

// --- Qingping (service data 0xFDCD) ---------------------------------------------------------

fn decode_qingping(p: &[u8]) -> Option<AdvBlock> {
    if p.len() < 10 {
        return None;
    }
    let (mut i, mut temp, mut hum) = (8usize, None, None);
    let mut extra: Vec<(&str, Option<String>)> = Vec::new();
    while i.checked_add(2)? <= p.len() {
        let t = u8_at(p, i)?;
        let n = usize::from(u8_at(p, i.checked_add(1)?)?);
        let start = i.checked_add(2)?;
        let end = start.checked_add(n)?;
        i = end;
        let Some(v) = p.get(start..end) else { break };
        match (t, n) {
            (0x01, 4) => {
                temp = Some(f(le_i16(v, 0)?) / 10.0);
                hum = Some(f(le_u16(v, 2)?) / 10.0);
            }
            (0x02, 1) => extra.push(("Battery", pct(Some(f(u8_at(v, 0)?))))),
            (0x07, 2) => extra.push((
                "Pressure",
                Some(format!("{:.1} hPa", f(le_u16(v, 0)?) / 10.0)),
            )),
            (0x12, 4) => {
                extra.push(("PM2.5", Some(format!("{} µg/m³", le_u16(v, 0)?))));
                extra.push(("PM10", Some(format!("{} µg/m³", le_u16(v, 2)?))));
            }
            (0x13, 2) => extra.push(("CO2", Some(format!("{} ppm", le_u16(v, 0)?)))),
            _ => {}
        }
    }
    if temp.is_none() && extra.is_empty() {
        return None;
    }
    if !sane(temp, hum) {
        return None;
    }
    let co2 = extra
        .iter()
        .find(|(k, _)| *k == "CO2")
        .and_then(|(_, v)| v.clone());
    let chip_text = chip(temp, hum, co2.as_deref());
    let mut rows = vec![("Temperature", celsius(temp)), ("Humidity", pct(hum))];
    rows.extend(extra);
    Some(block(
        "Qingping sensor",
        rows,
        chip_text,
        Some("Qingping".to_owned()),
    ))
}

// --- SwitchBot (service data 0xFD3D / 0x0D00, manufacturer 0x0969) -------------------------

fn switchbot_temp(dec: u8, whole: u8) -> f64 {
    let t = f(whole & 0x7F) + f(dec & 0x0F) / 10.0;
    if whole & 0x80 != 0 { t } else { -t }
}

fn decode_switchbot(sd: &[u8], mfg: Option<&[u8]>) -> Option<AdvBlock> {
    let [first, _, batt_byte] = arr::<3>(sd, 0)?;
    let kind = first & 0x7F;
    let battery = f(batt_byte & 0x7F);
    match kind {
        0x54 | 0x69 if sd.len() >= 6 => {
            // 'T' Meter, 'i' Meter Plus
            let [dec, whole, hum] = arr::<3>(sd, 3)?;
            climate(
                "SwitchBot meter",
                Some(switchbot_temp(dec, whole)),
                Some(f(hum & 0x7F)),
                Some(battery),
                None,
                "SwitchBot Meter",
            )
        }
        0x77 | 0x34 if mfg.is_some_and(|m| m.len() >= 11) => {
            // 'w' Outdoor Meter, '4' Meter Pro
            let [dec, whole, hum] = arr::<3>(mfg?, 8)?;
            let model = if kind == 0x77 {
                "SwitchBot Outdoor Meter"
            } else {
                "SwitchBot Meter Pro"
            };
            climate(
                "SwitchBot meter",
                Some(switchbot_temp(dec, whole)),
                Some(f(hum & 0x7F)),
                Some(battery),
                None,
                model,
            )
        }
        0x64 => Some(block(
            "SwitchBot contact sensor",
            vec![("Battery", pct(Some(battery)))],
            None,
            Some("SwitchBot Contact Sensor".to_owned()),
        )),
        0x73 => Some(block(
            "SwitchBot motion sensor",
            vec![("Battery", pct(Some(battery)))],
            None,
            Some("SwitchBot Motion Sensor".to_owned()),
        )),
        _ => None,
    }
}

// --- Inkbird IBS-TH and ThermoPro TP35x (the "company id" is the reading) ------------------

fn decode_inkbird(adv: &Advert<'_>) -> Option<AdvBlock> {
    let name = adv.name?;
    let [(key, p)] = adv.manufacturer_data else {
        return None;
    };
    if !matches!(name, "sps" | "tps") || p.len() < 7 {
        return None;
    }
    let temp = f(i16::from_le_bytes(key.to_le_bytes())) / 100.0;
    let hum = (name == "sps")
        .then(|| le_u16(p, 0).map(|h| f(h) / 100.0))
        .flatten();
    let model = if name == "sps" {
        "Inkbird IBS-TH1"
    } else {
        "Inkbird IBS-TH2"
    };
    climate(
        "Inkbird thermometer",
        Some(temp),
        hum,
        Some(f(u8_at(p, 5)?)),
        None,
        model,
    )
}

fn is_thermopro_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next() == Some('T')
        && c.next() == Some('P')
        && c.next() == Some('3')
        && c.next().is_some_and(|d| ('5'..='9').contains(&d))
        && c.next().is_some_and(|d| d.is_ascii_digit())
}

fn decode_thermopro(adv: &Advert<'_>) -> Option<AdvBlock> {
    let name = adv.name.filter(|n| is_thermopro_name(n))?;
    for (key, p) in adv.manufacturer_data {
        if key & 0xFF != 0xC2 {
            continue;
        }
        let [k0, k1] = key.to_le_bytes();
        let mut data = vec![k0, k1];
        data.extend_from_slice(p);
        if data.len() < 4 {
            continue;
        }
        let temp = f(le_i16(&data, 1)?) / 10.0;
        let model: String = name
            .split_whitespace()
            .next()
            .unwrap_or("")
            .chars()
            .take(6)
            .collect();
        return climate(
            "ThermoPro thermometer",
            Some(temp),
            Some(f(u8_at(&data, 3)?)),
            None,
            None,
            &format!("ThermoPro {model}"),
        );
    }
    None
}

// --- Aranet4 (manufacturer 0x0702, with "Smart home integrations" on) ----------------------

fn decode_aranet4(p: &[u8], name: Option<&str>) -> Option<AdvBlock> {
    if !name.is_some_and(|n| n.starts_with("Aranet4")) || p.len() < 21 {
        return None;
    }
    let co2 = le_u16(p, 8)?;
    let t = le_u16(p, 10)?;
    let pr = le_u16(p, 12)?;
    let hum = f(u8_at(p, 14)?);
    let batt = f(u8_at(p, 15)?);
    let status = u8_at(p, 16)?;
    let interval = le_u16(p, 17)?;
    let ago = le_u16(p, 19)?;
    let temp = f(t) / 20.0;
    if !(1..10000).contains(&co2) || !sane(Some(temp), Some(hum)) {
        return None;
    }
    let status = match status {
        1 => "green",
        2 => "yellow",
        3 => "red",
        _ => "?",
    };
    let rows = vec![
        ("CO2", Some(format!("{co2} ppm ({status})"))),
        ("Temperature", celsius(Some(temp))),
        ("Humidity", pct(Some(hum))),
        ("Pressure", Some(format!("{:.1} hPa", f(pr) / 10.0))),
        ("Battery", pct(Some(batt))),
        ("Measured", Some(format!("every {interval} s, {ago} s ago"))),
    ];
    let chip_text = chip(Some(temp), Some(hum), Some(&format!("{co2} ppm")));
    Some(block(
        "Aranet4 air quality",
        rows,
        chip_text,
        Some("Aranet4".to_owned()),
    ))
}

// --- Oral-B (manufacturer 0x00DC) -----------------------------------------------------------

fn decode_oralb(p: &[u8]) -> Option<AdvBlock> {
    if p.len() < 9 {
        return None;
    }
    let state = match u8_at(p, 3)? {
        1 => "starting",
        2 => "idle",
        3 => "brushing",
        4 => "charging",
        5 => "setup",
        6 => "flight menu",
        8 => "selection menu",
        9 => "off",
        115 => "sleeping",
        116 => "transport mode",
        _ => return None,
    };
    let rows = vec![
        ("State", Some(state.to_owned())),
        (
            "Brushing time",
            Some(format!("{}:{:02}", u8_at(p, 5)?, u8_at(p, 6)?)),
        ),
    ];
    let chip_text = (state == "brushing").then(|| state.to_owned());
    Some(block(
        "Oral-B toothbrush",
        rows,
        chip_text,
        Some("Oral-B".to_owned()),
    ))
}

// --- Tilt hydrometer (Apple iBeacon) --------------------------------------------------------

const TILT_UUID_TAIL: [u8; 12] = [
    0xc5, 0xb1, 0x4b, 0x44, 0xb5, 0x12, 0x13, 0x70, 0xf0, 0x2d, 0x74, 0xde,
];

/// `value`: the iBeacon TLV body (UUID 16, major 2, minor 2, tx 1).
pub(crate) fn decode_tilt(value: &[u8]) -> Option<AdvBlock> {
    if value.len() < 20
        || value.get(..3)? != [0xA4, 0x95, 0xBB]
        || value.get(4..16)? != TILT_UUID_TAIL
    {
        return None;
    }
    let colour = match u8_at(value, 3)? {
        0x10 => "Red",
        0x20 => "Green",
        0x30 => "Black",
        0x40 => "Purple",
        0x50 => "Orange",
        0x60 => "Blue",
        0x70 => "Yellow",
        0x80 => "Pink",
        _ => "?",
    };
    let major = be_u16(value, 16)?;
    let minor = be_u16(value, 18)?;
    let temp = (f(major) - 32.0) * 5.0 / 9.0;
    // Tilt Pro sends 4 decimals.
    let sg = if minor < 5000 {
        f(minor) / 1000.0
    } else {
        f(minor) / 10000.0
    };
    let rows = vec![
        ("Temperature", celsius(Some(temp))),
        ("Gravity", Some(format!("{sg:.3}"))),
    ];
    Some(block(
        format!("Tilt hydrometer ({colour})"),
        rows,
        Some(format!("SG {sg:.3} · {temp:.1} °C")),
        Some("Tilt".to_owned()),
    ))
}

fn non_empty(p: Option<&[u8]>) -> Option<&[u8]> {
    p.filter(|p| !p.is_empty())
}

/// Every sensor block this advertisement carries.
pub(crate) fn decode_sensors(adv: &Advert<'_>) -> Vec<AdvBlock> {
    let mut out = Vec::new();
    if let Some(p) = adv.manufacturer(COMPANY_ID_RUUVI) {
        out.extend(non_empty(Some(p)).and_then(decode_ruuvi));
    }
    out.extend(non_empty(adv.service(0x181A)).and_then(decode_atc));
    out.extend(non_empty(adv.service(0xFE95)).and_then(decode_mibeacon));
    out.extend(non_empty(adv.service(0xFDCD)).and_then(decode_qingping));
    if let Some(sb) = non_empty(adv.service(0xFD3D)).or_else(|| non_empty(adv.service(0x0D00))) {
        out.extend(decode_switchbot(sb, adv.manufacturer(COMPANY_ID_SWITCHBOT)));
    }
    out.extend(decode_govee(adv));
    out.extend(decode_inkbird(adv));
    out.extend(decode_thermopro(adv));
    if let Some(p) = adv.manufacturer(COMPANY_ID_ARANET) {
        out.extend(non_empty(Some(p)).and_then(|p| decode_aranet4(p, adv.name)));
    }
    if let Some(p) = adv.manufacturer(COMPANY_ID_PG) {
        out.extend(non_empty(Some(p)).and_then(decode_oralb));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruuvi_rawv2_reading() {
        // docs.ruuvi.com format 5 test vector ("valid data").
        let p = [
            0x05, 0x12, 0xFC, 0x53, 0x94, 0xC3, 0x7C, 0x00, 0x04, 0xFF, 0xFC, 0x04, 0x0C, 0xAC,
            0x36, 0x42, 0x00, 0xCD, 0xCB, 0xB8, 0x33, 0x4C, 0x88, 0x4F,
        ];
        let b = decode_ruuvi(&p).unwrap();
        assert_eq!(b.chip.unwrap().text, "24.3 °C · 53 %");
        assert!(
            b.rows
                .contains(&["Pressure".to_owned(), "1000.4 hPa".to_owned()])
        );
        assert!(
            b.rows
                .contains(&["Battery voltage".to_owned(), "2.98 V".to_owned()])
        );
    }

    #[test]
    fn insane_readings_are_dropped() {
        assert!(climate("x", Some(150.0), None, None, None, "m").is_none());
        assert!(climate("x", None, Some(-1.0), None, None, "m").is_none());
    }

    #[test]
    fn thermopro_names() {
        assert!(is_thermopro_name("TP357 (1A2B)"));
        assert!(!is_thermopro_name("TP341"));
        assert!(!is_thermopro_name("TP35"));
    }

    #[test]
    fn govee_packed_negative() {
        let (t, h) = govee_packed([0x80, 0x30, 0x39]); // 0x003039 = 12345 → 1.2 °C, 34.5 %
        assert!((t + 1.2).abs() < 1e-9);
        assert!((h - 34.5).abs() < 1e-9);
    }
}
