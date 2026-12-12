//! Crude stroke matching against tuinazookey_kanjivg.tsv.
//!
//! Each reference character is a list of strokes in a 0..100 box. Drawn
//! strokes are resampled, normalized to the same box, and compared by mean
//! point distance. This is a lookup aid, not a full recognizer.

use std::sync::OnceLock;

type Stroke = Vec<(f32, f32)>;

fn db_path() -> Option<std::path::PathBuf> {
    let dir = std::path::Path::new(&crate::dll_path_public()).parent()?.to_path_buf();
    ["tuinazookey_kanjivg.tsv", "kanjivg.tsv"]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|p| p.exists())
}

/// Bundled stroke data. The same format as the optional external file.
const BUNDLED: &str = include_str!("../data/kanjivg.tsv");

fn parse_db(body: &str, out: &mut Vec<(char, Vec<Stroke>)>) {
    for line in body.lines() {
        let mut it = line.split('\t');
        let Some(ch) = it.next().and_then(|s| s.chars().next()) else { continue };
        let Some(data) = it.next() else { continue };
        let mut strokes = Vec::new();
        for part in data.split('/') {
            let mut pts = Vec::new();
            for xy in part.split_whitespace() {
                let mut c = xy.split(',');
                let x = c.next().and_then(|v| v.parse::<f32>().ok());
                let y = c.next().and_then(|v| v.parse::<f32>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    pts.push((x, y));
                }
            }
            if pts.len() >= 2 {
                let ints: Vec<(i32, i32)> = pts.iter().map(|&(x, y)| (x as i32, y as i32)).collect();
                strokes.push(resample(&ints, 16));
            }
        }
        if !strokes.is_empty() {
            out.push((ch, strokes));
        }
    }
}

/// 試験用: 同梱の表だけ (DLLの隣のファイルを混ぜない)。
#[cfg(test)]
fn bundled_db() -> Vec<(char, Vec<Stroke>)> {
    let mut out = Vec::new();
    parse_db(BUNDLED, &mut out);
    out
}

fn load() -> &'static Vec<(char, Vec<Stroke>)> {
    static DB: OnceLock<Vec<(char, Vec<Stroke>)>> = OnceLock::new();
    DB.get_or_init(|| {
        // A file next to the DLL can extend or override the bundled table.
        let mut out = Vec::new();
        if let Some(path) = db_path() {
            if let Ok(body) = std::fs::read_to_string(path) {
                parse_db(&body, &mut out);
            }
        }
        parse_db(BUNDLED, &mut out);
        let mut seen = std::collections::HashSet::new();
        out.retain(|(ch, _)| seen.insert(*ch));
        out
    })
}

fn resample(stroke: &[(i32, i32)], n: usize) -> Stroke {
    if stroke.is_empty() {
        return Vec::new();
    }
    let mut pts: Vec<(f32, f32)> = stroke.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
    if pts.len() == 1 {
        pts.push(pts[0]);
    }
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
    }
    if total <= 0.0 {
        return vec![pts[0]; n];
    }
    let step = total / (n as f32 - 1.0);
    let mut out = vec![pts[0]];
    let mut dist = 0.0;
    let mut i = 1;
    let mut target = step;
    while i < pts.len() && out.len() < n {
        let seg = ((pts[i].0 - pts[i - 1].0).powi(2) + (pts[i].1 - pts[i - 1].1).powi(2)).sqrt();
        if dist + seg >= target {
            let t = if seg > 0.0 { (target - dist) / seg } else { 0.0 };
            out.push((
                pts[i - 1].0 + (pts[i].0 - pts[i - 1].0) * t,
                pts[i - 1].1 + (pts[i].1 - pts[i - 1].1) * t,
            ));
            target += step;
        } else {
            dist += seg;
            i += 1;
        }
    }
    while out.len() < n {
        out.push(*pts.last().unwrap());
    }
    out
}

