//! Wire format shared by client and server.
//!
//! Record batches (push bodies, pull responses) are frames: `length (u32 LE) · bytes`,
//! repeated. Each record is one Yjs update.

/// Largest single record accepted on the wire (same limit as the note container).
pub const MAX_RECORD: usize = 64 << 20;

pub fn encode_frames<'a>(records: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    for r in records {
        out.extend_from_slice(&(r.len() as u32).to_le_bytes());
        out.extend_from_slice(r);
    }
    out
}

pub fn decode_frames(mut buf: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let head: [u8; 4] = buf
            .get(..4)
            .ok_or("truncated frame header")?
            .try_into()
            .unwrap();
        let len = u32::from_le_bytes(head) as usize;
        if len > MAX_RECORD {
            return Err(format!("frame too large ({len} bytes)"));
        }
        let body = buf.get(4..4 + len).ok_or("truncated frame body")?;
        out.push(body.to_vec());
        buf = &buf[4 + len..];
    }
    Ok(out)
}

/// Note IDs as `mara-core` makes them: 1–32 lowercase ASCII letters/digits.
pub fn valid_note_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Usernames: 1–32 of `a-z 0-9 _ -`.
pub fn valid_user(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let recs: Vec<&[u8]> = vec![b"a", b"", b"hello"];
        assert_eq!(decode_frames(&encode_frames(recs.clone())).unwrap(), recs);
        assert!(decode_frames(&[5, 0, 0, 0, 1]).is_err());
        assert!(decode_frames(&[1, 0]).is_err());
    }
}
