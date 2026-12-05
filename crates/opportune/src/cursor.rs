//! Opaque pagination cursors: the resume point a truncated search hands back.
//!
//! A cursor names where a search continues, not which page it is on. It carries
//! one instant — the first start the next page may offer, or the minute after a
//! page's last offer — so a search resumes from the same candidate list with the
//! same window-wide answer, and a booking made or cancelled between pages changes
//! which offers come back rather than shifting later pages.
//!
//! The token is unladen: unpadded RFC 4648 §5 `base64url` over the canonical
//! ASCII payload `v1:<from_minutes>`, where the minutes count from the Unix epoch
//! exactly as [`Instant::minutes`] does. It holds no participant or rule
//! identifiers and no operator metadata, so a response may publish it. The same
//! resume point always encodes to the same token.
//!
//! Decoding is fail-closed. The length is checked before any allocation, only the
//! `base64url` alphabet and a whole quantum are accepted, unused trailing bits
//! must be zero, the payload must be canonical UTF-8 with the `v1:` prefix and a
//! canonical decimal instant inside the supported range, and the decoded value
//! must encode back to the token it came from. Anything else is rejected rather
//! than guessed at, so a caller cannot smuggle a different resume point through a
//! non-canonical spelling.

use crate::time::Instant;

/// The longest cursor a request may carry, in bytes.
///
/// A canonical token for the widest supported instant is 15 bytes; the ceiling
/// leaves room for a future version while keeping the decode buffer fixed, and
/// is enforced before anything is allocated or decoded.
pub(crate) const MAX_CURSOR_LEN: usize = 64;

/// The version prefix every payload carries. A token naming any other version is
/// rejected, so a future encoding cannot be read as this one.
const VERSION_PREFIX: &str = "v1:";

/// The RFC 4648 §5 alphabet, unpadded.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The most bytes a token of `max_cursor_len` symbols can decode to, sized to
/// whole 4-symbol quanta so every length up to the ceiling fits the buffer.
const fn max_payload_len(max_cursor_len: usize) -> usize {
    max_cursor_len.div_ceil(4) * 3
}

/// The most bytes a token at [`MAX_CURSOR_LEN`] can decode to.
const MAX_PAYLOAD_LEN: usize = max_payload_len(MAX_CURSOR_LEN);

/// Encodes `from` as the cursor a search resumes from.
#[must_use]
pub(crate) fn encode(from: Instant) -> String {
    encode_payload(&format!("{VERSION_PREFIX}{}", from.minutes()))
}

/// Decodes the resume point `token` names, rejecting every non-canonical spelling.
///
/// # Errors
/// Returns a [`CursorError`] naming why the token cannot be read: it is empty or
/// oversized, is not unpadded `base64url`, does not decode to canonical text, does
/// not carry the `v1:` prefix, does not name a canonical instant inside the
/// supported range, or is not the canonical encoding of the instant it names.
pub(crate) fn decode(token: &str) -> Result<Instant, CursorError> {
    // Bounded before anything is allocated or decoded: a caller-supplied string is
    // untrusted input, and the decode buffer is sized for the ceiling.
    if token.is_empty() {
        return Err(CursorError::Empty);
    }
    if token.len() > MAX_CURSOR_LEN {
        return Err(CursorError::TooLong);
    }
    let values = token
        .as_bytes()
        .iter()
        .map(|&byte| base64_value(byte))
        .collect::<Option<Vec<u8>>>()
        .ok_or(CursorError::NotBase64Url)?;

    let mut payload = [0_u8; MAX_PAYLOAD_LEN];
    let mut len = 0;
    let mut index = 0;
    // Every quantum but a final short one carries three bytes. A lone trailing
    // symbol cannot complete a byte and is rejected after the loop.
    while index + 1 < values.len() {
        let first = values[index];
        let second = values[index + 1];
        payload[len] = (first << 2) | (second >> 4);
        len += 1;
        match values.len() - index {
            2 => {
                // The last quantum of a one-byte payload: four bits are unused.
                if second & 0x0f != 0 {
                    return Err(CursorError::TrailingBits);
                }
            }
            3 => {
                let third = values[index + 2];
                payload[len] = ((second & 0x0f) << 4) | (third >> 2);
                len += 1;
                // The last quantum of a two-byte payload leaves two bits unused.
                if third & 0x03 != 0 {
                    return Err(CursorError::TrailingBits);
                }
            }
            _ => {
                let third = values[index + 2];
                let fourth = values[index + 3];
                payload[len] = ((second & 0x0f) << 4) | (third >> 2);
                len += 1;
                payload[len] = ((third & 0x03) << 6) | fourth;
                len += 1;
            }
        }
        index += 4;
    }
    if index < values.len() {
        return Err(CursorError::TruncatedQuantum);
    }

    let text = core::str::from_utf8(&payload[..len]).map_err(|_| CursorError::NotUtf8)?;
    let Some(minutes) = text.strip_prefix(VERSION_PREFIX) else {
        return Err(CursorError::UnknownVersion);
    };
    if !is_canonical_decimal(minutes) {
        return Err(CursorError::NotCanonical);
    }
    let minutes = minutes
        .parse::<i64>()
        .map_err(|_| CursorError::OutOfRange)?;
    let from = Instant::from_minutes(minutes).map_err(|_| CursorError::OutOfRange)?;
    // The authority on canonicality: a spelling that decodes but does not encode
    // back to the same token would let one resume point travel as two cursors.
    if encode(from) != token {
        return Err(CursorError::NotCanonical);
    }
    Ok(from)
}

