//! Force-directed star map layout.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub weight: f32,
}

/// Edges between artists that share playlists. `members` lists the artist indices of each playlist (duplicates allowed, out-of-range ignored).
/// Each playlist with 2..=120 distinct artists adds 1.0 / ln(2.0 + distinct) to every pair in it. For each artist only its `keep`
/// strongest edges survive (an edge survives if EITHER end keeps it). Ties break on the lower other index. a < b in the output,
/// sorted by (a, b), no duplicates.
pub fn edges(n: usize, members: &[Vec<usize>], keep: usize) -> Vec<Edge> {
    let mut totals: HashMap<(usize, usize), f32> = HashMap::new();
    for playlist in members {
        let mut seen = vec![false; n];
        let mut distinct = 0usize;
        for &idx in playlist {
            if idx < n && !seen[idx] {
                seen[idx] = true;
                distinct += 1;
            }
        }
        if !(2..=120).contains(&distinct) {
            continue;
        }
        let w = 1.0 / (2.0 + distinct as f32).ln();
        for i in 0..n {
            if !seen[i] {
                continue;
            }
            for j in (i + 1)..n {
                if seen[j] {
                    *totals.entry((i, j)).or_insert(0.0) += w;
                }
            }
        }
    }

    // Per artist keep only its `keep` strongest edges; ties break on the lower other index.
    let mut per_artist: Vec<Vec<(usize, f32)>> = vec![Vec::new(); n];
    for (&(a, b), &w) in &totals {
        per_artist[a].push((b, w));
        per_artist[b].push((a, w));
    }
    let mut kept: HashSet<(usize, usize)> = HashSet::new();
    for (artist, list) in per_artist.iter().enumerate() {
        let mut sorted = list.clone();
        sorted.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal).then(x.0.cmp(&y.0)));
        for &(other, _) in sorted.iter().take(keep) {
            kept.insert(if artist < other { (artist, other) } else { (other, artist) });
        }
    }

    let mut out: Vec<Edge> = totals
        .into_iter()
        .filter(|(pair, _)| kept.contains(pair))
        .map(|((a, b), weight)| Edge { a, b, weight })
        .collect();
    out.sort_by(|x, y| x.a.cmp(&y.a).then(x.b.cmp(&y.b)));
    out
}

/// Push apart any pair closer than `sep`, both ends equally.
fn push_apart(x: &mut [f32], y: &mut [f32], sep: f32, passes: usize) {
    let n = x.len();
    for _ in 0..passes {
        for i in 0..n {
            for j in (i + 1)..n {
                let mut ddx = x[i] - x[j];
                let mut ddy = y[i] - y[j];
                let d2 = ddx * ddx + ddy * ddy;
                if d2 >= sep * sep {
                    continue;
                }
                if d2 < 1e-12 {
                    // Coincident: deterministic escape direction derived from the indices.
                    let ang = ((i.wrapping_mul(31) ^ j.wrapping_mul(17)) as f32) * 2.399_963;
                    ddx = ang.cos();
                    ddy = ang.sin();
                    x[i] += ddx * sep * 0.5;
                    y[i] += ddy * sep * 0.5;
                    x[j] -= ddx * sep * 0.5;
                    y[j] -= ddy * sep * 0.5;
                    continue;
                }
                let dist = d2.sqrt();
                let push = (sep - dist) * 0.5 / dist;
                ddx *= push;
                ddy *= push;
                x[i] += ddx;
                y[i] += ddy;
                x[j] -= ddx;
                y[j] -= ddy;
            }
        }
    }
}

/// Even out the crowding of a finished layout so single stars can be told
/// apart: each star moves toward the radius it would have in an evenly filled
/// disc, keeping its direction, and then close neighbours are pushed apart.
pub fn spread(points: &mut [[f32; 2]], amount: f32) {
    let n = points.len();
    if n < 3 {
        return;
    }
    let mut order: Vec<usize> = (0..n).collect();
    let radius = |p: &[f32; 2]| p[0].hypot(p[1]);
    order.sort_by(|a, b| radius(&points[*a]).total_cmp(&radius(&points[*b])).then(a.cmp(b)));
    for (rank, star) in order.into_iter().enumerate() {
        let from = radius(&points[star]);
        if from > 1e-6 {
            let even = ((rank as f32 + 0.5) / n as f32).sqrt();
            let scale = (from + (even - from) * amount) / from;
            points[star] = points[star].map(|v| v * scale);
        }
    }
    let (mut x, mut y): (Vec<f32>, Vec<f32>) = points.iter().map(|p| (p[0], p[1])).unzip();
    push_apart(&mut x, &mut y, 1.15 / (n as f32).sqrt(), 80);
    let farthest = x.iter().zip(&y).map(|(x, y)| x.hypot(*y)).fold(1e-6, f32::max);
    for (point, (x, y)) in points.iter_mut().zip(x.into_iter().zip(y)) {
        *point = [x / farthest, y / farthest];
    }
}

