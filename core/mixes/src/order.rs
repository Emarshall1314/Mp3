//! Ordering helpers any generator can use (docs/AUTO_MIXES.md §3): musical flow (tempo, key and
//! energy close from one track to the next), keeping consecutive album tracks together, an energy
//! curve, a colour gradient, and spacing artists apart.

use crate::keys::Key;
use crate::snapshot::Track;

/// How far apart two tempos are, counting half and double time as the same tempo: |log2| of the
/// closest ratio, so 120 → 126 is about 0.07 and 120 → 60 is 0.
pub fn tempo_distance(a: f32, b: f32) -> f32 {
    if a <= 0.0 || b <= 0.0 {
        return 0.5;
    }
    [1.0f32, 2.0, 0.5]
        .iter()
        .map(|r| (a * r / b).log2().abs())
        .fold(f32::MAX, f32::min)
}

/// The cost of playing `b` right after `a`: tempo, key and energy, each 0–1-ish. Unknown features
/// cost a middling amount, so they neither attract nor repel.
pub fn step_cost(a: &Track, b: &Track) -> f32 {
    let tempo = match (a.f.bpm, b.f.bpm) {
        (Some(x), Some(y)) => (tempo_distance(x, y) / 0.15).min(1.0),
        _ => 0.5,
    };
    let key = match (a.f.key, b.f.key) {
        (Some(x), Some(y)) => f32::from(Key::distance(x, y)) / 6.0,
        _ => 0.5,
    };
    let energy = match (a.f.energy, b.f.energy) {
        (Some(x), Some(y)) => ((x - y).abs() / 0.3).min(1.0),
        _ => 0.5,
    };
    0.4 * tempo + 0.35 * key + 0.25 * energy
}

/// Runs of tracks that belong together: consecutive tracks of one album (by disc and track number)
/// stay adjacent and in order. Returns groups of indexes into `items`, each in album order.
pub fn album_blocks(items: &[&Track]) -> Vec<Vec<usize>> {
    let mut idx: Vec<usize> = (0..items.len()).collect();
    idx.sort_by_key(|&i| {
        let t = items[i];
        (
            t.album_id,
            t.disc_no.unwrap_or(1),
            t.track_no.unwrap_or(i32::MAX),
        )
    });
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    for i in idx {
        let t = items[i];
        let joins = blocks.last().and_then(|b| b.last()).is_some_and(|&j| {
            let p = items[j];
            t.album_id.is_some()
                && p.album_id == t.album_id
                && p.disc_no.unwrap_or(1) == t.disc_no.unwrap_or(1)
                && matches!((p.track_no, t.track_no), (Some(a), Some(b)) if b == a + 1)
        });
        if joins {
            if let Some(b) = blocks.last_mut() {
                b.push(i);
            }
        } else {
            blocks.push(vec![i]);
        }
    }
    blocks
}

/// Orders tracks for smooth flow: blocks of consecutive album tracks stay together; blocks are
/// chained greedily from a seeded start by step cost, then improved by 2-opt. Returns indexes into
/// `items`.
pub fn flow(items: &[&Track], seed: u64) -> Vec<usize> {
    if items.len() <= 2 {
        return (0..items.len()).collect();
    }
    let blocks = album_blocks(items);
    let n = blocks.len();
    let first = |b: &Vec<usize>| items[b[0]];
    let last = |b: &Vec<usize>| items[*b.last().unwrap_or(&b[0])];
    let cost = |a: usize, b: usize| step_cost(last(&blocks[a]), first(&blocks[b]));
    let start = (seed % n as u64) as usize;
    let mut path = vec![start];
    let mut used = vec![false; n];
    used[start] = true;
    while path.len() < n {
        let cur = *path.last().unwrap_or(&start);
        let next = (0..n)
            .filter(|&j| !used[j])
            .min_by(|&a, &b| cost(cur, a).total_cmp(&cost(cur, b)))
            .unwrap_or(0);
        used[next] = true;
        path.push(next);
    }
    // 2-opt on the open path (reversing a stretch reverses its blocks' order, not their insides).
    if n <= 120 {
        let mut improved = true;
        let mut rounds = 0;
        while improved && rounds < 20 {
            improved = false;
            rounds += 1;
            for i in 0..n.saturating_sub(2) {
                for k in i + 1..n - 1 {
                    let (a, b) = (path[i], path[i + 1]);
                    let (c, d) = (path[k], path[k + 1]);
                    let before = cost(a, b) + cost(c, d);
                    let after = cost(a, c) + cost(b, d);
                    if after + 1e-6 < before {
                        path[i + 1..=k].reverse();
                        improved = true;
                    }
                }
            }
        }
    }
    path.into_iter().flat_map(|b| blocks[b].clone()).collect()
}

/// Places tracks along an energy curve from `from` to `to` (Wind Down: falling). Tracks are taken
/// in the curve's direction, and each next one is the smoothest step (tempo, key, energy) among
/// the few closest on the curve, so the shape holds without big jumps.
pub fn energy_curve(items: &[&Track], from: f32, to: f32) -> Vec<usize> {
    let mut remaining: Vec<usize> = (0..items.len()).collect();
    let e = |i: usize| items[i].f.energy.unwrap_or((from + to) / 2.0);
    if from >= to {
        remaining.sort_by(|&a, &b| e(b).total_cmp(&e(a)));
    } else {
        remaining.sort_by(|&a, &b| e(a).total_cmp(&e(b)));
    }
    let mut out = Vec::with_capacity(items.len());
    while !remaining.is_empty() {
        let pick = match out.last() {
            None => 0,
            Some(&prev) => (0..remaining.len().min(4))
                .min_by(|&a, &b| {
                    step_cost(items[prev], items[remaining[a]])
                        .total_cmp(&step_cost(items[prev], items[remaining[b]]))
                })
                .unwrap_or(0),
        };
        out.push(remaining.remove(pick));
    }
    out
}