/// Encodes `payload` as unpadded `base64url`.
fn encode_payload(payload: &str) -> String {
    let mut token = String::with_capacity(payload.len().div_ceil(3) * 4);
    for quantum in payload.as_bytes().chunks(3) {
        let first = quantum[0];
        let second = quantum.get(1).copied().unwrap_or(0);
        let third = quantum.get(2).copied().unwrap_or(0);
        let packed = (u32::from(first) << 16) | (u32::from(second) << 8) | u32::from(third);
        // Three bytes are 18 bits, read six at a time; a partial final quantum
        // emits only the symbols its bits cover, with no padding.
        token.push(char::from(ALPHABET[(packed >> 18) as usize & 0x3f]));
        token.push(char::from(ALPHABET[(packed >> 12) as usize & 0x3f]));
        if quantum.len() > 1 {
            token.push(char::from(ALPHABET[(packed >> 6) as usize & 0x3f]));
        }
        if quantum.len() > 2 {
            token.push(char::from(ALPHABET[packed as usize & 0x3f]));
        }
    }
    token
}

/// The six-bit value of one `base64url` symbol, or `None` for any other byte —
/// including the `=` padding of the padded encoding and every non-ASCII byte.
const fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

/// Whether `digits` is the canonical decimal spelling of a non-negative integer:
/// at least one digit, no sign, and no leading zero.
const fn is_canonical_decimal(digits: &str) -> bool {
    let bytes = digits.as_bytes();
    if bytes.is_empty() || (bytes.len() > 1 && bytes[0] == b'0') {
        return false;
    }
    let mut position = 0;
    while position < bytes.len() {
        if !bytes[position].is_ascii_digit() {
            return false;
        }
        position += 1;
    }
    true
}

/// Why a cursor was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CursorError {
    /// The token is empty.
    Empty,
    /// The token is longer than [`MAX_CURSOR_LEN`] bytes.
    TooLong,
    /// The token holds a byte outside the unpadded `base64url` alphabet.
    NotBase64Url,
    /// The token's length is not a whole number of `base64url` quanta.
    TruncatedQuantum,
    /// The final quantum's unused bits are not zero.
    TrailingBits,
    /// The decoded bytes are not UTF-8 text.
    NotUtf8,
    /// The text does not start with the `v1:` version prefix.
    UnknownVersion,
    /// The text's instant is not in canonical decimal form.
    NotCanonical,
    /// The text's instant lies outside the supported range.
    OutOfRange,
}

