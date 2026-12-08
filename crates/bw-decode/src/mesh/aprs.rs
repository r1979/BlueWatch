//! LoRa APRS: the `<\xff\x01` prefix and then a plain TNC2 line,
//! `CALL-SSID>DEST,PATH:payload`. Amateur radio is sent in the clear.

use bw_model::{MeshMessage, MeshNetwork};

use super::clean;
use crate::py;

/// A LoRa APRS frame as a channel message, or `None`.
#[must_use]
pub fn decode_lora_aprs(raw: &[u8], rssi: Option<f64>, snr: Option<f64>) -> Option<MeshMessage> {
    if !raw.starts_with(b"<\xff\x01") || raw.len() < 10 {
        return None;
    }
    // latin-1
    let line: String = raw.get(3..)?.iter().copied().map(char::from).collect();
    let (head, payload) = py::strip(&line).split_once(':')?;
    let (call, path) = head.split_once('>')?;
    let call = py::strip(call);
    if call.is_empty()
        || call.chars().count() > 12
        || !call.chars().all(|c| c.is_alphanumeric() || c == '-')
    {
        return None;
    }
    let text = clean(payload);
    if text.is_empty() {
        return None;
    }
    let dest = py::take_chars(path.split(',').next().unwrap_or_default(), 20);
    Some(MeshMessage {
        network: MeshNetwork::Aprs,
        channel: if dest.is_empty() {
            "APRS".to_owned()
        } else {
            dest.to_owned()
        },
        channel_idx: 0,
        text,
        sender_id: Some(call.to_owned()),
        sender_name: Some(call.to_owned()),
        rssi,
        snr,
        hops: None,
        path: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tnc2_line() {
        let m = decode_lora_aprs(
            b"<\xff\x01N0CALL-9>APLRT1,WIDE1-1:!hello",
            Some(-80.0),
            None,
        );
        assert_eq!(m.as_ref().map(|m| m.channel.as_str()), Some("APLRT1"));
        assert_eq!(
            m.as_ref().and_then(|m| m.sender_id.as_deref()),
            Some("N0CALL-9")
        );
        assert!(decode_lora_aprs(b"<\xff\x01N0 CALL>X:hi", None, None).is_none());
        assert!(decode_lora_aprs(b"<\xff\x01NOCALLX:hi", None, None).is_none());
        assert_eq!(
            decode_lora_aprs(b"<\xff\x01AB>:hello", None, None).map(|m| m.channel),
            Some("APRS".into())
        );
    }
}
