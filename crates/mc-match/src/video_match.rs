use std::collections::{HashMap, HashSet};

use mc_core::{FileId, VideoSample, VideoThresholds};

use crate::mih::aspect_ratio_within;

#[derive(Debug, Clone)]
pub struct VideoEntry {
    pub file_id: FileId,
    pub duration_ms: u64,
    pub aspect_ratio: f64,
    pub samples: Vec<VideoSample>,
}

#[derive(Debug, Clone, Copy)]
pub struct VideoMatchResult {
    pub match_fraction: f64,
    pub median_distance: f64,
    pub best_shift: i32,
    pub confidence: u8,
}

/// Bucket videos by quantized duration and aspect ratio, returning candidate pairs
/// without O(n²) scans across the full library.
pub fn candidate_video_pairs(
    entries: &[VideoEntry],
    thresholds: &VideoThresholds,
) -> Vec<(usize, usize)> {
    // Duration bucket width of 2000 ms (or larger if tolerance requires).
    let dur_bucket_ms = thresholds.duration_abs_tolerance_ms.max(1000) * 2;
    let ar_step = 0.05f64;

    let mut buckets: HashMap<(u64, u64), Vec<usize>> = HashMap::new();
    for (idx, e) in entries.iter().enumerate() {
        let db = e.duration_ms / dur_bucket_ms;
        let ab = (e.aspect_ratio / ar_step).round() as u64;
        buckets.entry((db, ab)).or_default().push(idx);
    }

    let mut seen = HashSet::new();
    let mut pairs = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        let rel_tol = (e.duration_ms as f64 * thresholds.duration_rel_tolerance) as u64;
        let dur_tol = rel_tol.max(thresholds.duration_abs_tolerance_ms);
        let min_db = e.duration_ms.saturating_sub(dur_tol) / dur_bucket_ms;
        let max_db = e.duration_ms.saturating_add(dur_tol) / dur_bucket_ms;
        let ab = (e.aspect_ratio / ar_step).round() as i64;

        for db in min_db..=max_db {
            for dab in -1i64..=1i64 {
                let ab_key = (ab + dab).max(0) as u64;
                if let Some(list) = buckets.get(&(db, ab_key)) {
                    for &other in list {
                        if other <= idx {
                            continue;
                        }
                        if !seen.insert((idx, other)) {
                            continue;
                        }
                        let oe = &entries[other];
                        if !duration_within(e.duration_ms, oe.duration_ms, thresholds) {
                            continue;
                        }
                        if !aspect_ratio_within(
                            e.aspect_ratio,
                            oe.aspect_ratio,
                            thresholds.aspect_ratio_tolerance,
                        ) {
                            continue;
                        }
                        pairs.push((idx, other));
                    }
                }
            }
        }
    }
    pairs
}

fn duration_within(a: u64, b: u64, t: &VideoThresholds) -> bool {
    let diff = a.abs_diff(b) as f64;
    let max_d = a.max(b) as f64;
    let tol = (max_d * t.duration_rel_tolerance).max(t.duration_abs_tolerance_ms as f64);
    diff <= tol
}

/// Compare two video frame-pHash sequences, optionally evaluating small temporal shifts.
pub fn compare_video_sequences(
    samples_a: &[VideoSample],
    samples_b: &[VideoSample],
    thresholds: &VideoThresholds,
) -> Option<VideoMatchResult> {
    if samples_a.is_empty() || samples_b.is_empty() {
        return None;
    }

    let max_shift = thresholds.max_temporal_shift.max(0);
    let mut best: Option<VideoMatchResult> = None;

    for shift in -max_shift..=max_shift {
        let mut distances = Vec::new();
        for (i, sa) in samples_a.iter().enumerate() {
            let j = i as i32 + shift;
            if j < 0 || j as usize >= samples_b.len() {
                continue;
            }
            let sb = &samples_b[j as usize];
            distances.push((sa.phash ^ sb.phash).count_ones());
        }
        let denom = samples_a.len().min(samples_b.len()).max(1);
        if distances.len() < denom.saturating_sub(max_shift as usize).max(1) {
            continue;
        }
        let matched = distances
            .iter()
            .filter(|&&d| d <= thresholds.phash_max_distance)
            .count();
        let match_fraction = matched as f64 / distances.len() as f64;
        let median_distance = median_u32(&mut distances);

        if match_fraction >= thresholds.match_fraction_min
            && median_distance <= thresholds.median_distance_max
        {
            let confidence = video_confidence_score(match_fraction, median_distance);
            let candidate = VideoMatchResult {
                match_fraction,
                median_distance,
                best_shift: shift,
                confidence,
            };
            let better = match best {
                None => true,
                Some(prev) => {
                    candidate.confidence > prev.confidence
                        || (candidate.confidence == prev.confidence
                            && candidate.median_distance < prev.median_distance)
                }
            };
            if better {
                best = Some(candidate);
            }
        }
    }

    best
}

fn median_u32(values: &mut [u32]) -> f64 {
    values.sort_unstable();
    let n = values.len();
    if n == 0 {
        return 64.0;
    }
    #[allow(clippy::manual_is_multiple_of)]
    if n % 2 == 0 {
        (f64::from(values[n / 2 - 1]) + f64::from(values[n / 2])) * 0.5
    } else {
        f64::from(values[n / 2])
    }
}

/// Monotone confidence score in `1..=99` (strictly `< 100`, reserved for exact matches).
pub fn video_confidence_score(match_fraction: f64, median_distance: f64) -> u8 {
    let frac = match_fraction.clamp(0.0, 1.0);
    let dist_factor = (1.0 - (median_distance / 32.0)).clamp(0.0, 1.0);
    let raw = ((frac * 0.65 + dist_factor * 0.35) * 99.0).round();
    raw.clamp(1.0, 99.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_samples(hashes: &[u64]) -> Vec<VideoSample> {
        hashes
            .iter()
            .enumerate()
            .map(|(i, &phash)| VideoSample {
                idx: i as u32,
                t_ms: i as u64 * 1000,
                phash,
            })
            .collect()
    }

    #[test]
    fn sequence_match_handles_shift_and_rejects_unrelated() {
        let base: Vec<u64> = (0..16u64)
            .map(|i| 0x0F0F_F0F0_0000_0001u64.rotate_left(i as u32 * 3))
            .collect();
        let mut shifted = vec![0xFFFF_FFFF_FFFF_FFFFu64];
        shifted.extend_from_slice(&base[..15]);

        let t = VideoThresholds::balanced();
        let res = compare_video_sequences(&mk_samples(&base), &mk_samples(&shifted), &t).unwrap();
        assert_eq!(res.best_shift, 1);
        assert!(res.match_fraction >= 0.99);
        assert!(res.confidence < 100 && res.confidence >= 90);

        let unrelated: Vec<u64> = base.iter().map(|h| !h).collect();
        assert!(compare_video_sequences(&mk_samples(&base), &mk_samples(&unrelated), &t).is_none());
    }
}
