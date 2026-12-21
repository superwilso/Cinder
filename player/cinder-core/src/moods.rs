//! Pilot offline index for mood mixes and nearest songs. Parse and query on a worker.
//! No model, audio decoding, media paths or library mutation in this reader.
//! See docs/PLAN_v0.5.md for the experimental file format.

use std::cmp::Ordering;
pub mod transfer;

/// First 16 bytes of SHA-256 over Flint's content key, independent of path and scan order.
pub type Key = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Mood {
    Calm,
    Focus,
    Uplifting,
    Energetic,
    Melancholy,
    Dance,
}

impl Mood {
    pub const ALL: [Self; 6] = [
        Self::Calm,
        Self::Focus,
        Self::Uplifting,
        Self::Energetic,
        Self::Melancholy,
        Self::Dance,
    ];
}

const HEADER: usize = 24;
const VERSION: &[u8; 16] = b"CMOOD001VE12P001";
const VECTOR: usize = 16 + 2 * Mood::ALL.len();
type Row = [u8; VECTOR + 128];
const MAX_ROWS: usize = 32_768;
pub const MAX_BYTES: usize = HEADER + MAX_ROWS * size_of::<Row>();

fn key(row: &Row) -> Key {
    row[..16].try_into().unwrap()
}

fn score(row: &Row, mood: Mood) -> i16 {
    let i = 16 + 2 * mood as usize;
    i16::from_le_bytes([row[i], row[i + 1]])
}