/// Orders by cover shade: from dark to light within the colour, drifting by hue.
pub fn gradient(items: &[&Track]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..items.len()).collect();
    idx.sort_by(|&a, &b| {
        let (ta, tb) = (items[a], items[b]);
        let ka = (ta.f.colour_l.unwrap_or(0.5), ta.f.colour_h.unwrap_or(0.0));
        let kb = (tb.f.colour_l.unwrap_or(0.5), tb.f.colour_h.unwrap_or(0.0));
        ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
    });
    idx
}

/// Moves tracks so no artist comes twice within `gap` tracks, disturbing the order as little as
/// possible (a later track is pulled forward). Blocks of consecutive album tracks are left as they
/// are when `keep_albums` is set, since they are one artist by nature.
pub fn space_artists(order: &mut Vec<&Track>, gap: usize, keep_albums: bool) {
    if gap <= 1 {
        return;
    }
    let same_block = |a: &Track, b: &Track| {
        keep_albums
            && a.album_id.is_some()
            && a.album_id == b.album_id
            && matches!((a.track_no, b.track_no), (Some(x), Some(y)) if y == x + 1)
    };
    let mut i = 1;
    while i < order.len() {
        let clash = (i.saturating_sub(gap - 1)..i)
            .any(|j| order[j].artist == order[i].artist && !same_block(order[i - 1], order[i]));
        if clash {
            // The nearest later track whose artist isn't in the window.
            let window: Vec<&str> = order[i.saturating_sub(gap - 1)..i]
                .iter()
                .map(|t| t.artist.as_str())
                .collect();
            if let Some(k) =
                (i + 1..order.len()).find(|&k| !window.contains(&order[k].artist.as_str()))
            {
                let t = order.remove(k);
                order.insert(i, t);
            }
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::Feat;

    fn track(id: i64, artist: &str, bpm: f32, key: &str, energy: f32) -> Track {
        Track {
            id,
            uid: format!("u{id}"),
            artist: artist.into(),
            f: Feat {
                bpm: Some(bpm),
                bpm_conf: 1.0,
                key: Key::parse(key),
                key_conf: 1.0,
                energy: Some(energy),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn half_and_double_time_are_close() {
        assert!(tempo_distance(120.0, 60.0) < 1e-6);
        assert!(tempo_distance(85.0, 170.0) < 1e-6);
        assert!(tempo_distance(120.0, 126.0) < 0.08);
        assert!(tempo_distance(120.0, 90.0) > 0.4);
    }

    #[test]
    fn flow_chains_similar_tracks() {
        // Two clusters: slow C major and fast F# major. Flow visits one cluster, then the other,
        // crossing between them once.
        let ts: Vec<Track> = (0..8)
            .map(|i| {
                if i % 2 == 0 {
                    track(i, &format!("a{i}"), 80.0 + i as f32, "C", 0.2)
                } else {
                    track(i, &format!("a{i}"), 170.0 + i as f32, "F#", 0.9)
                }
            })
            .collect();
        let refs: Vec<&Track> = ts.iter().collect();
        let order = flow(&refs, 3);
        assert_eq!(order.len(), 8);
        let crossings = order
            .windows(2)
            .filter(|w| (refs[w[0]].id % 2) != (refs[w[1]].id % 2))
            .count();
        assert_eq!(crossings, 1, "{order:?}");
    }

    #[test]
    fn album_runs_stay_together_in_order() {
        let mut ts: Vec<Track> = (0..6).map(|i| track(i, "x", 100.0, "C", 0.5)).collect();
        for (i, t) in ts.iter_mut().enumerate().take(3) {
            t.album_id = Some(1);
            t.track_no = Some(i as i32 + 4);
        }
        let refs: Vec<&Track> = ts.iter().collect();
        let order = flow(&refs, 1);
        let pos: Vec<usize> = (0..3)
            .map(|i| order.iter().position(|&o| o == i).unwrap_or(99))
            .collect();
        assert_eq!(pos[1], pos[0] + 1);
        assert_eq!(pos[2], pos[1] + 1);
    }

    #[test]
    fn artists_are_spaced() {
        let ts: Vec<Track> = ["a", "a", "a", "b", "c", "d", "e", "f", "g"]
            .iter()
            .enumerate()
            .map(|(i, a)| track(i as i64, a, 100.0, "C", 0.5))
            .collect();
        let mut order: Vec<&Track> = ts.iter().collect();
        space_artists(&mut order, 4, false);
        for w in order.windows(4) {
            let a = w.iter().filter(|t| t.artist == "a").count();
            assert!(
                a <= 1,
                "{:?}",
                order.iter().map(|t| &t.artist).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn energy_curve_falls() {
        let ts: Vec<Track> = [0.3, 0.9, 0.1, 0.6, 0.5]
            .iter()
            .enumerate()
            .map(|(i, &e)| track(i as i64, "x", 100.0, "C", e))
            .collect();
        let refs: Vec<&Track> = ts.iter().collect();
        let order = energy_curve(&refs, 0.6, 0.1);
        let energies: Vec<f32> = order
            .iter()
            .map(|&i| refs[i].f.energy.unwrap_or(0.0))
            .collect();
        assert_eq!(energies, [0.9, 0.6, 0.5, 0.3, 0.1]);
    }
}
