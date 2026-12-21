//! One complete Flint generation. The selector changes only after the two inactive
//! files have landed. Maps belong to one index and a particular removable card.
use super::{adler32, Index, Key, Mood, MAX_BYTES};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Read,
    path::Path,
};

const MAX_MAP: usize = 8 << 20;
fn read(path: &Path, max: usize) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= max).then_some(data)
}

#[derive(Default)]
pub struct Library {
    raw: Vec<u8>,
    ids: HashMap<Key, i64>,
    keys: HashMap<i64, Key>,
    lists: [Vec<i64>; 6],
    pub card_missing: bool,
    pub fallback: bool,
}

pub fn count(n: usize) -> usize {
    (n / 10).max(10).min(n)
}

impl Library {
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    pub fn contains(&self, id: i64) -> bool {
        self.keys.contains_key(&id)
    }
    pub fn songs(&self, mood: Mood) -> &[i64] {
        &self.lists[mood as usize]
    }
    pub fn similar(&self, id: i64) -> Vec<i64> {
        let Some(&seed) = self.keys.get(&id) else {
            return vec![];
        };
        // Validated when this generation opened. No filesystem access per query.
        let Some(index) = Index::parse(&self.raw) else {
            return vec![];
        };
        index
            .similar(seed, 10, |k| self.ids.contains_key(k))
            .iter()
            .map(|k| self.ids[k])
            .collect()
    }

    /// Resolve every matching location against this scan. Keep duplicate copies as
    /// valid seeds but only the first playable copy in a result.
    pub fn load(
        internal: &Path,
        sd: &Path,
        lookup: impl Fn(bool, &str, u64) -> Option<i64>,
    ) -> Option<Self> {
        let home = internal.join("cinder_moods");
        let active = read(&home.join("current"), 1)?;
        let slots = match active.as_slice() {
            b"a" => ["a", "b"],
            b"b" => ["b", "a"],
            _ => return None,
        };
        let card = read(&sd.join("cinder_moods.id"), 32);
        for (i, slot) in slots.into_iter().enumerate() {
            let Some(raw) = read(&home.join(format!("{slot}.mood")), MAX_BYTES) else {
                continue;
            };
            let Some(map) = read(&home.join(format!("{slot}.map")), MAX_MAP) else {
                continue;
            };
            if let Some(mut lib) = Self::open(raw, &map, card.as_deref(), &lookup) {
                lib.fallback = i != 0;
                return Some(lib);
            }
        }
        None
    }

