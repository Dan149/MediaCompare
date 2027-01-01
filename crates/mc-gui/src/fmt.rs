use std::time::{SystemTime, UNIX_EPOCH};

use mc_core::GroupTier;

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b >= TIB {
        format!("{:.2} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let rem_ms = ms % 1000;
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hrs = total_secs / 3600;
    if hrs > 0 {
        format!("{hrs}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}.{:01}", rem_ms / 100)
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Return a compact, readable parent folder string for file rows.
pub fn parent_dir_display(path: &str) -> String {
    let sep_idx = path.rfind(['/', '\\']);
    let Some(idx) = sep_idx else {
        return String::new();
    };
    let dir = &path[..idx];
    if dir.len() <= 54 {
        return dir.to_string();
    }
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let parts: Vec<&str> = dir.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        format!(
            "…{sep}{}{sep}{}",
            parts[parts.len() - 2],
            parts[parts.len() - 1]
        )
    } else {
        format!("…{}", &dir[dir.len().saturating_sub(48)..])
    }
}

/// Convert a unix timestamp (seconds) into a friendly relative string.
pub fn format_relative_time(unix_secs: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = (now - unix_secs).max(0);
    if diff < 60 {
        "Just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 86_400 * 30 {
        format!("{}d ago", diff / 86_400)
    } else {
        format!("{}mo ago", diff / (86_400 * 30))
    }
}

/// Plain-English verdict summarizing a duplicate group.
pub fn verdict_text(tier: GroupTier, confidence: u8) -> String {
    match tier {
        GroupTier::Exact => "Identical copies".to_string(),
        GroupTier::Visual if confidence >= 95 => format!("Nearly identical ({confidence}%)"),
        GroupTier::Visual => format!("Visual match ({confidence}%)"),
        GroupTier::Mixed => format!("Exact & visual ({confidence}%)"),
    }
}

pub fn tier_label(tier: GroupTier) -> &'static str {
    match tier {
        GroupTier::Exact => "Exact",
        GroupTier::Visual => "Visual",
        GroupTier::Mixed => "Mixed",
    }
}
