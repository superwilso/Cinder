//! Print six top tens and the nearest neighbours of every seed in a small pilot index.
use cinder_core::moods::{Index, Key, Mood, MAX_BYTES};
use std::io::{self, Read};

fn hex(key: Key) -> String {
    format!("{:032x}", u128::from_be_bytes(key))
}

fn print_list(label: &str, keys: Vec<Key>) {
    println!(
        "{} {}",
        label,
        keys.into_iter().map(hex).collect::<Vec<_>>().join(" ")
    );
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .ok_or_else(|| io::Error::other("expected an index path"))?;
    // Keep the five-song comparison used for the original compression test.
    let neighbours = match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("--more") => 10,
        None => 5,
        _ => return Err(io::Error::other("usage: mood_review FILE [--more]")),
    };
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let index = Index::parse(&bytes).ok_or_else(|| io::Error::other("invalid mood index"))?;
    for mood in Mood::ALL {
        print_list(&format!("{mood:?}"), index.for_mood(mood, 10, |_| true));
    }
    for seed in index.keys() {
        print_list(&hex(seed), index.similar(seed, neighbours, |_| true));
    }
    Ok(())
}
