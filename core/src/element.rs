//! The shapes of elements: which nodes make their faces. Nodes are numbered as
//! VTK does it, with the nodes in the middle of the edges last.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Element {
    Point,
    /// Any number of points.
    Points,
    /// Two or more nodes in a row.
    Line,
    Tri3,
    Tri6,
    Quad4,
    Quad8,
    Polygon,
    /// Triangles, each of which shares two points with the one before.
    Strip,
    Tet4,
    Tet10,
    Hex8,
    Hex20,
    Wedge6,
    Wedge15,
    Pyramid5,
    Pyramid13,
    PentagonalPrism,
    HexagonalPrism,
    /// The number of faces, and then for each face the number of its nodes and the nodes.
    Polyhedron,
    /// Keeps its number, but can't be drawn.
    Unknown,
    /// Not meant to be seen.
    Hidden,
}
use Element::*;

/// The corners in a ring, and the nodes between each one and the next.
type Shape = (&'static [u8], &'static [u8]);

const TET4: &[Shape] = &[(&[0, 2, 1], &[]), (&[0, 1, 3], &[]), (&[1, 2, 3], &[]), (&[2, 0, 3], &[])];
const TET10: &[Shape] = &[(&[0, 2, 1], &[6, 5, 4]), (&[0, 1, 3], &[4, 8, 7]), (&[1, 2, 3], &[5, 9, 8]), (&[2, 0, 3], &[6, 7, 9])];
const HEX8: &[Shape] =
    &[(&[0, 3, 2, 1], &[]), (&[4, 5, 6, 7], &[]), (&[0, 1, 5, 4], &[]), (&[1, 2, 6, 5], &[]), (&[2, 3, 7, 6], &[]), (&[3, 0, 4, 7], &[])];
const HEX20: &[Shape] = &[
    (&[0, 3, 2, 1], &[11, 10, 9, 8]),
    (&[4, 5, 6, 7], &[12, 13, 14, 15]),
    (&[0, 1, 5, 4], &[8, 17, 12, 16]),
    (&[1, 2, 6, 5], &[9, 18, 13, 17]),
    (&[2, 3, 7, 6], &[10, 19, 14, 18]),
    (&[3, 0, 4, 7], &[11, 16, 15, 19]),
];
const WEDGE6: &[Shape] = &[(&[0, 2, 1], &[]), (&[3, 4, 5], &[]), (&[0, 1, 4, 3], &[]), (&[1, 2, 5, 4], &[]), (&[2, 0, 3, 5], &[])];
const WEDGE15: &[Shape] = &[
    (&[0, 2, 1], &[8, 7, 6]),
    (&[3, 4, 5], &[9, 10, 11]),
    (&[0, 1, 4, 3], &[6, 13, 9, 12]),
    (&[1, 2, 5, 4], &[7, 14, 10, 13]),
    (&[2, 0, 3, 5], &[8, 12, 11, 14]),
];
const PYRAMID5: &[Shape] = &[(&[0, 3, 2, 1], &[]), (&[0, 1, 4], &[]), (&[1, 2, 4], &[]), (&[2, 3, 4], &[]), (&[3, 0, 4], &[])];
const PYRAMID13: &[Shape] = &[
    (&[0, 3, 2, 1], &[8, 7, 6, 5]),
    (&[0, 1, 4], &[5, 10, 9]),
    (&[1, 2, 4], &[6, 11, 10]),
    (&[2, 3, 4], &[7, 12, 11]),
    (&[3, 0, 4], &[8, 9, 12]),
];
const PENTAGONAL: &[Shape] = &[
    (&[0, 4, 3, 2, 1], &[]),
    (&[5, 6, 7, 8, 9], &[]),
    (&[0, 1, 6, 5], &[]),
    (&[1, 2, 7, 6], &[]),
    (&[2, 3, 8, 7], &[]),
    (&[3, 4, 9, 8], &[]),
    (&[4, 0, 5, 9], &[]),
];
const HEXAGONAL: &[Shape] = &[
    (&[0, 5, 4, 3, 2, 1], &[]),
    (&[6, 7, 8, 9, 10, 11], &[]),
    (&[0, 1, 7, 6], &[]),
    (&[1, 2, 8, 7], &[]),
    (&[2, 3, 9, 8], &[]),
    (&[3, 4, 10, 9], &[]),
    (&[4, 5, 11, 10], &[]),
    (&[5, 0, 6, 11], &[]),
];