/// Positions for n stars, centred on the origin and scaled so the farthest star is at distance 1.0 (all zeros-safe: n = 0 gives an empty
/// Vec, n = 1 gives [0, 0]). Deterministic: the same input gives the same output.
pub fn layout(n: usize, edges: &[Edge], iterations: usize) -> Vec<[f32; 2]> {
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![[0.0, 0.0]];
    }

    let mut x = vec![0.0f32; n];
    let mut y = vec![0.0f32; n];
    // Sunflower spiral start gives every star a distinct, well-spread seed.
    for i in 0..n {
        let r = (((i as f32) + 0.5) / n as f32).sqrt();
        let a = (i as f32) * 2.399_963;
        x[i] = r * a.cos();
        y[i] = r * a.sin();
    }

    let k = 1.0 / (n as f32).sqrt();
    let k2 = k * k;
    let sep = 0.55 * k;

    let mut edges_local: Vec<(usize, usize, f32)> = edges
        .iter()
        .filter(|e| e.a < n && e.b < n && e.a != e.b)
        .map(|e| (e.a, e.b, e.weight.min(2.0)))
        .collect();
    edges_local.sort_by(|l, r| l.0.cmp(&r.0).then(l.1.cmp(&r.1)));

    let mut dx = vec![0.0f32; n];
    let mut dy = vec![0.0f32; n];
    let niter = iterations.max(1);
    for t in 0..niter {
        dx.fill(0.0);
        dy.fill(0.0);
        // Every pair repels with k*k/d; each edge attracts with d*d/k * min(weight, 2).
        for i in 0..n {
            let xi = x[i];
            let yi = y[i];
            for j in (i + 1)..n {
                let mut ddx = xi - x[j];
                let mut ddy = yi - y[j];
                let d2 = ddx * ddx + ddy * ddy;
                let dist = if d2 > 1e-8 { d2.sqrt() } else { 1e-4 };
                let rep = k2 / dist;
                ddx /= dist;
                ddy /= dist;
                dx[i] += ddx * rep;
                dy[i] += ddy * rep;
                dx[j] -= ddx * rep;
                dy[j] -= ddy * rep;
            }
        }
        for &(a, b, w) in &edges_local {
            let ddx = x[a] - x[b];
            let ddy = y[a] - y[b];
            let dist = (ddx * ddx + ddy * ddy).sqrt().max(1e-4);
            let att = dist * dist / k * w;
            let ux = ddx / dist;
            let uy = ddy / dist;
            dx[a] -= ux * att;
            dy[a] -= uy * att;
            dx[b] += ux * att;
            dy[b] += uy * att;
        }
        // Weak gravity keeps disconnected components from flying away.
        for i in 0..n {
            let d = x[i].hypot(y[i]);
            if d > 0.0 {
                let g = 0.6 * k * d;
                dx[i] -= (x[i] / d) * g;
                dy[i] -= (y[i] / d) * g;
            }
        }
        let temp = if niter == 1 {
            0.1
        } else {
            0.1 + (0.002 - 0.1) * (t as f32) / ((niter - 1) as f32)
        };
        for i in 0..n {
            let m = dx[i].hypot(dy[i]);
            if m > temp {
                let s = temp / m;
                dx[i] *= s;
                dy[i] *= s;
            }
            x[i] += dx[i];
            y[i] += dy[i];
        }
    }

    push_apart(&mut x, &mut y, sep, 30);

    // Centre and scale so the farthest star sits at distance 1.0.
    let mut mx = 0.0f64;
    let mut my = 0.0f64;
    for i in 0..n {
        mx += x[i] as f64;
        my += y[i] as f64;
    }
    mx /= n as f64;
    my /= n as f64;
    let mut max_r = 0.0f32;
    for i in 0..n {
        x[i] -= mx as f32;
        y[i] -= my as f32;
        let r = x[i].hypot(y[i]);
        if r > max_r {
            max_r = r;
        }
    }
    if max_r > 0.0 && max_r.is_finite() {
        for i in 0..n {
            x[i] /= max_r;
            y[i] /= max_r;
        }
    }
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(n);
    for i in 0..n {
        let mut p = [x[i], y[i]];
        for v in p.iter_mut() {
            if !v.is_finite() {
                *v = 0.0;
            }
        }
        out.push(p);
    }
    out
}

