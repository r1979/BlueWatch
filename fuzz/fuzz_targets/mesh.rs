//! Mesh decoders on arbitrary frames: never panic, and what they report stays within 2.1's
//! limits (text cleaned and at most 500 characters, names truncated, positions in range).
#![no_main]

use bw_decode::mesh::{
    MAX_TEXT, MeshCoreDecoder, MeshtasticDecoder, decode_lora_aprs, meshcore_advert,
    meshcore_flood_path,
};
use bw_model::{MeshMessage, MeshNode};
use libfuzzer_sys::fuzz_target;

fn check_msg(m: Option<MeshMessage>) {
    if let Some(m) = m {
        assert!(!m.text.is_empty());
        assert!(m.text.chars().count() <= MAX_TEXT + " (reaction)".len());
    }
}

fn check_node(n: Option<MeshNode>) {
    if let Some(n) = n {
        assert!(n.name.as_ref().is_none_or(|s| !s.is_empty() && s.chars().count() <= 40));
        assert!(n.lat.is_none_or(|v| (-90.0..=90.0).contains(&v)));
        assert!(n.lon.is_none_or(|v| (-180.0..=180.0).contains(&v)));
    }
}

fuzz_target!(|frames: Vec<Vec<u8>>| {
    let mut mt = MeshtasticDecoder::new(&["Test"]);
    let mut mc = MeshCoreDecoder::new(&["test"]);
    for raw in &frames {
        check_node(mt.node(raw));
        check_msg(mt.decode(raw, None, None));
        check_msg(mc.decode(raw, None, None));
        check_msg(decode_lora_aprs(raw, None, None));
        check_node(meshcore_advert(raw));
        if let Some(path) = meshcore_flood_path(raw) {
            assert!(path.len() <= 63);
        }
    }
});