fn normalize(pts: &mut Stroke, width: f32, height: f32, minx: f32, miny: f32) {
    for p in pts {
        let x = if width > 0.5 { 5.0 + (p.0 - minx) / width * 90.0 } else { 50.0 };
        let y = if height > 0.5 { 5.0 + (p.1 - miny) / height * 90.0 } else { 50.0 };
        *p = (x, y);
    }
}

fn direction_hist(stroke: &[(f32, f32)]) -> [f32; 8] {
    let mut h = [0.0f32; 8];
    for w in stroke.windows(2) {
        let dx = w[1].0 - w[0].0;
        let dy = w[1].1 - w[0].1;
        if dx.abs() < 0.01 && dy.abs() < 0.01 {
            continue;
        }
        let mut ang = dy.atan2(dx);
        if ang < 0.0 {
            ang += std::f32::consts::TAU;
        }
        let bin = ((ang / std::f32::consts::TAU) * 8.0) as usize % 8;
        h[bin] += 1.0;
    }
    let total: f32 = h.iter().sum();
    if total > 0.0 {
        for v in h.iter_mut() {
            *v /= total;
        }
    }
    h
}

fn curvature(stroke: &[(f32, f32)]) -> f32 {
    let mut sum = 0.0;
    let mut cnt = 0.0;
    for w in stroke.windows(3) {
        let a1 = (w[1].1 - w[0].1).atan2(w[1].0 - w[0].0);
        let a2 = (w[2].1 - w[1].1).atan2(w[2].0 - w[1].0);
        let mut d = a2 - a1;
        while d > std::f32::consts::PI { d -= std::f32::consts::TAU; }
        while d < -std::f32::consts::PI { d += std::f32::consts::TAU; }
        sum += d.abs();
        cnt += 1.0;
    }
    if cnt > 0.0 { sum / cnt } else { 0.0 }
}

fn centroid(stroke: &[(f32, f32)]) -> (f32, f32) {
    if stroke.is_empty() {
        return (0.0, 0.0);
    }
    let n = stroke.len() as f32;
    let sx: f32 = stroke.iter().map(|p| p.0).sum();
    let sy: f32 = stroke.iter().map(|p| p.1).sum();
    (sx / n, sy / n)
}

fn hist_distance(a: &[f32; 8], b: &[f32; 8]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).sum::<f32>() * 0.5
}

fn dtw_distance(a: &[(f32, f32)], b: &[(f32, f32)]) -> f32 {
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        return 1e9;
    }
    let mut prev = vec![f32::MAX; m];
    let mut cur = vec![0.0f32; m];
    for i in 0..n {
        for j in 0..m {
            let dx = a[i].0 - b[j].0;
            let dy = (a[i].1 - b[j].1) * 2.0;
            let d = (dx * dx + dy * dy).sqrt();
            let best = if i == 0 && j == 0 {
                0.0
            } else if i == 0 {
                cur[j - 1]
            } else if j == 0 {
                prev[j]
            } else {
                prev[j].min(prev[j - 1]).min(cur[j - 1])
            };
            cur[j] = d + best;
        }
        prev.copy_from_slice(&cur);
    }
    prev[m - 1] / n.max(m) as f32
}

fn stroke_distance(a: &Stroke, b: &[(f32, f32)]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 1e9;
    }
    let pos = dtw_distance(a, b);
    let ha = direction_hist(a);
    let hb = direction_hist(b);
    let mut ep = 0.0;
    let mut cnt = 0.0;
    let n = a.len().min(b.len());
    for idx in [0usize, n - 1] {
        if idx < a.len() && idx < b.len() {
            let dx = a[idx].0 - b[idx].0;
            let dy = (a[idx].1 - b[idx].1) * 2.0;
            ep += (dx * dx + dy * dy).sqrt();
            cnt += 1.0;
        }
    }
    let ep = if cnt > 0.0 { ep / cnt } else { 0.0 };
    let len_a: f32 = a.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum();
    let len_b: f32 = b.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum();
    let len_pen = (len_a - len_b).abs() * 0.25;
    let curv_pen = (curvature(a) - curvature(b)).abs() * 4.0;
    pos + hist_distance(&ha, &hb) * 20.0 + ep * 0.7 + len_pen + curv_pen
}

