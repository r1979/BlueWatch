//! Live readings from BLE sensors that put them in their advertisements. Port of 2.1
//! `sensordecode.py` (parity: `tests/golden/advdecode.jsonl`, which reaches every model).
//!
//! Layouts are the makers' published formats (Ruuvi, ATC1441/pvvx, Xiaomi `MiBeacon`, Govee,
//! Qingping, `SwitchBot`, Inkbird, `ThermoPro`, Aranet4, Oral-B, Tilt). Encrypted payloads are
//! left alone. Float maths and formatting follow 2.1 operation for operation, so every printed
//! value matches.

use crate::adv::{Advert, Block, BlockKind};
use crate::py::{arr, i16be, i16le, is_decimal, is_space, u16be, u16le};

const COMPANY_ID_RUUVI: u16 = 0x0499;
const COMPANY_ID_ARANET: u16 = 0x0702;
const COMPANY_ID_SWITCHBOT: u16 = 0x0969;
const COMPANY_ID_PG: u16 = 0x00DC;
const GOVEE_KEY: u16 = 0xEC88;
const GOVEE_H5179_KEY: u16 = 0x8801;

type Rows = Vec<(&'static str, Option<String>)>;

/// A sensor block; rows without a value are left out, a chip never alerts.
fn block(
    title: impl Into<String>,
    rows: Rows,
    chip: Option<String>,
    model: Option<String>,
) -> Block {
    let rows = rows
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| [k.to_owned(), v]))
        .collect();
    let mut b = Block::new(BlockKind::Sensor, title, rows).chip(chip, false);
    b.model = model.filter(|m| !m.is_empty());
    b
}

fn celsius(v: Option<f64>) -> Option<String> {
    v.map(|v| format!("{v:.1} °C"))
}

fn pct(v: Option<f64>) -> Option<String> {
    v.map(|v| format!("{v:.0} %"))
}

fn chip(temp: Option<f64>, hum: Option<f64>, extra: Option<String>) -> Option<String> {
    let parts: Vec<String> = [
        temp.map(|t| format!("{t:.1} °C")),
        hum.map(|h| format!("{h:.0} %")),
        extra.filter(|e| !e.is_empty()),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn sane(temp: Option<f64>, hum: Option<f64>) -> bool {
    temp.is_none_or(|t| (-60.0..=100.0).contains(&t))
        && hum.is_none_or(|h| (0.0..=100.0).contains(&h))
}

struct Climate {
    title: &'static str,
    temp: f64,
    hum: Option<f64>,
    battery: Option<f64>,
    volt: Option<f64>,
    model: String,
}

fn climate(c: Climate) -> Option<Block> {
    if !sane(Some(c.temp), c.hum) {
        return None;
    }
    let mut rows: Rows = vec![
        ("Temperature", celsius(Some(c.temp))),
        ("Humidity", pct(c.hum)),
    ];
    if c.battery.is_some() {
        rows.push(("Battery", pct(c.battery)));
    }
    if let Some(v) = c.volt {
        rows.push(("Battery voltage", Some(format!("{v:.2} V"))));
    }
    Some(block(
        c.title,
        rows,
        chip(Some(c.temp), c.hum, None),
        Some(c.model),
    ))
}

fn f(v: impl Into<f64>) -> f64 {
    v.into()
}

/// Every sensor block this advertisement carries, in 2.1's order.
pub(crate) fn decode_sensors(adv: &Advert<'_>) -> Vec<Block> {
    let mut out = Vec::new();
    out.extend(adv.mfg(COMPANY_ID_RUUVI).and_then(decode_ruuvi));
    out.extend(adv.service(0x181A).and_then(decode_atc));
    out.extend(adv.service(0xFE95).and_then(decode_mibeacon));
    out.extend(adv.service(0xFDCD).and_then(decode_qingping));
    let switchbot = adv
        .service(0xFD3D)
        .filter(|s| !s.is_empty())
        .or_else(|| adv.service(0x0D00));
    if let Some(sd) = switchbot.filter(|s| !s.is_empty()) {
        out.extend(decode_switchbot(sd, adv.mfg(COMPANY_ID_SWITCHBOT)));
    }
    out.extend(decode_govee(adv));
    out.extend(decode_inkbird(adv));
    out.extend(decode_thermopro(adv));
    out.extend(
        adv.mfg(COMPANY_ID_ARANET)
            .and_then(|p| decode_aranet4(p, adv.name())),
    );
    out.extend(adv.mfg(COMPANY_ID_PG).and_then(decode_oralb));
    out
}

// --- Ruuvi (manufacturer 0x0499) ----------------------------------------------------------

fn decode_ruuvi(p: &[u8]) -> Option<Block> {
    match *p.first()? {
        5 if p.len() >= 18 => {
            let t = i16be(p, 1)?;
            let h = u16be(p, 3)?;
            let pr = u16be(p, 5)?;
            let power = u16be(p, 13)?;
            let moves = *p.get(15)?;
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
                (
                    "Pressure",
                    press.filter(|p| *p != 0.0).map(|p| format!("{p:.1} hPa")),
                ),
                (
                    "Battery voltage",
                    volt.filter(|v| *v != 0.0).map(|v| format!("{v:.2} V")),
                ),
                ("Movements", (moves != 0xFF).then(|| moves.to_string())),
            ];
            Some(block(
                "Ruuvi tag",
                rows,
                chip(temp, hum, None),
                Some("RuuviTag".into()),
            ))
        }
        3 if p.len() >= 14 => {
            let [_, hum, whole, frac] = arr::<4>(p, 0)?;
            let hum = f(hum) * 0.5;
            let mut temp = f(whole & 0x7F) + f(frac) / 100.0;
            if whole & 0x80 != 0 {
                temp = -temp;
            }
            let press = (f(u16be(p, 4)?) + 50000.0) / 100.0;
            let volt = f(u16be(p, 12)?) / 1000.0;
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
                Some("RuuviTag".into()),
            ))
        }
        _ => None,
    }
}

