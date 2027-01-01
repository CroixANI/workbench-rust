use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Random hex (16 characters per word) from the OS-seeded hasher keys in std,
/// so no extra crate is needed.
pub fn random_hex(words: usize) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    (0..words)
        .map(|i| {
            let mut h = RandomState::new().build_hasher();
            h.write_u64(now_ms() ^ ((i as u64) << 32) ^ std::process::id() as u64);
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// Tool output can be huge; the transcript keeps a readable head of it.
pub fn clip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars).collect();
    format!("{head}\n… (truncated)")
}
