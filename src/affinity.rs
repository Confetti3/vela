//! Offline track similarity learned from playlists, artists and albums.
use std::collections::{HashMap, HashSet};

pub struct Affinity {
    n: usize,
    // per playlist: distinct, sorted, in-range members; only playlists of 2..=400 tracks
    playlists: Vec<Vec<usize>>,
    artists: Vec<Vec<String>>,
    albums: Vec<String>,
    artist_map: HashMap<String, Vec<usize>>, // artist -> sorted tracks
    album_map: HashMap<String, Vec<usize>>,  // album -> sorted tracks
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform float in [0, 1).
    fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32
    }
}

fn rank(mut scores: Vec<(usize, f32)>, exclude: &HashSet<usize>, self_idx: Option<usize>, limit: usize) -> Vec<(usize, f32)> {
    scores.retain(|&(t, _)| self_idx != Some(t) && !exclude.contains(&t));
    scores.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    scores.truncate(limit);
    scores
}

impl Affinity {
    /// `artists[i]` lists the credited artist names of track i; `albums[i]` is an album key ("" = unknown).
    /// `playlists` hold track indices; duplicates inside one playlist count once and out-of-range indices are ignored.
    pub fn build(artists: &[Vec<String>], albums: &[String], playlists: &[Vec<usize>]) -> Self {
        let n = artists.len().max(albums.len());

        let mut artist_map: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, names) in artists.iter().enumerate() {
            for name in names {
                if !name.is_empty() {
                    artist_map.entry(name.clone()).or_default().push(i);
                }
            }
        }
        for v in artist_map.values_mut() {
            v.sort_unstable();
            v.dedup();
        }