impl core::fmt::Display for CursorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let reason = match self {
            Self::Empty => "the cursor is empty",
            Self::TooLong => "the cursor is longer than the supported length",
            Self::NotBase64Url => "the cursor is not unpadded base64url",
            Self::TruncatedQuantum => "the cursor is not a whole base64url quantum",
            Self::TrailingBits => "the cursor's final quantum has non-zero trailing bits",
            Self::NotUtf8 => "the cursor does not decode to text",
            Self::UnknownVersion => "the cursor does not carry a supported version",
            Self::NotCanonical => "the cursor is not a canonical encoding",
            Self::OutOfRange => "the cursor names an instant outside the supported range",
        };
        f.write_str(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::{CursorError, MAX_CURSOR_LEN, decode, encode, encode_payload, max_payload_len};
    use crate::time::Instant;

    /// Instants on both edges of the supported range and round numbers inside it,
    /// so a round trip covers the widest payload and the narrowest one.
    fn round_trip_instants() -> Vec<Instant> {
        [
            Instant::MIN.minutes(),
            Instant::MIN.minutes() + 1,
            5_000_000,
            40_000_000,
            Instant::MAX.minutes() - 1,
            Instant::MAX.minutes(),
        ]
        .into_iter()
        .map(|minutes| Instant::from_minutes(minutes).expect("the test instant is supported"))
        .collect()
    }

    #[test]
    fn a_cursor_round_trips_every_supported_edge() {
        for instant in round_trip_instants() {
            let token = encode(instant);
            assert!(
                token.len() <= MAX_CURSOR_LEN,
                "{token} is longer than the ceiling"
            );
            assert_eq!(decode(&token), Ok(instant), "{token}");
        }
    }

    #[test]
    fn a_cursor_is_the_unpadded_base64url_of_its_versioned_payload() {
        let instant = Instant::from_minutes(40_000_000).unwrap();
        assert_eq!(encode(instant), "djE6NDAwMDAwMDA");
        assert_eq!(decode("djE6NDAwMDAwMDA"), Ok(instant));
    }

    #[test]
    fn an_instant_outside_the_supported_range_is_rejected() {
        // The epoch itself, every instant before the range, and one past its end:
        // a token naming one is rejected rather than clamped.
        let past_the_end = (Instant::MAX.minutes() + 1).to_string();
        for payload in [
            "v1:0".to_owned(),
            format!("v1:{past_the_end}"),
            "v1:9223372036854775807".to_owned(),
            "v1:99999999999999999999999".to_owned(),
        ] {
            assert_eq!(
                decode(&encode_payload(&payload)),
                Err(CursorError::OutOfRange),
                "{payload}"
            );
        }
        // A negative instant is spelled with a sign the canonical form never
        // carries, so it is rejected before the range is even consulted.
        assert_eq!(
            decode(&encode_payload("v1:-60")),
            Err(CursorError::NotCanonical)
        );
    }

    #[test]
    fn every_malformed_cursor_is_rejected() {
        let malformed = [
            (String::new(), CursorError::Empty),
            (" ".to_owned(), CursorError::NotBase64Url),
            ("djE6MTAw\nMDAwMDAwMA".to_owned(), CursorError::NotBase64Url),
            ("djE6MTAwMDAwMDAwMA==".to_owned(), CursorError::NotBase64Url),
            ("A".to_owned(), CursorError::TruncatedQuantum),
            ("AAAAA".to_owned(), CursorError::TruncatedQuantum),
            ("djE6MTAwMDAwMDAwMB".to_owned(), CursorError::TrailingBits),
            ("djF".to_owned(), CursorError::TrailingBits),
            ("_w".to_owned(), CursorError::NotUtf8),
            (encode_payload("v2:1000000000"), CursorError::UnknownVersion),
            (encode_payload("v1:+1000000000"), CursorError::NotCanonical),
            (encode_payload("v1:01000000000"), CursorError::NotCanonical),
            (encode_payload("v1:-0"), CursorError::NotCanonical),
            (encode_payload("v1:1000000000 "), CursorError::NotCanonical),
            (encode_payload("v1:"), CursorError::NotCanonical),
        ];
        for (token, expected) in malformed {
            assert_eq!(decode(&token), Err(expected), "{token:?}");
        }
    }

    #[test]
    fn a_cursor_past_the_ceiling_is_rejected_before_it_is_decoded() {
        // Ten kilobytes of valid base64url: the length guard rejects it, so
        // nothing is decoded from an attacker-sized string.
        assert_eq!(decode(&"A".repeat(10 * 1024)), Err(CursorError::TooLong));
        // The ceiling itself is decoded, which pins the guard to `>` rather than
        // `>=`; all-zero symbols carry no payload, so it fails on the version.
        assert_eq!(
            decode(&"A".repeat(MAX_CURSOR_LEN)),
            Err(CursorError::UnknownVersion)
        );
    }

    /// The bytes `decode` writes for a token of `symbols` symbols before any
    /// trailing-bit check can cut it short: three per whole quantum, plus one
    /// for a two-symbol tail and two for a three-symbol one.
    const fn decoded_writes(symbols: usize) -> usize {
        (symbols / 4) * 3 + (symbols % 4).saturating_sub(1)
    }

    #[test]
    fn the_decode_buffer_fits_every_token_length_the_ceiling_allows() {
        // Every residue mod 4 around and at the ceiling: the buffer must hold
        // what a token of that length writes, including the tails a naive
        // `len / 4 * 3` bound drops.
        for symbols in 0..=MAX_CURSOR_LEN + 3 {
            assert!(
                max_payload_len(symbols) >= decoded_writes(symbols),
                "a {symbols}-symbol token writes {} bytes but the bound is {}",
                decoded_writes(symbols),
                max_payload_len(symbols)
            );
        }
        assert_eq!(max_payload_len(MAX_CURSOR_LEN), 48);
    }

    #[test]
    fn decoding_never_writes_past_the_buffer_across_the_ceiling() {
        // All-zero symbols keep the writes flowing through every residue: each
        // length up to the ceiling is decoded without panicking, and one past
        // it is rejected by the length guard instead.
        for symbols in MAX_CURSOR_LEN - 3..=MAX_CURSOR_LEN {
            let result = decode(&"A".repeat(symbols));
            assert_ne!(result, Err(CursorError::TooLong), "{symbols} symbols");
        }
        assert_eq!(
            decode(&"A".repeat(MAX_CURSOR_LEN + 1)),
            Err(CursorError::TooLong)
        );
    }
}