impl Element {
    /// The number of nodes, where it is always the same.
    pub fn nodes(self) -> Option<usize> {
        Some(match self {
            Point => 1,
            Tri3 => 3,
            Tri6 | Wedge6 => 6,
            Quad4 | Tet4 => 4,
            Quad8 | Hex8 => 8,
            Tet10 | PentagonalPrism => 10,
            Hex20 => 20,
            Wedge15 => 15,
            Pyramid5 => 5,
            Pyramid13 => 13,
            HexagonalPrism => 12,
            Points | Line | Polygon | Strip | Polyhedron | Unknown | Hidden => return None,
        })
    }
    pub fn dimension(self) -> u8 {
        match self {
            Point | Points | Unknown | Hidden => 0,
            Line => 1,
            Tri3 | Tri6 | Quad4 | Quad8 | Polygon | Strip => 2,
            _ => 3,
        }
    }
    fn shapes(self) -> &'static [Shape] {
        match self {
            Tet4 => TET4,
            Tet10 => TET10,
            Hex8 => HEX8,
            Hex20 => HEX20,
            Wedge6 => WEDGE6,
            Wedge15 => WEDGE15,
            Pyramid5 => PYRAMID5,
            Pyramid13 => PYRAMID13,
            PentagonalPrism => PENTAGONAL,
            HexagonalPrism => HEXAGONAL,
            Tri6 => &[(&[0, 1, 2], &[3, 4, 5])],
            Quad8 => &[(&[0, 1, 2, 3], &[4, 5, 6, 7])],
            _ => &[],
        }
    }

    /// Calls `visit` with a number for each face. `face` takes that number.
    pub fn each_face(self, nodes: &[u32], mut visit: impl FnMut(u32)) {
        match self {
            Tri3 | Quad4 | Polygon => visit(0),
            Strip => (0..nodes.len().saturating_sub(2) as u32).for_each(visit),
            Polyhedron => {
                let mut at = 1;
                for _ in 0..nodes.first().copied().unwrap_or(0) {
                    let Some(&n) = nodes.get(at) else { break };
                    let next = at + 1 + n as usize;
                    if next > nodes.len() {
                        break;
                    }
                    visit(at as u32); // so that finding a face takes no search
                    at = next;
                }
            }
            _ => (0..self.shapes().len() as u32).for_each(visit),
        }
    }

    /// Puts the nodes of a face into `corners` and `middles`. `middles` is empty
    /// or as long as `corners`. False: there is no such face.
    pub fn face(self, nodes: &[u32], face: u32, corners: &mut Vec<u32>, middles: &mut Vec<u32>) -> bool {
        corners.clear();
        middles.clear();
        let f = face as usize;
        match self {
            Tri3 | Quad4 | Polygon => corners.extend(nodes),
            Strip => match nodes.get(f..f + 3) {
                // Every second one is the other way round.
                Some(t) if f % 2 == 1 => corners.extend([t[1], t[0], t[2]]),
                Some(t) => corners.extend(t),
                None => return false,
            },
            Polyhedron => match nodes.get(f).and_then(|&n| nodes.get(f + 1..f + 1 + n as usize)) {
                Some(ring) => corners.extend(ring),
                None => return false,
            },
            _ => {
                let Some((c, m)) = self.shapes().get(f) else { return false };
                if self.nodes().is_some_and(|n| nodes.len() < n) {
                    return false;
                }
                corners.extend(c.iter().map(|&i| nodes[i as usize]));
                middles.extend(m.iter().map(|&i| nodes[i as usize]));
            }
        }
        corners.len() >= 3
    }
}