        let mut album_map: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, key) in albums.iter().enumerate() {
            if !key.is_empty() {
                album_map.entry(key.clone()).or_default().push(i);
            }
        }
        for v in album_map.values_mut() {
            v.sort_unstable();
            v.dedup();
        }

        // More than 400 distinct tracks (e.g. "liked songs") says nothing about similarity.
        let mut playlists_kept: Vec<Vec<usize>> = playlists
            .iter()
            .map(|pl| {
                let mut v: Vec<usize> = pl.iter().copied().filter(|&i| i < n).collect();
                v.sort_unstable();
                v.dedup();
                v
            })
            .filter(|v| (2..=400).contains(&v.len()))
            .collect();
        playlists_kept.sort();

        Self { n, playlists: playlists_kept, artists: artists.to_vec(), albums: albums.to_vec(), artist_map, album_map }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    fn add(&self, scores: &mut HashMap<usize, f32>, track: usize, weight: f32) {
        if track < self.n {
            *scores.entry(track).or_insert(0.0) += weight;
        }
    }

    fn accumulate(&self, scores: &mut HashMap<usize, f32>, seed: usize) {
        if seed >= self.n {
            return;
        }
        for members in &self.playlists {
            if members.binary_search(&seed).is_ok() {
                let w = 1.0 / (2.0 + members.len() as f32).ln();
                for &m in members {
                    if m != seed {
                        self.add(scores, m, w);
                    }
                }
            }
        }
        // Any shared artist adds 0.9 once, however many names are shared.
        let mut shared: HashSet<usize> = HashSet::new();
        if let Some(names) = self.artists.get(seed) {
            for name in names {
                if let Some(tracks) = self.artist_map.get(name) {
                    shared.extend(tracks.iter().copied());
                }
            }
        }
        for m in shared {
            if m != seed {
                self.add(scores, m, 0.9);
            }
        }
        if let Some(key) = self.albums.get(seed)
            && !key.is_empty()
                && let Some(tracks) = self.album_map.get(key) {
                    for &m in tracks {
                        if m != seed {
                            self.add(scores, m, 0.35);
                        }
                    }
                }
    }

    /// Best matches for one track, highest score first, never including the track itself. Ties break on the lower index.
    pub fn similar(&self, track: usize, limit: usize) -> Vec<(usize, f32)> {
        let mut scores = HashMap::new();
        self.accumulate(&mut scores, track);
        rank(scores.into_iter().collect(), &HashSet::new(), Some(track), limit)
    }

    /// Best matches for several seeds together: scores are summed over the seeds, and seeds are excluded.
    pub fn similar_to_all(&self, seeds: &[usize], limit: usize) -> Vec<(usize, f32)> {
        let mut scores: HashMap<usize, f32> = HashMap::new();
        for &s in seeds {
            self.accumulate(&mut scores, s);
        }
        let exclude: HashSet<usize> = seeds.iter().copied().collect();
        rank(scores.into_iter().collect(), &exclude, None, limit)
    }

    /// Pick the next track for endless playback: gather up to 40 candidates from similar_to_all(recent) that are not in `exclude`,
    /// then choose one at random weighted by score using `seed` (same inputs and seed = same result).
    /// If there are no candidates, choose any track not in `exclude` by `seed`. None when everything is excluded or the library is empty.
    pub fn drift(&self, recent: &[usize], exclude: &HashSet<usize>, seed: u64) -> Option<usize> {
        let mut rng = SplitMix64(seed);
        let cands: Vec<(usize, f32)> = self
            .similar_to_all(recent, usize::MAX)
            .into_iter()
            .filter(|&(t, _)| !exclude.contains(&t))
            .take(40)
            .collect();
        if !cands.is_empty() {
            let total: f32 = cands.iter().map(|&(_, s)| s).sum();
            let mut r = rng.next_f32() * total;
            for (i, &(_, s)) in cands.iter().enumerate() {
                if r < s {
                    return Some(cands[i].0);
                }
                r -= s;
            }
            return Some(cands[cands.len() - 1].0); // rounding guard
        }
        // Fallback: any track not excluded, uniform by seed.
        let avail = (0..self.n).filter(|i| !exclude.contains(i)).count();
        if avail == 0 {
            return None;
        }
        let k = (rng.next_u64() % avail as u64) as usize;
        for (i, track) in (0..self.n).filter(|i| !exclude.contains(i)).enumerate() {
            if i == k {
                return Some(track);
            }
        }
        None
    }

    fn first_artist(&self, t: usize) -> Option<&str> {
        self.artists.get(t)?.iter().find(|a| !a.is_empty()).map(|s| s.as_str())
    }

    /// An ordered mix of up to `len` distinct tracks around the seeds: starts from similar_to_all(seeds, len * 3),
    /// shuffles it with weights by `seed`, and avoids putting two tracks with the same first artist next to each other when an alternative exists.
    pub fn mix(&self, seeds: &[usize], len: usize, seed: u64) -> Vec<usize> {
        let mut rng = SplitMix64(seed);
        let mut pool: Vec<(usize, f32)> = self.similar_to_all(seeds, len.saturating_mul(3));
        let mut out: Vec<usize> = Vec::new();
        while out.len() < len && !pool.is_empty() {
            let total: f32 = pool.iter().map(|&(_, s)| s).sum();
            let mut r = rng.next_f32() * total;
            let mut pick = pool.len() - 1;
            for (i, &(_, s)) in pool.iter().enumerate() {
                if r < s {
                    pick = i;
                    break;
                }
                r -= s;
            }
            let mut t = pool[pick].0;
            // Keep equal first artists apart when an alternative exists in the pool.
            if let Some(last) = out.last() {
                let a = self.first_artist(t);
                if a.is_some() && a == self.first_artist(*last)
                    && let Some(alt) = pool.iter().position(|&(u, _)| self.first_artist(u) != a) {
                        pool.swap(pick, alt);
                        t = pool[pick].0;
                    }
            }
            pool.swap_remove(pick);
            out.push(t);
        }
        out.truncate(len);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(albums: &[&str], playlists: &[&[usize]], artists: impl Fn(usize) -> Vec<String>) -> Affinity {
        let n = albums.len().max(playlists.iter().map(|p| p.len()).max().unwrap_or(0));
        let artist_list: Vec<Vec<String>> = (0..n).map(&artists).collect();
        let album_list: Vec<String> = albums.iter().map(|a| a.to_string()).collect();
        let playlist_list: Vec<Vec<usize>> = playlists.iter().map(|p| p.to_vec()).collect();
        Affinity::build(&artist_list, &album_list, &playlist_list)
    }

    #[test]
    fn shared_playlist_beats_no_relation() {
        let a = build(&["", ""], &[&[0, 1]], |_| vec![]);
        let rel = a.similar(0, 5);
        assert_eq!(rel.len(), 1);
        assert_eq!(rel[0].0, 1);
        let none = build(&["", ""], &[], |_| vec![]);
        assert!(none.similar(0, 5).is_empty());
    }

    #[test]
    fn small_playlist_outscores_big_one() {
        // Pair (0,1) lives only in the small playlist; pair (0,2) only in the big one.
        let mut big = vec![0];
        big.extend(2..401); // 400 distinct tracks
        let a = build(&vec![""; 401], &[&[0, 1], &big], |_| vec![]);
        let small_w = 1.0 / 4.0f32.ln();
        let big_w = 1.0 / 402.0f32.ln();
        let scores: HashMap<usize, f32> = a.similar(0, 500).into_iter().collect();
        assert_eq!(scores[&1], small_w);
        assert_eq!(scores[&2], big_w);
        assert!(small_w > big_w);
        let rel = a.similar(0, 500);
        assert_eq!(rel[0].0, 1); // the small-playlist partner ranks first
    }

    #[test]
    fn playlist_of_401_tracks_adds_nothing() {
        let big: Vec<usize> = (0..401).collect();
        let a = build(&vec![""; 401], &[&big], |_| vec![]);
        assert!(a.similar(0, 10).is_empty());
    }

    #[test]
    fn artist_and_album_exact_scores() {
        // All three share artist S; 1 and 2 share album X.
        let a = build(&["", "X", "X"], &[], |_| vec!["S".to_string()]);
        let s: HashMap<usize, f32> = a.similar(1, 5).into_iter().collect();
        assert_eq!(s[&0], 0.9);
        assert_eq!(s[&2], 0.9 + 0.35);
        // Empty artist names and album keys are ignored.
        let b = build(&["", ""], &[], |_| vec!["".to_string()]);
        assert!(b.similar(0, 5).is_empty());
    }

    #[test]
    fn similar_excludes_self_and_is_sorted() {
        let a = build(&["A"; 4], &[], |_| vec!["S".to_string()]);
        let out = a.similar(2, 10);
        assert!(out.iter().all(|&(t, _)| t != 2));
        assert!(out.windows(2).all(|w| w[0].1.total_cmp(&w[1].1).is_ge()));
    }

    #[test]
    fn ties_break_by_lower_index() {
        let a = build(&[""; 3], &[], |_| vec!["S".to_string()]);
        assert_eq!(a.similar(0, 2), vec![(1, 0.9), (2, 0.9)]);
        // Seeds 1 (Q) and 2 (P): track 3 ties seed 1 via Q, track 0 ties seed 2 via P -> lower index first.
        let b = build(&[""; 4], &[], |i| vec![if i % 2 == 0 { "P".to_string() } else { "Q".to_string() }]);
        assert_eq!(b.similar_to_all(&[1, 2], 2), vec![(0, 0.9), (3, 0.9)]);
    }

    #[test]
    fn similar_to_all_sums_and_excludes_seeds() {
        // Seeds 0 and 2; track 3 shares S3 with both seeds (0.9 + 0.9), track 1 shares S1 with seed 0.
        let a = build(&[""; 4], &[], |i| match i {
            0 => vec!["S1".to_string(), "S3".to_string()],
            1 => vec!["S1".to_string()],
            2 => vec!["S2".to_string(), "S3".to_string()],
            _ => vec!["S3".to_string()],
        });
        assert_eq!(a.similar_to_all(&[0, 2], 10), vec![(3, 1.8), (1, 0.9)]);
        let out = a.similar_to_all(&[0, 3], 10);
        assert!(out.iter().all(|&(t, _)| t != 0 && t != 3));
    }

    #[test]
    fn drift_respects_exclude_and_is_deterministic() {
        let a = build(&[""; 6], &[&(0..6).collect::<Vec<usize>>()], |_| vec![]);
        let exclude: HashSet<usize> = (0..3).collect();
        for seed in [1u64, 2, 3, 99] {
            let t = a.drift(&[0], &exclude, seed).expect("some track");
            assert!(!exclude.contains(&t));
            assert_eq!(a.drift(&[0], &exclude, seed), Some(t));
        }
        // Varies over 50 different seeds.
        let picks: HashSet<usize> = (0..50u64).map(|s| a.drift(&[0], &exclude, s).unwrap()).collect();
        assert!(picks.len() > 1);
        // Fallback to unrelated tracks when nothing is similar.
        let b = build(&[""; 5], &[], |_| vec![]);
        let excl: HashSet<usize> = [0].into_iter().collect();
        let t = b.drift(&[0], &excl, 7).expect("fallback");
        assert_ne!(t, 0);
        // None when everything is excluded or the library is empty.
        let all: HashSet<usize> = (0..6).collect();
        assert_eq!(a.drift(&[0], &all, 1), None);
        let empty = Affinity::build(&[], &[], &[]);
        assert_eq!(empty.drift(&[0], &HashSet::new(), 1), None);
    }

    #[test]
    fn mix_has_no_duplicates_respects_len_and_is_deterministic() {
        let a = build(&[""; 10], &[&(0..10).collect::<Vec<usize>>()], |_| vec![]);
        let seeds = [0, 1];
        for seed in [5u64, 6] {
            let m = a.mix(&seeds, 6, seed);
            assert!(m.len() <= 6);
            assert_eq!(m.len(), 6); // pool of 8 similar tracks is enough
            let mut d = m.clone();
            d.sort_unstable();
            d.dedup();
            assert_eq!(d.len(), m.len());
            assert_eq!(a.mix(&seeds, 6, seed), m);
        }
        assert!(a.mix(&seeds, 0, 1).is_empty());
        // Out-of-range seeds are ignored; the mix still stays within len and distinct.
        let m = a.mix(&[99], 3, 2);
        assert!(m.len() <= 3);
        let mut d = m.clone();
        d.sort_unstable();
        d.dedup();
        assert_eq!(d.len(), m.len());
    }

    #[test]
    fn mix_separates_first_artists_when_it_can() {
        // Two artists, 5 tracks each, all in one playlist so scores tie within groups.
        let a = build(&[""; 10], &[&(0..10).collect::<Vec<usize>>()], |i| {
            vec![if i < 5 { "A".to_string() } else { "B".to_string() }]
        });
        let m = a.mix(&[0], 5, 11);
        assert_eq!(m.len(), 5);
        for w in m.windows(2) {
            assert_ne!(a.first_artist(w[0]), a.first_artist(w[1]));
        }
    }

    #[test]
    fn empty_and_out_of_range_inputs_do_not_panic() {
        let a = Affinity::build(&[], &[], &[]);
        assert_eq!(a.len(), 0);
        assert!(a.is_empty());
        assert!(a.similar(0, 5).is_empty());
        assert!(a.similar_to_all(&[0, 1], 5).is_empty());
        assert_eq!(a.drift(&[0], &HashSet::new(), 3), None);
        assert!(a.mix(&[0], 4, 3).is_empty());

        let b = build(&[""; 3], &[&[0, 9, 99]], |_| vec!["S".to_string()]);
        assert_eq!(b.len(), 3);
        assert!(!b.is_empty());
        assert!(b.similar(99, 5).is_empty());
        assert!(b.similar_to_all(&[99], 5).is_empty());
        assert!(b.mix(&[99, 0], 3, 4).len() <= 3);
    }
}