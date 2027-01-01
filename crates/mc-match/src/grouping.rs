use std::collections::{HashMap, HashSet, VecDeque};

use mc_core::{FileId, GroupTier, MediaFile, MediaKind, PairScore};

#[derive(Debug, Clone)]
pub struct BuiltMember {
    pub file: MediaFile,
    pub suggested_keep: bool,
    pub is_hardlink: bool,
}

#[derive(Debug, Clone)]
pub struct BuiltGroup {
    pub kind: MediaKind,
    pub tier: GroupTier,
    pub confidence: u8,
    pub total_size: u64,
    pub reclaimable_size: u64,
    pub has_zero_byte: bool,
    pub members: Vec<BuiltMember>,
    pub pairs: Vec<PairScore>,
}

fn canonical_key_pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn canonical_id_pair(a: FileId, b: FileId) -> (FileId, FileId) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Build duplicate groups from exact and visual edges, excluding user-ignored pairs,
/// applying cohesion leader-clustering to prevent transitive chaining (FR-5.2),
/// detecting hard links, and computing suggested keep & reclaimable space.
pub fn build_groups(
    kind: MediaKind,
    files: &[MediaFile],
    exact_edges: &[PairScore],
    visual_edges: &[PairScore],
    ignored_pairs: &HashSet<(String, String)>,
) -> Vec<BuiltGroup> {
    let file_map: HashMap<FileId, &MediaFile> = files.iter().map(|f| (f.id, f)).collect();
    let mut edge_map: HashMap<(FileId, FileId), PairScore> = HashMap::new();

    for edge in exact_edges.iter().chain(visual_edges.iter()) {
        let (Some(fa), Some(fb)) = (file_map.get(&edge.file_a), file_map.get(&edge.file_b)) else {
            continue;
        };
        if fa.id == fb.id {
            continue;
        }
        let ikey = canonical_key_pair(&fa.path_key, &fb.path_key);
        if ignored_pairs.contains(&ikey) {
            continue;
        }
        let pid = canonical_id_pair(fa.id, fb.id);
        let mut norm = edge.clone();
        norm.file_a = pid.0;
        norm.file_b = pid.1;
        // Prefer exact edge over visual edge if both exist.
        match edge_map.get(&pid) {
            Some(prev) if prev.is_exact && !norm.is_exact => {}
            _ => {
                edge_map.insert(pid, norm);
            }
        }
    }

    if edge_map.is_empty() {
        return Vec::new();
    }

    let mut adj: HashMap<FileId, Vec<FileId>> = HashMap::new();
    for &(a, b) in edge_map.keys() {
        adj.entry(a).or_default().push(b);
        adj.entry(b).or_default().push(a);
    }

    // Connected components.
    let mut visited: HashSet<FileId> = HashSet::new();
    let mut all_ids: Vec<FileId> = adj.keys().copied().collect();
    all_ids.sort();

    let mut raw_groups: Vec<Vec<FileId>> = Vec::new();
    for start in all_ids {
        if !visited.insert(start) {
            continue;
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        q.push_back(start);
        while let Some(u) = q.pop_front() {
            comp.push(u);
            if let Some(neigh) = adj.get(&u) {
                for &v in neigh {
                    if visited.insert(v) {
                        q.push_back(v);
                    }
                }
            }
        }
        if comp.len() < 2 {
            continue;
        }
        if is_cohesive_clique(&comp, &edge_map) {
            raw_groups.push(comp);
        } else {
            // Leader clustering cohesion split (FR-5.2).
            let clusters = leader_cluster(&comp, &adj, &edge_map);
            raw_groups.extend(clusters);
        }
    }

    let mut built = Vec::new();
    for comp in raw_groups {
        if comp.len() < 2 {
            continue;
        }
        let comp_set: HashSet<FileId> = comp.iter().copied().collect();
        let mut pairs = Vec::new();
        let mut has_exact = false;
        let mut has_visual = false;
        let mut min_conf = 100u8;

        for i in 0..comp.len() {
            for j in (i + 1)..comp.len() {
                let pid = canonical_id_pair(comp[i], comp[j]);
                if let Some(p) = edge_map.get(&pid) {
                    if p.is_exact {
                        has_exact = true;
                    } else {
                        has_visual = true;
                    }
                    min_conf = min_conf.min(p.confidence);
                    pairs.push(p.clone());
                }
            }
        }
        if pairs.is_empty() {
            continue;
        }

        let tier = match (has_exact, has_visual) {
            (true, false) => GroupTier::Exact,
            (false, true) => GroupTier::Visual,
            (true, true) => GroupTier::Mixed,
            (false, false) => continue,
        };

        let mut comp_files: Vec<&MediaFile> = comp_set
            .iter()
            .filter_map(|id| file_map.get(id).copied())
            .collect();
        // Sort deterministically so suggested keep is always the best copy.
        comp_files.sort_by(|a, b| {
            keep_rank(b)
                .cmp(&keep_rank(a))
                .then_with(|| a.path.cmp(&b.path))
        });
        let keep_id = comp_files[0].id;

        // Detect hard links via shared non-empty OS file identity.
        let mut seen_identities: HashSet<(Vec<u8>, Vec<u8>)> = HashSet::new();
        let mut members = Vec::with_capacity(comp_files.len());
        let mut total_size = 0u64;
        let mut unique_size_sum = 0u64;
        let mut has_zero_byte = false;

        for mf in comp_files {
            total_size = total_size.saturating_add(mf.size);
            if mf.size == 0 {
                has_zero_byte = true;
            }
            let is_hardlink = if !mf.identity.is_empty() {
                let key = (mf.identity.vol_id.clone(), mf.identity.file_id.clone());
                !seen_identities.insert(key)
            } else {
                false
            };
            if !is_hardlink {
                unique_size_sum = unique_size_sum.saturating_add(mf.size);
            }
            members.push(BuiltMember {
                file: mf.clone(),
                suggested_keep: mf.id == keep_id,
                is_hardlink,
            });
        }

        let keep_size = members
            .iter()
            .find(|m| m.suggested_keep)
            .map(|m| m.file.size)
            .unwrap_or(0);
        let reclaimable_size = if has_zero_byte {
            0
        } else {
            unique_size_sum.saturating_sub(keep_size)
        };

        built.push(BuiltGroup {
            kind,
            tier,
            confidence: min_conf,
            total_size,
            reclaimable_size,
            has_zero_byte,
            members,
            pairs,
        });
    }

    built.sort_by(|a, b| {
        b.reclaimable_size
            .cmp(&a.reclaimable_size)
            .then_with(|| b.total_size.cmp(&a.total_size))
    });
    built
}

fn is_cohesive_clique(comp: &[FileId], edge_map: &HashMap<(FileId, FileId), PairScore>) -> bool {
    if comp.len() <= 2 {
        return true;
    }
    for i in 0..comp.len() {
        for j in (i + 1)..comp.len() {
            if !edge_map.contains_key(&canonical_id_pair(comp[i], comp[j])) {
                return false;
            }
        }
    }
    true
}

fn leader_cluster(
    comp: &[FileId],
    adj: &HashMap<FileId, Vec<FileId>>,
    edge_map: &HashMap<(FileId, FileId), PairScore>,
) -> Vec<Vec<FileId>> {
    let mut unassigned: HashSet<FileId> = comp.iter().copied().collect();
    let mut clusters = Vec::new();

    while unassigned.len() >= 2 {
        // Choose highest-degree node inside `unassigned`; tie-break by avg confidence then FileId.
        let mut best_leader = None;
        let mut best_score = (0usize, 0u64, i64::MIN);
        for &u in &unassigned {
            let mut deg = 0usize;
            let mut conf_sum = 0u64;
            if let Some(neigh) = adj.get(&u) {
                for &v in neigh {
                    if unassigned.contains(&v) {
                        deg += 1;
                        if let Some(p) = edge_map.get(&canonical_id_pair(u, v)) {
                            conf_sum += u64::from(p.confidence);
                        }
                    }
                }
            }
            let avg_conf = if deg > 0 { conf_sum / deg as u64 } else { 0 };
            let score = (deg, avg_conf, -u.0);
            if score > best_score {
                best_score = score;
                best_leader = Some(u);
            }
        }
        let Some(leader) = best_leader else {
            break;
        };
        if best_score.0 == 0 {
            unassigned.remove(&leader);
            continue;
        }
        let mut cluster = vec![leader];
        unassigned.remove(&leader);
        if let Some(neigh) = adj.get(&leader) {
            let mut candidates: Vec<FileId> = neigh
                .iter()
                .copied()
                .filter(|v| unassigned.contains(v))
                .collect();
            candidates.sort();
            for v in candidates {
                cluster.push(v);
                unassigned.remove(&v);
            }
        }
        if cluster.len() >= 2 {
            clusters.push(cluster);
        }
    }
    clusters
}

/// Rank which file to suggest keeping: resolution, lossless format bonus, bitrate, size.
fn keep_rank(f: &MediaFile) -> (u64, u8, u64, u64) {
    let pixels = f.meta.pixel_count();
    let lower = f.path.to_ascii_lowercase();
    let lossless_bonus = if lower.ends_with(".png")
        || lower.ends_with(".tiff")
        || lower.ends_with(".tif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".mkv")
    {
        1
    } else {
        0
    };
    let bitrate = f.meta.bitrate.unwrap_or(0);
    (pixels, lossless_bonus, bitrate, f.size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_core::{FileIdentity, FileStatus, MediaMetadata, SourceId};

    fn mk_mf(id: i64, path: &str, size: u64, ino: u8) -> MediaFile {
        MediaFile {
            id: FileId(id),
            source_id: SourceId(1),
            path: path.to_string(),
            path_key: path.to_string(),
            size,
            mtime_ns: 0,
            identity: FileIdentity {
                vol_id: vec![1],
                file_id: vec![ino],
            },
            kind: MediaKind::Image,
            meta: MediaMetadata::default(),
            status: FileStatus::Indexed,
            error: None,
            first_seen_at: 0,
            last_scanned_at: 0,
        }
    }

    fn vis_edge(a: i64, b: i64, conf: u8) -> PairScore {
        PairScore {
            file_a: FileId(a),
            file_b: FileId(b),
            confidence: conf,
            is_exact: false,
            phash_distance: Some(4),
            ssim: Some(0.92),
            rmse: Some(0.08),
            video_match_fraction: None,
            video_median_distance: None,
            video_shift: None,
        }
    }

    #[test]
    fn cohesion_split_breaks_transitive_chain() {
        let files = vec![
            mk_mf(1, "/a.jpg", 100, 1),
            mk_mf(2, "/b.jpg", 100, 2),
            mk_mf(3, "/c.jpg", 100, 3),
        ];
        // A-B and B-C, but NO A-C edge -> leader clustering picks B as leader.
        let edges = vec![vis_edge(1, 2, 91), vis_edge(2, 3, 88)];
        let groups = build_groups(MediaKind::Image, &files, &[], &edges, &HashSet::new());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].confidence, 88);

        // 4-node chain A-B-C-D splits into two clusters.
        let files4 = vec![
            mk_mf(1, "/a.jpg", 100, 1),
            mk_mf(2, "/b.jpg", 100, 2),
            mk_mf(3, "/c.jpg", 100, 3),
            mk_mf(4, "/d.jpg", 100, 4),
        ];
        let edges4 = vec![vis_edge(1, 2, 92), vis_edge(2, 3, 85), vis_edge(3, 4, 90)];
        let groups4 = build_groups(MediaKind::Image, &files4, &[], &edges4, &HashSet::new());
        assert_eq!(groups4.len(), 1);
        assert_eq!(groups4[0].members.len(), 3);
    }

    #[test]
    fn hardlink_excluded_from_reclaimable_size() {
        let files = vec![
            mk_mf(1, "/a.jpg", 5000, 42),
            mk_mf(2, "/b.jpg", 5000, 42), // same inode = hard link
        ];
        let edge = PairScore {
            file_a: FileId(1),
            file_b: FileId(2),
            confidence: 100,
            is_exact: true,
            phash_distance: None,
            ssim: None,
            rmse: None,
            video_match_fraction: None,
            video_median_distance: None,
            video_shift: None,
        };
        let groups = build_groups(MediaKind::Image, &files, &[edge], &[], &HashSet::new());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].reclaimable_size, 0);
        assert_eq!(
            groups[0].members.iter().filter(|m| m.is_hardlink).count(),
            1
        );
    }
}