    fn open(
        raw: Vec<u8>,
        map: &[u8],
        card: Option<&[u8]>,
        lookup: impl Fn(bool, &str, u64) -> Option<i64>,
    ) -> Option<Self> {
        let index = Index::parse(&raw)?;
        let (header, body) = std::str::from_utf8(map).ok()?.split_once('\n')?;
        let mut fields = header.split('\t');
        let version = fields.next()?;
        let sum = fields.next()?.parse::<u32>().ok()?;
        let token = fields.next()?;
        let check = fields.next()?.parse::<u32>().ok()?;
        if version != "CMAP001"
            || fields.next().is_some()
            || sum != adler32(&raw)
            || check != adler32(body.as_bytes())
            || (token != "-"
                && (token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit())))
        {
            return None;
        }
        let card_missing = token != "-" && card != Some(token.as_bytes());
        let mut ids = HashMap::new();
        let mut keys = HashMap::new();
        let mut paths = HashSet::new();
        let mut selected = BTreeMap::new();
        for line in body.lines() {
            let mut fields = line.split('\t');
            let hex = fields.next()?;
            if hex.len() != 32 || !hex.is_ascii() {
                return None;
            }
            let mut key = [0u8; 16];
            for (i, b) in key.iter_mut().enumerate() {
                *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?
            }
            if index.rows.binary_search_by_key(&key, super::key).is_err() {
                return None;
            }
            let ext = match fields.next()? {
                "0" => false,
                "1" if token != "-" => true,
                _ => return None,
            };
            let size = fields.next()?.parse::<u64>().ok()?;
            let name = fields.next()?;
            if fields.next().is_some()
                || size == 0
                || name.contains(['\0', '\r', ':', '\\'])
                || name.split('/').any(|p| matches!(p, "" | "." | ".."))
                || !paths.insert((ext, name))
            {
                return None;
            }
            if ext && card_missing {
                continue;
            }
            if let Some(id) = lookup(ext, name, size) {
                if keys.insert(id, key).is_some() {
                    return None;
                }
                let candidate = (ext, name, id);
                let best = selected.entry(key).or_insert(candidate);
                *best = (*best).min(candidate);
            }
        }
        if paths.is_empty() {
            return None;
        }
        for (k, (_, _, id)) in selected {
            ids.insert(k, id);
        }
        let lists = Mood::ALL.map(|m| {
            index
                .for_mood(m, count(ids.len()), |k| ids.contains_key(k))
                .iter()
                .map(|k| ids[k])
                .collect()
        });
        Some(Self {
            raw,
            ids,
            keys,
            lists,
            card_missing,
            fallback: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn valid_generation_missing_card_duplicates_and_bad_publication() {
        let root = std::env::temp_dir().join(format!("cinder-moods-{}", std::process::id()));
        let home = root.join("cinder_moods");
        fs::create_dir_all(&home).unwrap();
        let mut raw = super::super::VERSION.to_vec();
        let mut body = vec![];
        let mut lines = String::new();
        for i in 1..=5153u32 {
            let key = u128::from(i).to_be_bytes();
            body.extend(key);
            body.extend((i as i16).to_le_bytes());
            body.extend([0; 10]);
            body.push(127);
            body.extend([0; 127]);
            lines += &format!("{i:032x}\t{}\t10\t{i}\n", i % 2);
        }
        lines += &format!("{:032x}\t0\t10\t9999\n", 1);
        raw.extend(5153u32.to_le_bytes());
        raw.extend(adler32(&body).to_le_bytes());
        raw.extend(body);
        let marker = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let map = |s: &str| {
            format!(
                "CMAP001\t{}\t{marker}\t{}\n{s}",
                adler32(&raw),
                adler32(s.as_bytes())
            )
        };
        fs::write(home.join("current"), b"a").unwrap();
        fs::write(home.join("a.mood"), &raw).unwrap();
        fs::write(home.join("a.map"), map(&lines)).unwrap();
        fs::write(root.join("cinder_moods.id"), marker).unwrap();
        let load = |offset: i64| {
            Library::load(&root, &root, |_, p, n| {
                assert_eq!(n, 10);
                Some(p.parse::<i64>().ok()? + offset)
            })
        };
        let first = load(0).unwrap();
        assert_eq!(first.len(), 5153);
        assert_eq!(first.songs(Mood::Calm).len(), 515);
        assert_eq!(first.songs(Mood::Calm)[0], 5153);
        assert_eq!(first.similar(1), first.similar(9999));
        assert!(!first.similar(9999).contains(&1));
        assert_eq!(load(1).unwrap().songs(Mood::Calm)[0], 5154);
        fs::write(root.join("cinder_moods.id"), "other").unwrap();
        let without = load(0).unwrap();
        assert!(without.card_missing);
        assert_eq!(without.len(), 2577);
        assert!(without.contains(9999) && !without.contains(1));
        fs::write(home.join("b.mood"), &raw).unwrap();
        fs::write(
            home.join("b.map"),
            map(&format!("{:032x}\t0\t10\t../escape\n", 1)),
        )
        .unwrap();
        fs::write(home.join("current"), b"b").unwrap();
        assert!(load(0).unwrap().fallback);
        fs::write(home.join("a.mood"), b"partial").unwrap();
        assert!(load(0).is_none());
        fs::remove_dir_all(root).unwrap();
        assert_eq!([0, 7, 15, 384, 5153].map(count), [0, 7, 10, 38, 515]);
    }
}
