//! The menu bar's idle icon: a calendar page showing today's date, drawn here with smooth edges
//! so it needs no image files. Black on transparent, for macOS to tint as a template.

/// Pixels per side: 3x the 18pt the menu bar shows it at.
pub const SIZE: u32 = 54;

type P = (f32, f32);

/// Each digit as strokes on a 10 by 14 grid, curves sampled into short segments.
fn digit(n: u32) -> Vec<Vec<P>> {
  // An arc around (cx, cy), from angle a to b in degrees, counter-clockwise from 3 o'clock.
  let arc = |cx: f32, cy: f32, rx: f32, ry: f32, a: f32, b: f32| -> Vec<P> {
    (0..=24)
      .map(|i| {
        let t = (a + (b - a) * i as f32 / 24.0).to_radians();
        (cx + rx * t.cos(), cy - ry * t.sin())
      })
      .collect()
  };
  let ring = |cx, cy, rx, ry| arc(cx, cy, rx, ry, 0.0, 360.0);
  match n {
    0 => vec![ring(5.0, 7.0, 3.6, 6.0)],
    1 => vec![vec![(2.6, 3.4), (5.8, 1.0), (5.8, 13.0)]],
    2 => {
      let mut s = arc(5.0, 4.4, 3.4, 3.4, 160.0, -35.0);
      s.extend([(1.4, 13.0), (8.8, 13.0)]);
      vec![s]
    }
    3 => {
      let mut s = arc(5.0, 4.0, 3.2, 3.0, 150.0, -90.0);
      s.extend(arc(5.0, 10.0, 3.4, 3.0, 90.0, -150.0));
      vec![s]
    }
    4 => vec![vec![(7.0, 13.0), (7.0, 1.0), (1.0, 9.6), (9.2, 9.6)]],
    5 => {
      let mut s = vec![(8.4, 1.0), (2.4, 1.0), (1.9, 6.6)];
      s.extend(arc(5.0, 9.4, 3.6, 3.6, 128.0, -140.0));
      vec![s]
    }
    6 => vec![
      ring(5.0, 9.6, 3.4, 3.4),
      vec![(7.9, 1.2), (5.0, 1.5), (2.7, 3.4), (1.6, 6.8), (1.6, 9.6)],
    ],
    7 => vec![vec![(1.0, 1.0), (9.0, 1.0), (3.8, 13.0)]],
    8 => vec![ring(5.0, 3.9, 2.9, 2.9), ring(5.0, 10.0, 3.4, 3.0)],
    _ => vec![
      ring(5.0, 4.4, 3.4, 3.4),
      vec![(8.4, 4.4), (8.4, 6.9), (7.4, 10.6), (5.0, 12.7), (2.1, 12.8)],
    ],
  }
}

fn to_segment(p: P, a: P, b: P) -> f32 {
  let (dx, dy) = (b.0 - a.0, b.1 - a.1);
  let len = dx * dx + dy * dy;
  let t = if len == 0.0 {
    0.0
  } else {
    (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0)
  };
  ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// Signed distance to a rounded box centred on (cx, cy) with half sizes (hx, hy).
fn round_box(p: P, c: P, half: P, r: f32) -> f32 {
  let qx = (p.0 - c.0).abs() - half.0 + r;
  let qy = (p.1 - c.1).abs() - half.1 + r;
  let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
  outside + qx.max(qy).min(0.0) - r
}

/// RGBA pixels of a calendar page showing `day`, SIZE by SIZE.
pub fn calendar(day: u32) -> Vec<u8> {
  let digits: Vec<u32> = day.to_string().chars().filter_map(|c| c.to_digit(10)).collect();
  // Digit cells: 10 by 14 grid units, narrower when there are two so they clear the sides.
  let two = digits.len() > 1;
  let (sx, sy) = (if two { 1.02 } else { 1.4 }, 1.4);
  let (cell_w, gap) = (10.0 * sx, 1.4);
  let weight = if two { 2.9 } else { 3.2 };
  let total = digits.len() as f32 * cell_w + (digits.len() as f32 - 1.0) * gap;
  let (left, top) = ((SIZE as f32 - total) / 2.0, 23.4);
  let strokes: Vec<(P, P)> = digits
    .iter()
    .enumerate()
    .flat_map(|(i, &d)| {
      let x0 = left + i as f32 * (cell_w + gap);
      digit(d)
        .into_iter()
        .flat_map(move |s| {
          let pts: Vec<P> = s.iter().map(|&(x, y)| (x0 + x * sx, top + y * sy)).collect();
          pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
        })
        .collect::<Vec<_>>()
    })
    .collect();

  let (c, half, r, line) = ((27.0, 28.5), (21.0, 20.5), 7.0, 3.4);
  let header = 16.5;
  let mut px = vec![0u8; (SIZE * SIZE * 4) as usize];
  for y in 0..SIZE {
    for x in 0..SIZE {
      let p = (x as f32 + 0.5, y as f32 + 0.5);
      let edge = round_box(p, c, half, r);
      let outline = (edge.abs() - line / 2.0).min(if p.1 < header { edge } else { f32::MAX });
      let text = strokes
        .iter()
        .map(|&(a, b)| to_segment(p, a, b))
        .fold(f32::MAX, f32::min)
        - weight / 2.0;
      let d = outline.min(text);
      let alpha = (0.5 - d).clamp(0.0, 1.0);
      px[((y * SIZE + x) * 4 + 3) as usize] = (alpha * 255.0).round() as u8;
    }
  }
  px
}

#[cfg(test)]
mod tests {
  use super::*;

  fn ink(px: &[u8]) -> usize {
    px.chunks(4).filter(|p| p[3] > 128).count()
  }

  #[test]
  fn every_day_draws_its_own_number() {
    let pages: Vec<Vec<u8>> = (1..=31).map(calendar).collect();
    for (i, p) in pages.iter().enumerate() {
      assert!(ink(p) > 300, "day {} is too faint", i + 1);
      for q in &pages[i + 1..] {
        assert_ne!(p, q);
      }
    }
    // Write them out to look at: SCHEDEE_ICON_DIR=/some/dir cargo test.
    if let Ok(dir) = std::env::var("SCHEDEE_ICON_DIR") {
      for (i, p) in pages.iter().enumerate() {
        std::fs::write(format!("{dir}/day{}.rgba", i + 1), p).unwrap();
      }
    }
  }
}
