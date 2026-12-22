//! Up Next and the place in the song, kept across a restart, in v0.4's two files and its format
//! (`nav.rs`, `playback_encode`): a rollback finds its list, and v0.5 finds v0.4's.

use crate::backend::Files;
use crate::queue::Queue;

pub mod paths;

/// The list, as `queue.conf` holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub list: Vec<i64>,
    pub idx: usize,
    pub unshuffled: Option<Vec<i64>>,
    pub hist: Vec<i64>,
    /// v0.4's glued pairs: v0.5 does not use them yet, and keeps them for v0.4.
    pub glue: String,
    /// The song and the ms in it, from `resume.conf`.
    pub song: i64,
    pub pos_ms: i32,
}

fn ids(v: &str) -> Vec<i64> {
    v.split(',').filter_map(|s| s.trim().parse().ok()).collect()
}

fn join(v: &[i64]) -> String {
    let words: Vec<String> = v.iter().map(|i| i.to_string()).collect();
    words.join(",")
}

pub fn parse(seq: &str, pos: &str) -> Saved {
    let mut s = Saved::default();
    for (k, v) in seq
        .lines()
        .chain(pos.lines())
        .filter_map(|l| l.split_once('='))
    {
        let v = v.trim();
        match k.trim() {
            "ctx" => s.list = ids(v),
            "idx" => s.idx = v.parse().unwrap_or(0),
            "pre" => s.unshuffled = Some(ids(v)),
            "hist" => s.hist = ids(v),
            "glue" => s.glue = v.to_string(),
            "track" => s.song = v.parse().unwrap_or(0),
            "pos" => s.pos_ms = v.parse::<i32>().unwrap_or(0).max(0),
            _ => {}
        }
    }
    s
}

pub fn encode(q: &Queue) -> String {
    let mut s = format!("ctx={}\nidx={}\n", join(&q.list), q.idx);
    if let Some(pre) = q.unshuffled() {
        s += &format!("pre={}\n", join(pre));
    }
    if !q.hist.is_empty() {
        s += &format!("hist={}\n", join(&q.hist));
    }
    if !q.glue.is_empty() {
        s += &format!("glue={}\n", q.glue);
    }
    q.file_keys.append(&mut s, &q.list, &q.hist);
    s
}

/// Second by second, so a paused player stops writing.
pub fn encode_pos(song: i64, pos_ms: i32) -> String {
    format!("track={song}\npos={}\n", pos_ms.max(0) / 1000 * 1000)
}

impl Saved {
    /// A list set aside, as [`parse`] reads it.
    pub fn encode(&self) -> String {
        let mut s = format!("ctx={}\nidx={}\n", join(&self.list), self.idx);
        if let Some(pre) = &self.unshuffled {
            s += &format!("pre={}\n", join(pre));
        }
        if !self.glue.is_empty() {
            s += &format!("glue={}\n", self.glue);
        }
        s + &format!("track={}\npos={}\n", self.song, self.pos_ms.max(0))
    }

    /// Leave out what the library no longer has; the place follows the song it was on.
    pub fn fit(&mut self, files: &Files) {
        let has = |id: &i64| files.path.contains_key(id);
        let before = self.list.iter().take(self.idx).filter(|i| has(i)).count();
        self.list.retain(has);
        self.hist.retain(has);
        self.idx = before.min(self.list.len().saturating_sub(1));
        // The position belongs to its own song: another one starts from its top.
        if self.list.get(self.idx) != Some(&self.song) {
            match self.list.iter().position(|i| *i == self.song) {
                Some(i) => self.idx = i,
                None => self.pos_ms = 0,
            }
        }
        let n = self.list.len();
        self.unshuffled = self.unshuffled.take().filter(|p| p.len() == n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_comes_back_as_it_was() {
        let f = Files {
            path: (1..=5).map(|i| (i, format!("/m/{i}"))).collect(),
            ..Default::default()
        };
        let mut q = Queue::default();
        q.play(&[1, 2, 3, 4, 5], 2, &f);
        q.started(4, &f);
        q.glue = "3,4".into();
        let seq = encode(&q);
        assert_eq!(seq, "ctx=1,2,3,4,5\nidx=3\nhist=3\nglue=3,4\n");
        let mut s = parse(&seq, &encode_pos(4, 61_500));
        s.fit(&f);
        assert_eq!((s.idx, s.pos_ms, s.song), (3, 61_000, 4));
        let mut back = Queue::default();
        back.restore(s);
        assert_eq!(encode(&back), seq);
        assert!(!back.position(146_000, 300_000, false, &f, &[]));
        assert_eq!(back.position_ms(), 61_000, "not the last song's place");
        assert!(back.take_resume(&f));
        assert_eq!(back.pending, ["/m/4", "/m/5"]);
        assert_eq!((back.start, back.position_ms()), (0, 61_000));
        assert!(back.position(62_000, 300_000, true, &f, &[]));
        assert_eq!(back.position_ms(), 62_000);
        assert!(!back.take_resume(&f), "once");
        // Songs that left the library: the place follows the song, and a gone song starts over.
        let f = Files {
            path: [1, 4].map(|i| (i, format!("/m/{i}"))).into(),
            ..Default::default()
        };
        let mut s = parse("ctx=1,2,3,4\nidx=3\npre=4,3,2,1\n", "track=4\npos=9000\n");
        s.fit(&f);
        assert_eq!((s.list.as_slice(), s.idx, s.pos_ms), (&[1, 4][..], 1, 9000));
        assert_eq!(
            s.unshuffled, None,
            "an order of the wrong length is dropped"
        );
        let mut s = parse("ctx=1,2\nidx=1\n", "track=2\npos=9000\n");
        s.fit(&f);
        assert_eq!((s.list.as_slice(), s.idx, s.pos_ms), (&[1][..], 0, 0));
        assert_eq!(parse("junk\nctx=a,,2\n", "").list, [2]);
    }
}