/// Return up to `limit` characters whose reference strokes are closest.
pub fn recognize(input: &[Vec<(i32, i32)>], limit: usize) -> Vec<String> {
    recognize_in(load(), input, limit)
}

fn bbox(input: &[Vec<(i32, i32)>]) -> (f32, f32, f32, f32) {
    let mut minx = f32::MAX;
    let mut miny = f32::MAX;
    let mut maxx = f32::MIN;
    let mut maxy = f32::MIN;
    for s in input {
        for &(x, y) in s {
            minx = minx.min(x as f32);
            miny = miny.min(y as f32);
            maxx = maxx.max(x as f32);
            maxy = maxy.max(y as f32);
        }
    }
    (minx, miny, maxx, maxy)
}

/// Join a stroke to the previous one when its start touches the previous end.
fn merge_strokes(input: &[Vec<(i32, i32)>]) -> Vec<Vec<(i32, i32)>> {
    let (minx, miny, maxx, maxy) = bbox(input);
    let gap = (maxx - minx).max(maxy - miny) * 0.08;
    let mut merged: Vec<Vec<(i32, i32)>> = Vec::new();
    for stroke in input {
        if let Some(last) = merged.last_mut() {
            if let (Some(&a), Some(&b)) = (last.last(), stroke.first()) {
                let d = (((a.0 - b.0) as f32).powi(2) + ((a.1 - b.1) as f32).powi(2)).sqrt();
                if d <= gap {
                    last.extend_from_slice(stroke);
                    continue;
                }
            }
        }
        merged.push(stroke.clone());
    }
    merged
}

/// Score every character against one stroke sequence.
fn score_variant(db: &[(char, Vec<Stroke>)], input: &[Vec<(i32, i32)>]) -> Vec<(f32, char)> {
    let (minx, miny, maxx, maxy) = bbox(input);
    let width = maxx - minx;
    let height = maxy - miny;
    let drawn: Vec<Stroke> = input
        .iter()
        .map(|s| {
            let mut r = resample(s, 16);
            normalize(&mut r, width, height, minx, miny);
            r
        })
        .collect();

    let mut scored: Vec<(f32, char)> = Vec::new();
    for (ch, strokes) in db {
        let penalty = (strokes.len() as i32 - drawn.len() as i32).unsigned_abs() as f32 * 100.0;
        if (strokes.len() as i32 - drawn.len() as i32).abs() > 1 {
            continue;
        }
        let mut used = vec![false; strokes.len()];
        let mut total = 0.0;
        let mut matched: Vec<Stroke> = Vec::new();
        for d in &drawn {
            let mut best = 1e9;
            let mut best_i = 0;
            let mut best_r: Stroke = Vec::new();
            for (i, r) in strokes.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let dist = stroke_distance(d, r);
                if dist < best {
                    best = dist;
                    best_i = i;
                    best_r = r.clone();
                }
            }
            used[best_i] = true;
            if !best_r.is_empty() {
                matched.push(best_r);
            }
            total += best;
        }
        // Character-level feature: relative position of the first two strokes.
        if drawn.len() >= 2 && matched.len() >= 2 {
            let c0 = centroid(&drawn[0]);
            let c1 = centroid(&drawn[1]);
            let r0 = centroid(&matched[0]);
            let r1 = centroid(&matched[1]);
            let dvx = (c1.0 - c0.0) - (r1.0 - r0.0);
            let dvy = (c1.1 - c0.1) - (r1.1 - r0.1);
            total += (dvx * dvx + dvy * dvy).sqrt() * 0.6;
        }
        scored.push((total / drawn.len() as f32 + penalty, *ch));
    }
    scored
}