/// Minimum spanning tree over the given stars by distance, as index pairs into `points`, for drawing a constellation.
/// `stars` may contain duplicates and out-of-range indices, which are ignored. Fewer than 2 distinct stars gives an empty Vec.
pub fn constellation(points: &[[f32; 2]], stars: &[usize]) -> Vec<(usize, usize)> {
    let mut uniq: Vec<usize> = Vec::new();
    let mut seen = vec![false; points.len()];
    for &s in stars {
        if s < points.len() && !seen[s] {
            seen[s] = true;
            uniq.push(s);
        }
    }
    if uniq.len() < 2 {
        return Vec::new();
    }
    uniq.sort_unstable();

    // Prim from the lowest index; the nearest tree point wins, ties on the lower point index.
    let mut in_tree = vec![false; points.len()];
    let mut mst: Vec<(usize, usize)> = Vec::new();
    in_tree[uniq[0]] = true;
    for _ in 1..uniq.len() {
        let mut next = 0usize;
        let mut next_from = 0usize;
        let mut best_d = f32::MAX;
        for &p in &uniq {
            if !in_tree[p] {
                continue;
            }
            for &q in &uniq {
                if in_tree[q] {
                    continue;
                }
                let dx = points[p][0] - points[q][0];
                let dy = points[p][1] - points[q][1];
                let d2 = dx * dx + dy * dy;
                if d2 < best_d {
                    best_d = d2;
                    next = q;
                    next_from = p;
                }
            }
        }
        mst.push((next_from.min(next), next_from.max(next)));
        in_tree[next] = true;
    }
    mst.sort();
    mst
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_sums_weights_and_ignores_bad_input() {
        // [0,1] has 2 distinct -> 1/ln(4); [0,1,2] has 3 distinct -> 1/ln(5) per pair.
        let n = 3;
        let members = vec![vec![0, 1], vec![0, 1, 2]];
        let out = edges(n, &members, usize::MAX);
        let w2 = 1.0 / (2.0 + 2.0f32).ln();
        let w3 = 1.0 / (2.0 + 3.0f32).ln();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], Edge { a: 0, b: 1, weight: w2 + w3 });
        assert_eq!(out[1], Edge { a: 0, b: 2, weight: w3 });
        assert_eq!(out[2], Edge { a: 1, b: 2, weight: w3 });

        // Duplicates and out-of-range indices are ignored: [0,0,1,5,1] with n=3 -> {0,1}, weight 1/ln(4).
        let members2 = vec![vec![0, 0, 1, 5, 1]];
        let out2 = edges(3, &members2, usize::MAX);
        assert_eq!(out2, vec![Edge { a: 0, b: 1, weight: w2 }]);

        // A single-artist playlist and a 121-artist playlist are ignored.
        let big: Vec<usize> = (0..121).collect();
        let out3 = edges(130, &[vec![0], big.clone()], usize::MAX);
        assert!(out3.is_empty());

        // Exactly 120 distinct artists still counts: C(120,2) edges, all 1/ln(122).
        let out4 = edges(130, &[big[..120].to_vec()], usize::MAX);
        assert_eq!(out4.len(), 120 * 119 / 2);
        let w120 = 1.0 / (2.0 + 120.0f32).ln();
        assert_eq!(out4[0], Edge { a: 0, b: 1, weight: w120 });
    }

    #[test]
    fn edges_keep_prunes_weakest_per_artist() {
        // Playlist [0,1,2]: pairs (0,1),(0,2),(1,2) at 1/ln(5). Playlist [0,3]: (0,3) at 1/ln(4).
        let members = vec![vec![0, 1, 2], vec![0, 3]];
        let out = edges(4, &members, 1);
        // Node 0 keeps (0,3); node 1 keeps (0,1) over (1,2) on the tie; node 2 keeps (0,2);
        // (1,2) is dropped by both ends.
        let got: Vec<(usize, usize)> = out.iter().map(|e| (e.a, e.b)).collect();
        assert_eq!(got, vec![(0, 1), (0, 2), (0, 3)]);
    }

    #[test]
    fn layout_clusters_two_groups() {
        // Two fully connected groups of 6, no cross edges.
        let mut es = Vec::new();
        for off in [0usize, 6] {
            for i in 0..6 {
                for j in (i + 1)..6 {
                    es.push(Edge { a: off + i, b: off + j, weight: 1.0 });
                }
            }
        }
        let pts = layout(12, &es, 250);
        assert_eq!(pts.len(), 12);
        let mean = |pairs: &[(usize, usize)]| -> f32 {
            let mut s = 0.0f64;
            for &(a, b) in pairs {
                let dx = pts[a][0] - pts[b][0];
                let dy = pts[a][1] - pts[b][1];
                s += (dx * dx + dy * dy) as f64;
            }
            (s / pairs.len() as f64).sqrt() as f32
        };
        let mut inside = Vec::new();
        for off in [0usize, 6] {
            for i in 0..6 {
                for j in (i + 1)..6 {
                    inside.push((off + i, off + j));
                }
            }
        }
        let mut cross = Vec::new();
        for i in 0..6 {
            for j in 6..12 {
                cross.push((i, j));
            }
        }
        let di = mean(&inside);
        let dc = mean(&cross);
        assert!(di < 0.5 * dc, "intra {di} vs cross {dc}");
    }

    #[test]
    fn layout_is_deterministic_and_spread() {
        let a = layout(60, &[], 50);
        let b = layout(60, &[], 50);
        assert_eq!(a, b);
        for p in &a {
            assert!(p[0].is_finite() && p[1].is_finite());
        }
        let mut max_r = 0.0f32;
        let mut min_d = f32::MAX;
        for i in 0..60 {
            max_r = max_r.max(a[i][0].hypot(a[i][1]));
            for j in (i + 1)..60 {
                let dx = a[i][0] - a[j][0];
                let dy = a[i][1] - a[j][1];
                min_d = min_d.min(dx.hypot(dy));
            }
        }
        assert!((max_r - 1.0).abs() < 1e-3, "max radius {max_r}");
        assert!(min_d > 0.01, "min distance {min_d}");
    }

    #[test]
    fn layout_small_n() {
        assert!(layout(0, &[], 10).is_empty());
        assert_eq!(layout(1, &[], 10), vec![[0.0, 0.0]]);
        let two = layout(2, &[Edge { a: 0, b: 1, weight: 1.0 }], 10);
        assert_eq!(two.len(), 2);
        assert!(two[0][0].is_finite() && two[1][1].is_finite());
    }

    #[test]
    fn layout_ignores_bad_edges() {
        let es = vec![
            Edge { a: 0, b: 5, weight: 1.0 },
            Edge { a: 1, b: 1, weight: 1.0 },
            Edge { a: 2, b: 0, weight: 1.0 },
        ];
        let pts = layout(3, &es, 20);
        assert_eq!(pts.len(), 3);
        for p in &pts {
            assert!(p[0].is_finite() && p[1].is_finite());
        }
        let max_r = pts.iter().map(|p| p[0].hypot(p[1])).fold(0.0f32, f32::max);
        assert!((max_r - 1.0).abs() < 1e-3);
    }

    #[test]
    fn constellation_connects_neighbours() {
        let pts = vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]];
        let mst = constellation(&pts, &[0, 1, 2, 3]);
        assert_eq!(mst.len(), 3);
        assert_eq!(mst, vec![(0, 1), (1, 2), (2, 3)]);

        // Duplicates and out-of-range indices are ignored: {0,1,3} -> 2 pairs.
        let mst2 = constellation(&pts, &[3, 1, 1, 9, 0]);
        assert_eq!(mst2.len(), 2);
        let pairs: HashSet<(usize, usize)> = mst2.iter().copied().collect();
        assert!(pairs.contains(&(0, 1)) && pairs.contains(&(1, 3)));

        assert!(constellation(&pts, &[2]).is_empty());
        assert!(constellation(&pts, &[]).is_empty());
    }

    #[test]
    fn spreading_separates_a_crowd_and_stays_in_the_disc() {
        let mut points: Vec<[f32; 2]> = (0..200)
            .map(|i| [(i % 14) as f32 * 1e-3, (i / 14) as f32 * 1e-3])
            .collect();
        points.push([1.0, 0.0]);
        spread(&mut points, 0.6);
        let mut closest = f32::MAX;
        for (i, a) in points.iter().enumerate() {
            assert!(a[0].hypot(a[1]) <= 1.0001);
            for b in &points[i + 1..] {
                closest = closest.min((a[0] - b[0]).hypot(a[1] - b[1]));
            }
        }
        assert!(closest > 0.015, "{closest}");
    }
}
