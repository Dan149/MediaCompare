use std::collections::{HashMap, HashSet};

use mc_core::FileId;

#[derive(Debug, Clone, Copy)]
pub struct ImageEntry {
    pub file_id: FileId,
    pub phash: u64,
    pub aspect_ratio: f64,
}

/// Multi-index hashing table for 64-bit pHashes with pigeonhole recall guarantee:
/// any two hashes with Hamming distance `<= max_dist` collide in at least one band
/// within `<= d_band` bit flips.
pub struct MultiIndexHash {
    max_dist: u32,
    d_band: u32,
    band_shifts: Vec<u32>,
    band_masks: Vec<u64>,
    band_widths: Vec<u32>,
    tables: Vec<HashMap<u64, Vec<usize>>>,
    entries: Vec<ImageEntry>,
}

impl MultiIndexHash {
    pub fn new(max_dist: u32) -> Self {
        let d_band = match max_dist {
            0..=3 => 0,
            4..=7 => 1,
            8..=14 => 2,
            _ => 3,
        };
        let bands = ((max_dist / (d_band + 1)) + 1).clamp(1, 16) as usize;
        let base_width = 64 / bands as u32;
        let rem = 64 % bands as u32;

        let mut band_shifts = Vec::with_capacity(bands);
        let mut band_masks = Vec::with_capacity(bands);
        let mut band_widths = Vec::with_capacity(bands);
        let mut shift = 0u32;
        for b in 0..bands {
            let width = base_width + u32::from((b as u32) < rem);
            let mask = if width == 64 {
                u64::MAX
            } else {
                (1u64 << width) - 1
            };
            band_shifts.push(shift);
            band_masks.push(mask);
            band_widths.push(width);
            shift += width;
        }

        Self {
            max_dist,
            d_band,
            band_shifts,
            band_masks,
            band_widths,
            tables: vec![HashMap::new(); bands],
            entries: Vec::new(),
        }
    }

    pub fn insert(&mut self, entry: ImageEntry) {
        let idx = self.entries.len();
        self.entries.push(entry);
        for b in 0..self.tables.len() {
            let key = (entry.phash >> self.band_shifts[b]) & self.band_masks[b];
            self.tables[b].entry(key).or_default().push(idx);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Find all unique candidate pairs `(entry_a, entry_b, hamming_dist)` passing `max_dist`
    /// and `aspect_ratio_tol`.
    pub fn find_all_pairs(&self, aspect_ratio_tol: f64) -> Vec<(FileId, FileId, u32)> {
        let mut seen = HashSet::new();
        let mut results = Vec::new();
        let mut neighbors = Vec::new();

        for (i, entry) in self.entries.iter().enumerate() {
            for b in 0..self.tables.len() {
                let key = (entry.phash >> self.band_shifts[b]) & self.band_masks[b];
                neighbors.clear();
                enumerate_neighbors(key, self.band_widths[b], self.d_band, &mut neighbors);
                for &nkey in &neighbors {
                    if let Some(bucket) = self.tables[b].get(&nkey) {
                        for &j in bucket {
                            if j <= i {
                                continue;
                            }
                            if !seen.insert((i, j)) {
                                continue;
                            }
                            let other = &self.entries[j];
                            let dist = (entry.phash ^ other.phash).count_ones();
                            if dist > self.max_dist {
                                continue;
                            }
                            if !aspect_ratio_within(
                                entry.aspect_ratio,
                                other.aspect_ratio,
                                aspect_ratio_tol,
                            ) {
                                continue;
                            }
                            results.push((entry.file_id, other.file_id, dist));
                        }
                    }
                }
            }
        }
        results
    }
}

pub fn aspect_ratio_within(a: f64, b: f64, tol: f64) -> bool {
    if a <= 0.0 || b <= 0.0 {
        return true;
    }
    let max_r = a.max(b);
    (a - b).abs() / max_r <= tol
}

fn enumerate_neighbors(key: u64, width: u32, max_flips: u32, out: &mut Vec<u64>) {
    out.push(key);
    if max_flips == 0 {
        return;
    }
    for i in 0..width {
        let k1 = key ^ (1u64 << i);
        out.push(k1);
        if max_flips >= 2 {
            for j in (i + 1)..width {
                let k2 = k1 ^ (1u64 << j);
                out.push(k2);
                if max_flips >= 3 {
                    for l in (j + 1)..width {
                        out.push(k2 ^ (1u64 << l));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;

    #[test]
    fn mih_matches_brute_force_recall_for_all_thresholds() {
        let mut rng = rand::rng();
        let n = 80;
        let base: u64 = rng.random();
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let mut h = if i % 2 == 0 { base } else { rng.random() };
            if i % 2 == 0 {
                let flips = i % 15;
                for b in 0..flips {
                    h ^= 1u64 << ((b * 4) % 64);
                }
            }
            entries.push(ImageEntry {
                file_id: FileId(i as i64 + 1),
                phash: h,
                aspect_ratio: 1.5,
            });
        }

        for max_dist in [0, 3, 6, 8, 12, 14] {
            let mut mih = MultiIndexHash::new(max_dist);
            for &e in &entries {
                mih.insert(e);
            }
            let mih_set: HashSet<_> = mih
                .find_all_pairs(0.02)
                .into_iter()
                .map(|(a, b, d)| (a.min(b), a.max(b), d))
                .collect();

            let mut brute_set = HashSet::new();
            for i in 0..n {
                for j in (i + 1)..n {
                    let d = (entries[i].phash ^ entries[j].phash).count_ones();
                    if d <= max_dist {
                        brute_set.insert((
                            entries[i].file_id.min(entries[j].file_id),
                            entries[i].file_id.max(entries[j].file_id),
                            d,
                        ));
                    }
                }
            }
            assert_eq!(mih_set, brute_set, "mismatch at max_dist={max_dist}");
        }
    }
}
