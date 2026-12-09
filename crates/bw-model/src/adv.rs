//! Live state decoded from an advertisement, as shown on Device Details.

use serde::Serialize;

/// One decoded block: a sensor reading, a tracker state, a beacon.
///
/// The JSON shape is the 2.1 API's (`advdecode.py`), so the UI and stored data stay
/// compatible: optional fields are omitted, and `alert` is present only with `chip`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AdvBlock {
    /// Short id: `bthome`, `find_hub`, `sensor`, ...
    pub kind: &'static str,
    /// Heading on Device Details.
    pub title: String,
    /// `[label, value]` pairs in display order.
    pub rows: Vec<[String; 2]>,
    /// Short text for the live row, with whether it deserves attention.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub chip: Option<Chip>,
    /// Whether a tracker says it is away from its owner; `None` when the format does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separated: Option<bool>,
    /// A stable id that survives address rotation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_id: Option<String>,
    /// A name worth using when the device has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Sensor model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Apple Find My short form: often a tag near its owner (not certain).
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub near_owner_hint: bool,
}

/// The live-row chip of a block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Chip {
    /// Chip text, e.g. `Door open`.
    #[serde(rename = "chip")]
    pub text: String,
    /// True when the chip is worth drawing attention to.
    pub alert: bool,
}

impl AdvBlock {
    /// A block with no chip and no optional fields.
    #[must_use]
    pub fn new(kind: &'static str, title: impl Into<String>, rows: Vec<[String; 2]>) -> Self {
        Self {
            kind,
            title: title.into(),
            rows,
            chip: None,
            separated: None,
            tag_id: None,
            name: None,
            model: None,
            near_owner_hint: false,
        }
    }

    /// Sets the chip; an empty text means no chip, as in 2.1.
    #[must_use]
    pub fn with_chip(mut self, text: Option<String>, alert: bool) -> Self {
        self.chip = text
            .filter(|t| !t.is_empty())
            .map(|text| Chip { text, alert });
        self
    }
}

/// True if any block says the tracker is away from its owner, false if one says it is with
/// its owner, `None` if nothing says.
#[must_use]
pub fn separated_state(blocks: &[AdvBlock]) -> Option<bool> {
    if blocks.iter().any(|b| b.separated == Some(true)) {
        Some(true)
    } else if blocks.iter().any(|b| b.separated == Some(false)) {
        Some(false)
    } else {
        None
    }
}

/// The first non-empty name any block offers.
#[must_use]
pub fn name_hint(blocks: &[AdvBlock]) -> Option<&str> {
    blocks
        .iter()
        .find_map(|b| b.name.as_deref().filter(|n| !n.is_empty()))
}

/// The first non-empty stable tag id any block offers.
#[must_use]
pub fn tag_id(blocks: &[AdvBlock]) -> Option<&str> {
    blocks
        .iter()
        .find_map(|b| b.tag_id.as_deref().filter(|n| !n.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(separated: Option<bool>, name: Option<&str>) -> AdvBlock {
        let mut b = AdvBlock::new("x", "X", vec![]);
        b.separated = separated;
        b.name = name.map(str::to_owned);
        b.tag_id = name.map(|n| format!("tag:{n}"));
        b
    }

    #[test]
    fn separated_prefers_true_then_false() {
        assert_eq!(separated_state(&[]), None);
        assert_eq!(
            separated_state(&[block(Some(false), None), block(Some(true), None)]),
            Some(true)
        );
        assert_eq!(
            separated_state(&[block(None, None), block(Some(false), None)]),
            Some(false)
        );
    }

    #[test]
    fn hints_take_first_non_empty() {
        let blocks = [
            block(None, Some("")),
            block(None, Some("a")),
            block(None, Some("b")),
        ];
        assert_eq!(name_hint(&blocks), Some("a"));
        assert_eq!(tag_id(&blocks), Some("tag:"));
        assert_eq!(name_hint(&[]), None);
    }

    #[test]
    fn empty_chip_text_means_no_chip() {
        assert_eq!(
            AdvBlock::new("x", "X", vec![])
                .with_chip(Some(String::new()), true)
                .chip,
            None
        );
    }
}
