//! Regular grids. Only their outside is stored, because the inside of a grid
//! can be far larger than what can be drawn.

use crate::element::Element;
use crate::mesh::Mesh;
use crate::model::{Result, NONE};

/// Faces along one side of the block. Larger sides are drawn with fewer.
const MAX_SIDE: usize = 500;

/// The numbers of the points and cells that were stored, for the results.
pub struct Selection {
    pub points: Vec<u32>,
    pub cells: Vec<u32>,
    pub all_points: usize,
    pub all_cells: usize,
    /// The grid has an inside, which was left out.
    pub is_solid: bool,
}

/// The number of points and cells of a grid. `None`: not possible, or too many.
pub fn counts(dimensions: [i64; 3]) -> Option<(usize, usize)> {
    let mut points = 1usize;
    let mut cells = 1usize;
    for d in dimensions {
        let d = usize::try_from(d).ok().filter(|&d| d > 0)?;
        points = points.checked_mul(d)?;
        cells = cells.checked_mul((d - 1).max(1))?;
    }
    (points < NONE as usize).then_some((points, cells))
}

/// 0, step, 2 step, … and the last one.
fn stations(n: usize) -> Vec<usize> {
    let step = (n - 1).div_ceil(MAX_SIDE).max(1);
    let mut s: Vec<usize> = (0..n - 1).step_by(step).collect();
    s.push(n - 1);
    s
}

/// Adds the outside of a grid. `point` gives the place of a point from its three indices.
pub fn add(mesh: &mut Mesh, dimensions: [i64; 3], point: impl Fn([usize; 3]) -> [f64; 3]) -> Result<Selection> {
    let Some((all_points, all_cells)) = counts(dimensions) else {
        return Err("The size of the grid is damaged, or it is too large to preview.".into());
    };
    let d = dimensions.map(|d| d as usize);
    let c = d.map(|d| (d - 1).max(1));
    let point_number = |i: [usize; 3]| (i[0] + d[0] * (i[1] + d[1] * i[2])) as u32;
    let cell_number = |i: [usize; 3]| {
        let i = [0, 1, 2].map(|k| i[k].min(c[k] - 1));
        (i[0] + c[0] * (i[1] + c[1] * i[2])) as u32
    };
    let wide: Vec<usize> = (0..3).filter(|&k| d[k] > 1).collect();
    let mut out = Selection { points: vec![], cells: vec![], all_points, all_cells, is_solid: wide.len() == 3 };
    match wide[..] {
        [] => {
            let p = mesh.add_point(point([0; 3]))?;
            mesh.add_element(Element::Point, &[p], NONE)?;
            out.points.push(0);
            out.cells.push(0);
        }
        [k] => {
            let mut before = None;
            for i in stations(d[k]) {
                let mut at = [0; 3];
                at[k] = i;
                let p = mesh.add_point(point(at))?;
                out.points.push(point_number(at));
                if let Some((b, cell)) = before {
                    mesh.add_element(Element::Line, &[b, p], NONE)?;
                    out.cells.push(cell);
                }
                before = Some((p, cell_number(at)));
            }
        }
        _ => {
            for normal in 0..3 {
                let sides: &[usize] = match (wide.len(), d[normal]) {
                    (3, n) => &[0, n - 1],
                    (_, 1) => &[0],
                    _ => continue,
                };
                let (u, v) = ((normal + 1) % 3, (normal + 2) % 3);
                let (us, vs) = (stations(d[u]), stations(d[v]));
                if us.len() < d[u] || vs.len() < d[v] {
                    mesh.note("The grid is drawn with fewer lines than it has.");
                }
                for &side in sides {
                    let first = mesh.points.len() as u32;
                    let place = |i: usize, j: usize| {
                        let mut at = [0; 3];
                        (at[normal], at[u], at[v]) = (side, us[i], vs[j]);
                        at
                    };
                    for j in 0..vs.len() {
                        for i in 0..us.len() {
                            mesh.add_point(point(place(i, j)))?;
                            out.points.push(point_number(place(i, j)));
                        }
                    }
                    let n = us.len() as u32;
                    for j in 0..vs.len() as u32 - 1 {
                        for i in 0..n - 1 {
                            let p = first + i + n * j;
                            let mut ring = [p, p + 1, p + 1 + n, p + n];
                            if side == 0 {
                                ring.reverse(); // to face outward
                            }
                            mesh.add_element(Element::Quad4, &ring, NONE)?;
                            out.cells.push(cell_number(place(i as usize, j as usize)));
                        }
                    }
                }
            }
        }
    }
    *mesh.total_points.get_or_insert(0) += all_points as u64;
    *mesh.total_cells.get_or_insert(0) += all_cells as u64;
    Ok(out)
}
