//! Lane V2-TERRAINHOLES tests on invented fields and strips (AGENTS.md rule 9).

use super::*;

/// An invented 3 x 3-sample field (2 x 2 cells): cell (1, 0) hidden, cell (0, 1) flipped.
fn field() -> Heightfield {
    Heightfield {
        width: 3,
        height: 3,
        heights: vec![32768; 9],
        flags: vec![0, 1, 0, 2, 0, 0, 0, 0, 0],
    }
}

/// A strip over the whole field's grid drawing `cells` (each split by its own flag), as separate triangle pairs
/// joined by degenerate repeats, in the order the hardware rule reads back.
fn strip(f: &Heightfield, cells: &[(usize, usize)]) -> Vec<u16> {
    let lw = f.width;
    let mut out: Vec<u16> = Vec::new();
    for &(x, y) in cells {
        let a = y * lw + x;
        let (b, c, d) = (a + 1, a + lw, a + lw + 1);
        // Even triangle (p, q, r), odd triangle read as (q', p', r') from (p', q', r').
        let quad: [usize; 4] = if f.flags[y * lw + x] & 2 != 0 { [a, b, c, d] } else { [b, a, d, c] };
        let quad = quad.map(|v| v as u16);
        if let Some(&last) = out.last() {
            out.extend([last, quad[0]]);
            if out.len() % 2 == 1 {
                out.push(quad[0]);
            }
        }
        out.extend(quad);
    }
    out
}

#[test]
fn flags_are_counted_cell_by_cell() {
    let c = flag_census(&field());
    assert_eq!((c.cells, c.hidden, c.flipped, c.edge_flags), (4, 1, 1, 0));
    let mut f = field();
    f.flags[2] = 1; // last column: starts no cell
    f.flags[4] = 4 | 2;
    let c = flag_census(&f);
    assert_eq!((c.cells, c.hidden, c.flipped, c.edge_flags), (4, 1, 2, 1));
    assert_eq!(c.other_bits.get(&1), Some(&1));
}

#[test]
fn a_strip_that_follows_the_flags_agrees() {
    let f = field();
    let s = strip(&f, &[(0, 0), (0, 1), (1, 1)]);
    let c = check_strip(&f, [0, 0, 2, 2], &s).unwrap();
    assert_eq!((c.drawn, c.flipped, c.hidden), (3, 1, 1));
}

#[test]
fn a_strip_that_draws_a_hole_or_the_wrong_diagonal_is_refused() {
    let f = field();
    let s = strip(&f, &[(0, 0), (1, 0), (0, 1), (1, 1)]);
    assert!(check_strip(&f, [0, 0, 2, 2], &s).unwrap_err().contains("hides"));
    let mut g = field();
    g.flags[3] = 0;
    let s = strip(&f, &[(0, 0), (0, 1), (1, 1)]);
    assert!(check_strip(&g, [0, 0, 2, 2], &s).unwrap_err().contains("disagrees"));
    // A missing cell that is not a hole.
    let s = strip(&f, &[(0, 0), (0, 1)]);
    assert!(check_strip(&f, [0, 0, 2, 2], &s).is_err());
    // An index past the grid.
    assert!(check_strip(&f, [0, 0, 2, 2], &[0, 1, 99]).is_err());
}

#[test]
fn degenerate_triangles_are_skipped_and_odd_ones_swapped() {
    let t: Vec<[u16; 3]> = strip_triangles(&[0, 1, 2, 3, 3, 4]).collect();
    assert_eq!(t, vec![[0, 1, 2], [2, 1, 3]]);
}

#[test]
fn tiling_counts_shared_edges_overlaps_and_gaps() {
    let mut f = field();
    f.flags = vec![0; 9];
    let t = tiling(&f, &[[0, 0, 1, 2], [1, 0, 1, 2]]);
    assert_eq!((t.shared_edges, t.overlapping, t.uncovered), (1, 0, 0));
    let t = tiling(&f, &[[0, 0, 2, 1]]);
    assert_eq!((t.shared_edges, t.uncovered, t.uncovered_drawn), (0, 2, 2));
    let t = tiling(&f, &[[0, 0, 2, 2], [1, 1, 1, 1]]);
    assert_eq!(t.overlapping, 1);
}

#[test]
fn seams_pair_terrains_whose_boundaries_meet() {
    let a = vec![[0.0, 0.0, 10.0], [0.0, 100.0, 10.0]];
    let b = vec![[0.4, 0.0, 12.5], [0.0, 100.2, 10.0], [500.0, 0.0, 0.0]];
    let c = vec![[900.0, 900.0, 0.0]];
    let s = actor_seams(&[a, b, c]);
    assert_eq!(s.len(), 1);
    let (i, j, n, apart, gap) = s[0];
    assert_eq!((i, j, n, apart), (0, 1, 2, 1));
    assert!((gap - 2.5).abs() < 1e-9);
}

#[test]
fn tags_read_as_cooked_and_none_where_untagged() {
    let e = |name: &str, v: PropValue| PropEntry::new(name, 0, v, None);
    let t = terrain_tags(&[
        e("MaxTesselationLevel", PropValue::Int(4)),
        e("TesselationDistanceScale", PropValue::Float(2.0)),
        e("bMorphingEnabled", PropValue::Bool(true)),
        e("DecoLayers", PropValue::Raw(vec![])),
    ]);
    assert_eq!(t.max_tessellation, Some(4));
    assert_eq!(t.min_tessellation, None);
    assert_eq!(t.distance_scale, Some(2.0));
    assert_eq!(t.morphing, Some(true));
    assert!(t.deco_layers);
    assert_eq!(terrain_tags(&[]), TerrainTags::default());
}

#[test]
fn normal_info_holds_form_and_slice_per_layer() {
    let b = normal_info_bytes(&[(1.0, 0), (0.0, 0), (2.0, 1)]);
    assert_eq!(b.len(), NORMAL_INFO_BYTES);
    let f = |i: usize| f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
    assert_eq!((f(0), f(1)), (1.0, 0.0));
    assert_eq!((f(4), f(5)), (0.0, 0.0));
    assert_eq!((f(8), f(9)), (2.0, 1.0));
    assert_eq!(f(12), 0.0);
}
