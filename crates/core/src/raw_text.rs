//! [`RawText`]: names, values and paths as the bytes they really are (spec §5).

use std::borrow::Cow;
use std::fmt;

use serde::de::{self, Deserializer};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

/// Bytes that are usually text, but aren't guaranteed to be.
///
/// Environment variables on Linux are arbitrary bytes (no NUL, no `=` in names), so
/// valid UTF-8 can't be assumed. `RawText` keeps the bytes exactly as found and gives
/// text out on request: [`RawText::to_str`] when they are valid UTF-8,
/// [`RawText::to_string_lossy`] for display either way.
///
/// In JSON it is a plain string when the bytes are valid UTF-8, otherwise
/// `{"hex": "…"}`, so the common case stays readable and the rare one survives a
/// round trip.
//
// A "newtype": a struct with one unnamed field. It costs nothing at run time (it is
// exactly a `Vec<u8>`), but the compiler treats it as its own type, so a value can't
// be mixed up with any other bytes, and we choose which methods it has.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RawText(Vec<u8>);

impl RawText {
    /// The bytes, borrowed.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The bytes, taken out of the `RawText` (no copy: `self` is consumed).
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// The text, if the bytes are valid UTF-8.
    pub fn to_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    /// The text for display: invalid UTF-8 sequences become `�`.
    ///
    /// Returns a `Cow` ("clone on write"): borrowed when the bytes are already valid
    /// UTF-8, so the common case copies nothing; owned only when a fix was needed.
    pub fn to_string_lossy(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<Vec<u8>> for RawText {
    fn from(bytes: Vec<u8>) -> Self {
        RawText(bytes)
    }
}

impl From<&[u8]> for RawText {
    fn from(bytes: &[u8]) -> Self {
        RawText(bytes.to_vec())
    }
}

impl From<String> for RawText {
    fn from(text: String) -> Self {
        RawText(text.into_bytes())
    }
}

impl From<&str> for RawText {
    fn from(text: &str) -> Self {
        RawText(text.as_bytes().to_vec())
    }
}

/// Shown like a string literal when the bytes are UTF-8, else as `hex:…`, so test
/// failures stay readable.
impl fmt::Debug for RawText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.to_str() {
            Some(text) => fmt::Debug::fmt(text, f),
            None => write!(f, "hex:{}", hex_encode(&self.0)),
        }
    }
}

impl Serialize for RawText {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.to_str() {
            Some(text) => serializer.serialize_str(text),
            None => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("hex", &hex_encode(&self.0))?;
                map.end()
            }
        }
    }
}

/// The two JSON forms a `RawText` can take, for reading it back.
///
/// `untagged` means serde tries each variant in turn and keeps the first that fits:
/// a JSON string is `Text`, an object with only a `hex` field is `Hex`.
#[derive(Deserialize)]
#[serde(untagged)]
enum Wire {
    Text(String),
    Hex(HexForm),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HexForm {
    hex: String,
}

impl<'de> Deserialize<'de> for RawText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Wire::deserialize(deserializer)? {
            Wire::Text(text) => Ok(RawText::from(text)),
            Wire::Hex(HexForm { hex }) => hex_decode(&hex)
                .map(RawText)
                .ok_or_else(|| de::Error::custom("`hex` must be pairs of hex digits")),
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// `None` if the length is odd or a character isn't a hex digit.
fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    // `as_chunks` splits the bytes into fixed-size arrays `[u8; 2]`, plus whatever is
    // left over: anything left over means an odd length.
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    // Collecting an iterator of `Option<u8>` into `Option<Vec<u8>>` stops at the first
    // `None` and returns `None`: the `?` inside the closure feeds that.
    pairs
        .iter()
        .map(|&[high, low]| {
            let high = char::from(high).to_digit(16)?;
            let low = char::from(low).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes that are not valid UTF-8 (0xff never appears in UTF-8).
    fn not_utf8() -> RawText {
        RawText::from(&b"caf\xe9 \xff"[..])
    }

    #[test]
    fn utf8_text_reads_back_as_str() {
        let text = RawText::from("/usr/bin:/bin");
        assert_eq!(text.to_str(), Some("/usr/bin:/bin"));
        assert_eq!(text.to_string_lossy(), "/usr/bin:/bin");
    }

    #[test]
    fn non_utf8_keeps_its_bytes_and_displays_lossily() {
        let raw = not_utf8();
        assert_eq!(raw.to_str(), None);
        assert_eq!(raw.as_bytes(), b"caf\xe9 \xff");
        assert_eq!(raw.to_string_lossy(), "caf\u{fffd} \u{fffd}");
    }

    #[test]
    fn utf8_serialises_as_a_plain_string() {
        let json = serde_json::to_string(&RawText::from("héllo\nworld=1")).unwrap();
        assert_eq!(json, r#""héllo\nworld=1""#);
    }

    #[test]
    fn non_utf8_serialises_as_hex() {
        let json = serde_json::to_string(&not_utf8()).unwrap();
        assert_eq!(json, r#"{"hex":"636166e920ff"}"#);
    }

    #[test]
    fn awkward_values_survive_a_round_trip() {
        let values = [
            RawText::default(),
            RawText::from("a=b=c"),
            RawText::from("line one\nline two\ttab"),
            RawText::from("\u{1f980} crab"),
            not_utf8(),
            RawText::from(&[0x00, 0x80, 0xfe, 0xff][..]),
        ];
        for value in values {
            let json = serde_json::to_string(&value).unwrap();
            let back: RawText = serde_json::from_str(&json).unwrap();
            assert_eq!(back, value, "via {json}");
        }
    }

    #[test]
    fn hex_reads_either_case() {
        let back: RawText = serde_json::from_str(r#"{"hex":"FFfe"}"#).unwrap();
        assert_eq!(back.as_bytes(), &[0xff, 0xfe]);
    }

    #[test]
    fn bad_hex_is_refused() {
        for json in [
            r#"{"hex":"abc"}"#,
            r#"{"hex":"zz"}"#,
            r#"{"hex":"ab","other":1}"#,
            r#"{"text":"ab"}"#,
            "42",
        ] {
            assert!(serde_json::from_str::<RawText>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn debug_shows_text_or_hex() {
        assert_eq!(format!("{:?}", RawText::from("a\"b")), r#""a\"b""#);
        assert_eq!(format!("{:?}", not_utf8()), "hex:636166e920ff");
    }
}