fn recognize_in(db: &[(char, Vec<Stroke>)], input: &[Vec<(i32, i32)>], limit: usize) -> Vec<String> {
    if input.is_empty() {
        return Vec::new();
    }
    // Score the drawing as-is and with touching strokes joined. Joining helps
    // box corners, while keeping them apart helps characters like水whose
    // separate strokes share a point. Keep each character's better score.
    let mut variants: Vec<Vec<Vec<(i32, i32)>>> = vec![input.to_vec()];
    let merged = merge_strokes(input);
    if merged != *input {
        variants.push(merged);
    }
    let mut best: std::collections::HashMap<char, f32> = std::collections::HashMap::new();
    for v in &variants {
        for (score, ch) in score_variant(db, v) {
            let e = best.entry(ch).or_insert(f32::MAX);
            if score < *e {
                *e = score;
            }
        }
    }
    let mut scored: Vec<(f32, char)> = best.into_iter().map(|(ch, s)| (s, ch)).collect();
    scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = Vec::new();
    for (_, ch) in scored {
        let s = ch.to_string();
        if !out.contains(&s) {
            out.push(s);
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::recognize;

    #[test]
    fn person_and_box() {
        let person = vec![
            vec![(50, 5), (46, 25), (38, 44), (28, 62), (15, 79), (0, 92)],
            vec![(39, 49), (50, 60), (62, 70), (74, 80), (86, 89), (100, 95)],
        ];
        let got = recognize(&person, 4);
        let codes: Vec<Vec<u32>> = got.iter().map(|s| s.chars().map(|c| c as u32).collect()).collect();
        println!("person top chars = {:?}", codes);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{4eba}"), "top {:?}", got);

        let boxchar = vec![
            vec![(5, 18), (7, 44), (10, 76), (12, 91)],
            vec![(5, 18), (37, 14), (69, 10), (100, 14), (93, 45), (86, 77)],
            vec![(12, 83), (44, 81), (76, 79), (91, 78)],
        ];
        let got = recognize(&boxchar, 4);
        let codes: Vec<Vec<u32>> = got.iter().map(|s| s.chars().map(|c| c as u32).collect()).collect();
        println!("box top chars = {:?}", codes);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{53e3}"), "top {:?}", got);
    }

    #[test]
    fn three_strokes() {
        let input = vec![
            vec![(0, 20), (50, 20), (100, 20)],
            vec![(0, 50), (50, 50), (100, 50)],
            vec![(0, 80), (50, 80), (100, 80)],
        ];
        let got = recognize(&input, 4);
        let codes: Vec<Vec<u32>> = got
            .iter()
            .map(|s| s.chars().map(|c| c as u32).collect())
            .collect();
        println!("three horizontal top chars = {:?}", codes);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{4e09}"), "top {:?}", got);
    }

    #[test]
    fn two_strokes() {
        let ni = vec![vec![(0, 30), (50, 30), (100, 30)], vec![(0, 70), (50, 70), (100, 70)]];
        let got = recognize(&ni, 4);
        let codes: Vec<Vec<u32>> = got
            .iter()
            .map(|s| s.chars().map(|c| c as u32).collect())
            .collect();
        println!("two horizontal top chars = {:?}", codes);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{4e8c}"), "top {:?}", got);
    }

    #[test]
    fn horizontal_stroke() {
        let input = vec![vec![(0, 50), (50, 50), (100, 50)]];
        let got = recognize(&input, 4);
        println!("horizontal top = {:?}", got);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{4e00}"), "top {:?}", got);
    }

    #[test]
    fn curved_shapes() {
        let db = super::bundled_db();

        let sui = vec![
            vec![(50, 5), (50, 30), (50, 55), (50, 80), (46, 92), (36, 96)],
            vec![(48, 45), (38, 60), (26, 74), (14, 86), (4, 94)],
            vec![(82, 22), (72, 30), (62, 36), (52, 42)],
            vec![(52, 42), (62, 55), (72, 68), (82, 80), (94, 90)],
        ];
        let got = super::recognize_in(&db, &sui, 4);
        println!("sui -> {:?}", got);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{6c34}"), "{:?}", got);

        let shin = vec![
            vec![(5, 49), (4, 54), (4, 60), (3, 65), (2, 71), (0, 76)],
            vec![(22, 44), (31, 62), (46, 75), (64, 83), (84, 83), (90, 72)],
            vec![(45, 16), (46, 20), (48, 23), (50, 26), (53, 28), (55, 26)],
            vec![(87, 21), (91, 24), (94, 27), (96, 30), (98, 34), (100, 38)],
        ];
        let got = super::recognize_in(&db, &shin, 4);
        println!("shin -> {:?}", got);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{5fc3}"), "{:?}", got);

        let uma = vec![
            vec![(19, 4), (21, 16), (21, 27), (21, 39), (20, 51), (20, 62)],
            vec![(22, 7), (34, 6), (45, 4), (56, 3), (68, 1), (79, 0)],
            vec![(49, 5), (50, 15), (50, 26), (49, 36), (49, 46), (49, 56)],
            vec![(22, 25), (33, 23), (44, 22), (55, 21), (66, 19), (77, 18)],
            vec![(22, 42), (33, 40), (44, 39), (55, 38), (66, 36), (77, 35)],
            vec![(22, 60), (49, 57), (75, 54), (96, 61), (89, 87), (73, 93)],
            vec![(6, 75), (6, 79), (6, 84), (5, 88), (5, 92), (4, 96)],
            vec![(25, 73), (28, 76), (29, 79), (30, 83), (31, 86), (32, 90)],
            vec![(46, 69), (48, 72), (50, 75), (51, 78), (52, 81), (53, 84)],
            vec![(67, 65), (69, 68), (71, 70), (73, 73), (75, 76), (76, 80)],
        ];
        let got = super::recognize_in(&db, &uma, 4);
        println!("uma -> {:?}", got);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{99ac}"), "{:?}", got);
    }

    #[test]
    fn corner_split_strokes() {
        let db = super::bundled_db();
        let hi = vec![
            vec![(100, 50), (100, 100), (100, 150)],
            vec![(100, 50), (140, 50), (178, 50)],
            vec![(178, 50), (178, 100), (178, 150)],
            vec![(100, 100), (140, 100), (178, 100)],
            vec![(100, 150), (140, 150), (178, 150)],
        ];
        let got = super::recognize_in(&db, &hi, 4);
        println!("hi split -> {:?}", got);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{65e5}"), "{:?}", got);

        let me = vec![
            vec![(100, 42), (100, 100), (100, 160)],
            vec![(100, 42), (140, 42), (176, 42)],
            vec![(176, 42), (176, 100), (176, 160)],
            vec![(100, 82), (140, 82), (176, 82)],
            vec![(100, 121), (140, 121), (176, 121)],
            vec![(100, 160), (140, 160), (176, 160)],
        ];
        let got = super::recognize_in(&db, &me, 4);
        println!("me split -> {:?}", got);
        assert_eq!(got.first().map(|s| s.as_str()), Some("\u{76ee}"), "{:?}", got);
    }

    #[test]
    fn bundled_coverage() {
        let db = super::bundled_db();
        let cases: Vec<(&str, Vec<Vec<(i32, i32)>>, &str)> = vec![
            (
                "ten",
                vec![
                    vec![(6, 50), (50, 49), (96, 47)],
                    vec![(49, 2), (49, 50), (49, 98)],
                ],
                "\u{5341}",
            ),
            (
                "kawa",
                vec![
                    vec![(20, 8), (14, 50), (8, 96)],
                    vec![(50, 6), (50, 50), (50, 96)],
                    vec![(84, 8), (88, 50), (94, 95)],
                ],
                "\u{5ddd}",
            ),
            (
                "yama",
                vec![
                    vec![(48, 8), (48, 56)],
                    vec![(22, 44), (22, 90), (50, 90), (80, 90)],
                    vec![(80, 44), (80, 90)],
                ],
                "\u{5c71}",
            ),
            (
                "den",
                vec![
                    vec![(16, 12), (16, 50), (16, 90)],
                    vec![(16, 12), (50, 9), (86, 12), (86, 50), (86, 90)],
                    vec![(16, 50), (50, 50), (86, 50)],
                    vec![(50, 10), (50, 50), (50, 90)],
                    vec![(16, 90), (50, 90), (86, 90)],
                ],
                "\u{7530}",
            ),
            (
                "me",
                vec![
                    vec![(22, 8), (22, 50), (22, 92)],
                    vec![(22, 8), (50, 8), (80, 8), (80, 50), (80, 92)],
                    vec![(22, 36), (50, 36), (80, 36)],
                    vec![(22, 64), (50, 64), (80, 64)],
                    vec![(22, 92), (50, 92), (80, 92)],
                ],
                "\u{76ee}",
            ),
            (
                "ou",
                vec![
                    vec![(10, 14), (50, 14), (90, 14)],
                    vec![(20, 50), (50, 50), (80, 50)],
                    vec![(8, 86), (50, 86), (92, 86)],
                    vec![(50, 14), (50, 50), (50, 86)],
                ],
                "\u{738b}",
            ),
            (
                "naka",
                vec![
                    vec![(20, 20), (20, 80)],
                    vec![(20, 20), (80, 20), (80, 80)],
                    vec![(20, 80), (80, 80)],
                    vec![(50, 2), (50, 50), (50, 98)],
                ],
                "\u{4e2d}",
            ),
            (
                "ki",
                vec![
                    vec![(8, 34), (50, 34), (92, 34)],
                    vec![(50, 8), (50, 50), (50, 96)],
                    vec![(50, 42), (32, 62), (14, 94)],
                    vec![(50, 42), (68, 62), (86, 94)],
                ],
                "\u{6728}",
            ),
            (
                "dai",
                vec![
                    vec![(6, 40), (50, 36), (90, 34)],
                    vec![(41, 2), (40, 30), (34, 52), (24, 74), (10, 94)],
                    vec![(44, 40), (60, 56), (76, 74), (92, 94)],
                ],
                "\u{5927}",
            ),
        ];
        for (name, strokes, want) in cases {
            let got = super::recognize_in(&db, &strokes, 4);
            println!("{} -> {:?}", name, got);
            assert_eq!(
                got.first().map(|s| s.as_str()),
                Some(want),
                "{} {:?}",
                name,
                got
            );
        }
    }

    #[test]
    fn vertical_stroke() {
        let input = vec![vec![(50, 0), (50, 50), (50, 100)]];
        let got = recognize(&input, 8);
        println!("vertical top = {:?}", got);
        assert!(got.iter().any(|c| c == "丨"), "丨not in {:?}", got);
    }
}















/// 字の画数 (KanjiVGの筆の数)。意味パネルで使う。
pub fn stroke_count(c: char) -> Option<usize> {
    static COUNTS: OnceLock<std::collections::HashMap<char, u8>> = OnceLock::new();
    let m = COUNTS.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        for line in BUNDLED.lines() {
            let mut it = line.split('\t');
            let (Some(ch), Some(data)) = (it.next().and_then(|s| s.chars().next()), it.next()) else { continue };
            m.entry(ch).or_insert((data.matches('/').count() + 1).min(255) as u8);
        }
        m
    });
    m.get(&c).map(|n| *n as usize)
}