// --- Xiaomi thermometers on ATC1441 / pvvx firmware (service data 0x181A) -----------------

fn decode_atc(p: &[u8]) -> Option<Block> {
    let model = "Xiaomi LYWSD03MMC (custom firmware)".to_owned();
    match p.len() {
        15 | 16 => climate(Climate {
            title: "Thermometer (pvvx firmware)",
            temp: f(i16le(p, 6)?) / 100.0,
            hum: Some(f(u16le(p, 8)?) / 100.0),
            battery: Some(f(*p.get(12)?)),
            volt: Some(f(u16le(p, 10)?) / 1000.0),
            model,
        }),
        13 => climate(Climate {
            title: "Thermometer (ATC firmware)",
            temp: f(i16be(p, 6)?) / 10.0,
            hum: Some(f(*p.get(8)?)),
            battery: Some(f(*p.get(9)?)),
            volt: Some(f(u16be(p, 10)?) / 1000.0),
            model,
        }),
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

fn decode_mibeacon(data: &[u8]) -> Option<Block> {
    if data.len() < 5 {
        return None;
    }
    let ctrl = u16le(data, 0)?;
    let product = u16le(data, 2)?;
    if ctrl & 0x0008 != 0 || ctrl & 0x0040 == 0 {
        return None; // encrypted, or no object in this packet
    }
    let mut at: usize = 5;
    if ctrl & 0x0010 != 0 {
        at = at.checked_add(6)?;
    }
    if ctrl & 0x0020 != 0 {
        let &cap = data.get(at)?;
        at = at.checked_add(if cap & 0x20 != 0 { 3 } else { 1 })?;
    }
    let (mut temp, mut hum, mut rows): (Option<f64>, Option<f64>, Rows) = (None, None, Vec::new());
    let mut rest = data.get(at..).unwrap_or_default();
    while let [lo, hi, len, tail @ ..] = rest {
        let Some((value, after)) = tail.split_at_checked(usize::from(*len)) else {
            break;
        };
        rest = after;
        match (u16::from_le_bytes([*lo, *hi]), value.len()) {
            (0x1004, 2) => temp = Some(f(i16le(value, 0)?) / 10.0),
            (0x1006, 2) => hum = Some(f(u16le(value, 0)?) / 10.0),
            (0x100D, 4) => {
                temp = Some(f(i16le(value, 0)?) / 10.0);
                hum = Some(f(u16le(value, 2)?) / 10.0);
            }
            (0x100A, 1..) => rows.push(("Battery", pct(value.first().map(|b| f(*b))))),
            (0x1007, 3) => {
                let [b0, b1, b2] = arr(value, 0)?;
                let lux = u32::from_le_bytes([b0, b1, b2, 0]);
                rows.push(("Light", Some(format!("{lux} lx"))));
            }
            (0x1008, 1) => rows.push(("Soil moisture", pct(value.first().map(|b| f(*b))))),
            (0x1009, 2) => rows.push((
                "Soil fertility",
                Some(format!("{} µS/cm", u16le(value, 0)?)),
            )),
            (0x1010, 2) => {
                let mg = f(u16le(value, 0)?) / 100.0;
                rows.push(("Formaldehyde", Some(format!("{mg:.2} mg/m³"))));
            }
            _ => {}
        }
    }
    if temp.is_none() && hum.is_none() && rows.is_empty() || !sane(temp, hum) {
        return None;
    }
    let name = mibeacon_product(product);
    let soil = rows
        .iter()
        .find(|(label, _)| *label == "Soil moisture")
        .and_then(|(_, value)| value.clone());
    let mut out: Rows = vec![("Temperature", celsius(temp)), ("Humidity", pct(hum))];
    out.extend(rows);
    out.push(("Product id", Some(format!("0x{product:04X}"))));
    Some(block(
        name.unwrap_or("Xiaomi sensor"),
        out,
        chip(temp, hum, soil.map(|soil| format!("soil {soil}"))),
        name.map(str::to_owned),
    ))
}

// --- Govee ----------------------------------------------------------------------------------

/// Temperature and humidity packed in three big-endian bytes.
fn govee_packed(b: [u8; 3]) -> (f64, f64) {
    let v = u32::from_be_bytes([0, b[0], b[1], b[2]]);
    let magnitude = v & 0x7F_FFFF;
    let temp = f(magnitude / 1000) / 10.0;
    let hum = f(magnitude % 1000) / 10.0;
    (if v & 0x80_0000 != 0 { -temp } else { temp }, hum)
}

fn govee(temp: f64, hum: f64, battery: u8, model: &str) -> Option<Block> {
    climate(Climate {
        title: "Govee thermometer",
        temp,
        hum: Some(hum),
        battery: Some(f(battery)),
        volt: None,
        model: model.to_owned(),
    })
}

fn decode_govee(adv: &Advert<'_>) -> Option<Block> {
    if let Some(p) = adv.mfg(GOVEE_KEY) {
        if let [0x00, t0, t1, h0, h1, battery, _, _, _] = *p {
            let t = f(i16::from_le_bytes([t0, t1])) / 100.0;
            return govee(
                t,
                f(u16::from_le_bytes([h0, h1])) / 100.0,
                battery,
                "Govee H5074",
            );
        }
        if let [0x00, a, b, c, battery, ..] = *p
            && matches!(p.len(), 6 | 7)
        {
            let (temp, hum) = govee_packed([a, b, c]);
            return govee(temp, hum, battery & 0x7F, "Govee H507x/H51xx");
        }
    }
    if let Some(p) = adv.mfg(GOVEE_H5179_KEY)
        && p.len() >= 9
    {
        let t = f(i16le(p, 4)?) / 100.0;
        return govee(t, f(u16le(p, 6)?) / 100.0, *p.get(8)?, "Govee H5179");
    }
    if let Some(p) = adv.mfg(0x0001)
        && let Some(name) = adv.name()
        && (name.starts_with("GVH51") || name.starts_with("Govee_H51"))
        && p.len() >= 6
    {
        let (temp, hum) = govee_packed(arr(p, 2)?);
        return govee(temp, hum, p.get(5)? & 0x7F, "Govee H51xx");
    }
    None
}

// --- Qingping (service data 0xFDCD) ----------------------------------------------------------

fn decode_qingping(data: &[u8]) -> Option<Block> {
    if data.len() < 10 {
        return None;
    }
    let (mut temp, mut hum, mut rows): (Option<f64>, Option<f64>, Rows) = (None, None, Vec::new());
    let mut rest = data.get(8..)?;
    while let [tag, len, tail @ ..] = rest {
        let Some((value, after)) = tail.split_at_checked(usize::from(*len)) else {
            break;
        };
        rest = after;
        match (*tag, value.len()) {
            (0x01, 4) => {
                temp = Some(f(i16le(value, 0)?) / 10.0);
                hum = Some(f(u16le(value, 2)?) / 10.0);
            }
            (0x02, 1) => rows.push(("Battery", pct(value.first().map(|b| f(*b))))),
            (0x07, 2) => {
                let hpa = f(u16le(value, 0)?) / 10.0;
                rows.push(("Pressure", Some(format!("{hpa:.1} hPa"))));
            }
            (0x12, 4) => {
                rows.push(("PM2.5", Some(format!("{} µg/m³", u16le(value, 0)?))));
                rows.push(("PM10", Some(format!("{} µg/m³", u16le(value, 2)?))));
            }
            (0x13, 2) => rows.push(("CO2", Some(format!("{} ppm", u16le(value, 0)?)))),
            _ => {}
        }
    }
    if temp.is_none() && rows.is_empty() || !sane(temp, hum) {
        return None;
    }
    let co2 = rows
        .iter()
        .find(|(label, _)| *label == "CO2")
        .and_then(|(_, value)| value.clone());
    let mut out: Rows = vec![("Temperature", celsius(temp)), ("Humidity", pct(hum))];
    out.extend(rows);
    Some(block(
        "Qingping sensor",
        out,
        chip(temp, hum, co2),
        Some("Qingping".into()),
    ))
}

// --- SwitchBot (service data 0xFD3D / 0x0D00, manufacturer 0x0969) ---------------------------

fn switchbot_temp(dec: u8, whole: u8) -> f64 {
    let t = f(whole & 0x7F) + f(dec & 0x0F) / 10.0;
    if whole & 0x80 != 0 { t } else { -t }
}

fn decode_switchbot(sd: &[u8], mfg: Option<&[u8]>) -> Option<Block> {
    let [kind, _, battery, ..] = *sd else {
        return None;
    };
    let (kind, battery) = (kind & 0x7F, battery & 0x7F);
    let meter = |temp, hum: u8, model: &str| {
        climate(Climate {
            title: "SwitchBot meter",
            temp,
            hum: Some(f(hum & 0x7F)),
            battery: Some(f(battery)),
            volt: None,
            model: model.to_owned(),
        })
    };
    match kind {
        0x54 | 0x69 if sd.len() >= 6 => {
            let [_, _, _, dec, whole, hum, ..] = *sd else {
                return None;
            };
            meter(switchbot_temp(dec, whole), hum, "SwitchBot Meter")
        }
        0x77 | 0x34 if mfg.is_some_and(|m| m.len() >= 11) => {
            let [dec, whole, hum] = arr(mfg?, 8)?;
            let model = if kind == 0x77 {
                "SwitchBot Outdoor Meter"
            } else {
                "SwitchBot Meter Pro"
            };
            meter(switchbot_temp(dec, whole), hum, model)
        }
        0x64 => Some(block(
            "SwitchBot contact sensor",
            vec![("Battery", pct(Some(f(battery))))],
            None,
            Some("SwitchBot Contact Sensor".into()),
        )),
        0x73 => Some(block(
            "SwitchBot motion sensor",
            vec![("Battery", pct(Some(f(battery))))],
            None,
            Some("SwitchBot Motion Sensor".into()),
        )),
        _ => None,
    }
}

// --- Inkbird IBS-TH and ThermoPro TP35x (the "company id" is the reading) ---------------------

fn decode_inkbird(adv: &Advert<'_>) -> Option<Block> {
    let name = adv.name()?;
    let sps = name == "sps";
    if !(sps || name == "tps") {
        return None;
    }
    let [(key, p)] = *adv.manufacturer_data else {
        return None;
    };
    if p.len() < 7 {
        return None;
    }
    let temp = f(i16::from_le_bytes(key.to_le_bytes())) / 100.0;
    let hum = f(u16le(p, 0)?) / 100.0;
    climate(Climate {
        title: "Inkbird thermometer",
        temp,
        hum: sps.then_some(hum),
        battery: Some(f(*p.get(5)?)),
        volt: None,
        model: if sps {
            "Inkbird IBS-TH1"
        } else {
            "Inkbird IBS-TH2"
        }
        .to_owned(),
    })
}

/// 2.1 `re.match(r"^TP3[5-9]\d", name)`: `\d` is any Unicode decimal digit there.
fn is_thermopro_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next() == Some('T')
        && c.next() == Some('P')
        && c.next() == Some('3')
        && c.next().is_some_and(|d| ('5'..='9').contains(&d))
        && c.next().is_some_and(is_decimal)
}

fn decode_thermopro(adv: &Advert<'_>) -> Option<Block> {
    let name = adv.name().filter(|n| is_thermopro_name(n))?;
    for &(key, p) in adv.manufacturer_data {
        let [low, high] = key.to_le_bytes();
        if low != 0xC2 {
            continue;
        }
        let [t0, hum, ..] = *p else { continue };
        // 2.1 `name.split()[0][:6]`: the first word (Python whitespace), six characters.
        let word: String = name
            .split(is_space)
            .find(|w| !w.is_empty())
            .unwrap_or("")
            .chars()
            .take(6)
            .collect();
        return climate(Climate {
            title: "ThermoPro thermometer",
            temp: f(i16::from_le_bytes([high, t0])) / 10.0,
            hum: Some(f(hum)),
            battery: None,
            volt: None,
            model: format!("ThermoPro {word}"),
        });
    }
    None
}

// --- Aranet4 (manufacturer 0x0702, with "Smart home integrations" on) ------------------------

fn decode_aranet4(p: &[u8], name: Option<&str>) -> Option<Block> {
    if !name?.starts_with("Aranet4") || p.len() < 21 {
        return None;
    }
    let co2 = u16le(p, 8)?;
    let temp = f(u16le(p, 10)?) / 20.0;
    let pressure = f(u16le(p, 12)?) / 10.0;
    let [hum, batt, status] = arr(p, 14)?;
    let (interval, ago) = (u16le(p, 17)?, u16le(p, 19)?);
    if !(1..10000).contains(&co2) || !sane(Some(temp), Some(f(hum))) {
        return None;
    }
    let level = match status {
        1 => "green",
        2 => "yellow",
        3 => "red",
        _ => "?",
    };
    let rows = vec![
        ("CO2", Some(format!("{co2} ppm ({level})"))),
        ("Temperature", celsius(Some(temp))),
        ("Humidity", pct(Some(f(hum)))),
        ("Pressure", Some(format!("{pressure:.1} hPa"))),
        ("Battery", pct(Some(f(batt)))),
        ("Measured", Some(format!("every {interval} s, {ago} s ago"))),
    ];
    Some(block(
        "Aranet4 air quality",
        rows,
        chip(Some(temp), Some(f(hum)), Some(format!("{co2} ppm"))),
        Some("Aranet4".into()),
    ))
}

// --- Oral-B (manufacturer 0x00DC) ------------------------------------------------------------

fn decode_oralb(p: &[u8]) -> Option<Block> {
    if p.len() < 9 {
        return None;
    }
    let state = match *p.get(3)? {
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
    let (minutes, seconds) = (*p.get(5)?, *p.get(6)?);
    let rows = vec![
        ("State", Some(state.to_owned())),
        ("Brushing time", Some(format!("{minutes}:{seconds:02}"))),
    ];
    Some(block(
        "Oral-B toothbrush",
        rows,
        (state == "brushing").then(|| state.to_owned()),
        Some("Oral-B".into()),
    ))
}

// --- Tilt hydrometer (Apple iBeacon) ---------------------------------------------------------

const TILT_UUID_TAIL: [u8; 12] = [
    0xc5, 0xb1, 0x4b, 0x44, 0xb5, 0x12, 0x13, 0x70, 0xf0, 0x2d, 0x74, 0xde,
];

/// `value`: the iBeacon TLV body (UUID 16, major 2, minor 2, tx 1).
pub(crate) fn decode_tilt(value: &[u8]) -> Option<Block> {
    if value.len() < 20
        || value.get(..3)? != [0xA4, 0x95, 0xBB]
        || value.get(4..16)? != TILT_UUID_TAIL
    {
        return None;
    }
    let colour = match *value.get(3)? {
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
    let (major, minor) = (u16be(value, 16)?, u16be(value, 18)?);
    // 2.1: (major - 32) * 5 / 9 in integers, then one true division.
    let temp = (f(major) - 32.0) * 5.0 / 9.0;
    let sg = if minor < 5000 {
        f(minor) / 1000.0
    } else {
        f(minor) / 10000.0
    };
    Some(block(
        format!("Tilt hydrometer ({colour})"),
        vec![
            ("Temperature", celsius(Some(temp))),
            ("Gravity", Some(format!("{sg:.3}"))),
        ],
        Some(format!("SG {sg:.3} · {temp:.1} °C")),
        Some("Tilt".into()),
    ))
}