// Detect partial or corrupted transfers. Same checksum as zlib.adler32.
fn adler32(body: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in body {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

pub struct Index<'a> {
    rows: &'a [Row],
}

impl<'a> Index<'a> {
    /// Treat an unknown model/preset revision or a malformed file as absent.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES || bytes.get(..16)? != VERSION {
            return None;
        }
        let body = bytes.get(HEADER..)?;
        let (rows, rest) = body.as_chunks::<{ size_of::<Row>() }>();
        let count = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
        if !rest.is_empty()
            || rows.len() != count as usize
            || adler32(body).to_le_bytes() != bytes[20..24]
        {
            return None;
        }
        let mut previous = [0; 16];
        for row in rows {
            let vector = &row[VECTOR..];
            if key(row) <= previous
                || Mood::ALL.iter().any(|&m| score(row, m) == i16::MIN)
                || vector.contains(&128)
                || !vector.iter().any(|&b| (b as i8).unsigned_abs() == 127)
            {
                return None;
            }
            previous = key(row);
        }
        Some(Self { rows })
    }

    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.rows.iter().map(key)
    }

    /// Each mood has its own ranking. A song can appear in several mixes.
    pub fn for_mood(&self, mood: Mood, limit: usize, available: impl Fn(&Key) -> bool) -> Vec<Key> {
        self.rank(limit, available, |row| f64::from(score(row, mood)))
    }

    pub fn similar(&self, seed: Key, limit: usize, available: impl Fn(&Key) -> bool) -> Vec<Key> {
        let Ok(i) = self.rows.binary_search_by_key(&seed, key) else {
            return Vec::new();
        };
        if !available(&seed) {
            return Vec::new();
        }
        let query = &self.rows[i][VECTOR..];
        self.rank(
            limit,
            |k| *k != seed && available(k),
            |row| {
                // Signed bytes. The seed norm is constant and cancels when comparing candidates.
                let (mut dot, mut norm) = (0, 0);
                for (&q, &x) in query.iter().zip(&row[VECTOR..]) {
                    let x = i32::from(x as i8);
                    dot += i32::from(q as i8) * x;
                    norm += x * x;
                }
                f64::from(dot) / f64::from(norm).sqrt()
            },
        )
    }

    fn rank(
        &self,
        limit: usize,
        available: impl Fn(&Key) -> bool,
        value: impl Fn(&Row) -> f64,
    ) -> Vec<Key> {
        if limit == 0 {
            return Vec::new();
        }
        // Row order already breaks ties by key, even after a rescan.
        let mut hits: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| available(&key(row)))
            .map(|(i, row)| (value(row), i))
            .collect();
        let best = |a: &(f64, usize), b: &(f64, usize)| -> Ordering {
            b.0.total_cmp(&a.0).then(a.1.cmp(&b.1))
        };
        if hits.len() > limit {
            hits.select_nth_unstable_by(limit, best);
            hits.truncate(limit);
        }
        hits.sort_unstable_by(best);
        hits.into_iter().map(|(_, i)| key(&self.rows[i])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u8, calm: i16, x: i8, y: i8) -> Row {
        let mut r = [0; size_of::<Row>()];
        r[..16].fill(id);
        r[16..18].copy_from_slice(&calm.to_le_bytes());
        r[26..28].copy_from_slice(&(-calm).to_le_bytes());
        r[VECTOR] = x as u8;
        r[VECTOR + 1] = y as u8;
        r
    }

    fn file(rows: &[Row]) -> Vec<u8> {
        let mut bytes = VERSION.to_vec();
        bytes.extend((rows.len() as u32).to_le_bytes());
        bytes.extend(adler32(rows.as_flattened()).to_le_bytes());
        bytes.extend(rows.as_flattened());
        bytes
    }

    #[test]
    fn independent_scores_ties_and_removed_tracks() {
        let bytes = file(&[row(1, -300, 127, 0), row(2, 1, 127, 0), row(3, 1, 127, 0)]);
        let index = Index::parse(&bytes).unwrap();
        assert_eq!(index.for_mood(Mood::Calm, 1, |_| true), [[2; 16]]);
        assert_eq!(
            index.for_mood(Mood::Calm, 2, |k| k[0] != 2),
            [[3; 16], [1; 16]]
        );
        assert_eq!(
            index.for_mood(Mood::Dance, usize::MAX, |_| true),
            [[1; 16], [2; 16], [3; 16]]
        );
        assert!(index.for_mood(Mood::Dance, 0, |_| true).is_empty());
    }

    #[test]
    fn signed_cosine_excludes_seed_and_normalises_length() {
        let bytes = file(&[
            row(1, 0, -127, 0),
            row(2, 0, -127, 127),
            row(3, 0, -127, 1),
            row(4, 0, 127, 0),
        ]);
        let index = Index::parse(&bytes).unwrap();
        assert_eq!(
            index.similar([1; 16], 5, |_| true),
            [[3; 16], [2; 16], [4; 16]]
        );
        assert_eq!(index.similar([1; 16], 1, |k| k[0] != 3), [[2; 16]]);
        assert!(index.similar([1; 16], 5, |k| k[0] != 1).is_empty());
        assert!(index.similar([5; 16], 5, |_| true).is_empty());
    }

    #[test]
    fn rejects_unknown_corrupt_or_ambiguous_data() {
        let r = row(1, 0, 127, 0);
        let bytes = file(&[r]);
        for end in 0..bytes.len() {
            assert!(Index::parse(&bytes[..end]).is_none());
        }
        for i in [0, 8, 16, 20, VECTOR + HEADER] {
            let mut damaged = bytes.clone();
            damaged[i] ^= 1;
            assert!(Index::parse(&damaged).is_none());
        }
        for invalid in [
            file(&[r, r]),
            file(&[row(2, 0, 127, 0), r]),
            file(&[row(0, 0, 127, 0)]),
            file(&[row(1, 0, 0, 0)]),
            file(&[row(1, 0, -128, 127)]),
        ] {
            assert!(Index::parse(&invalid).is_none());
        }
        let mut bad_score = r;
        bad_score[20..22].copy_from_slice(&i16::MIN.to_le_bytes());
        assert!(Index::parse(&file(&[bad_score])).is_none());
        assert_eq!(Index::parse(&file(&[])).unwrap().keys().count(), 0);
    }
}
