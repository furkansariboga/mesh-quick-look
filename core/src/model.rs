use crate::field::{Entry, Field, Location};
use std::borrow::Cow;
use std::fmt;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    /// A sentence for the user.
    Message(Cow<'static, str>),
}
pub type Result<T> = std::result::Result<T, Error>;

impl From<&'static str> for Error {
    fn from(s: &'static str) -> Self {
        Error::Message(Cow::Borrowed(s))
    }
}
impl From<String> for Error {
    fn from(s: String) -> Self {
        Error::Message(Cow::Owned(s))
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Cancelled => f.write_str("Cancelled"),
            Error::Message(m) => f.write_str(m),
        }
    }
}
impl std::error::Error for Error {}

pub const TOO_LARGE: &str = "The mesh is too large to preview.";

pub struct LoadOptions<'a> {
    pub cancelled: &'a dyn Fn() -> bool,
    pub deadline: Option<Instant>,
    /// Points, and also cells.
    pub max_items: usize,
    /// Faces that are drawn.
    pub max_faces: usize,
    /// Numbers in results.
    pub max_values: usize,
    /// Look for the files that an Abaqus input file includes.
    pub read_includes: bool,
}
impl Default for LoadOptions<'_> {
    fn default() -> Self {
        LoadOptions {
            cancelled: &|| false,
            deadline: Instant::now().checked_add(Duration::from_secs(60)),
            max_items: 40_000_000,
            max_faces: 4_000_000,
            max_values: 150_000_000,
            read_includes: true,
        }
    }
}
impl LoadOptions<'_> {
    pub(crate) fn check(&self) -> Result<()> {
        if (self.cancelled)() {
            Err(Error::Cancelled)
        } else if self.deadline.is_some_and(|d| Instant::now() > d) {
            Err("The file takes too long to preview.".into())
        } else {
            Ok(())
        }
    }
}

/// The entry that shows the mesh, or its groups, without results.
pub const MESH_ONLY: usize = 0;
pub const NONE: u32 = u32::MAX;

/// All colors are in one small picture. Its rows are the color scale, the gray
/// of missing values, and the colors of the groups.
pub const TEXTURE_WIDTH: usize = 256;
pub const TEXTURE_HEIGHT: usize = 4;
const SCALE_ROW: f32 = 0.5 / TEXTURE_HEIGHT as f32;
const MISSING_ROW: f32 = 1.5 / TEXTURE_HEIGHT as f32;
const GROUP_ROW: f32 = 2.5 / TEXTURE_HEIGHT as f32;

/// From low to high.
const SCALE: [[u8; 3]; 9] = [
    [44, 52, 150],
    [46, 104, 214],
    [40, 166, 222],
    [58, 198, 164],
    [128, 212, 92],
    [222, 218, 60],
    [250, 172, 44],
    [236, 100, 36],
    [184, 28, 36],
];
const PLAIN: [u8; 3] = [168, 178, 190];
const MISSING: [u8; 3] = [150, 150, 150];
const GROUPS: [[u8; 3]; 12] = [
    [104, 156, 220],
    [240, 168, 88],
    [116, 192, 124],
    [222, 116, 112],
    [160, 136, 208],
    [98, 196, 200],
    [232, 206, 98],
    [218, 142, 190],
    [168, 146, 122],
    [150, 200, 88],
    [120, 132, 168],
    [206, 176, 150],
];

/// The color of a place in the texture, blended along the row.
pub fn sample([u, v]: [f32; 2]) -> [f32; 3] {
    if v < 1.0 / TEXTURE_HEIGHT as f32 {
        let x = u.clamp(0.0, 1.0) * (SCALE.len() - 1) as f32;
        let i = (x as usize).min(SCALE.len() - 2);
        let t = x - i as f32;
        [0, 1, 2].map(|k| f32::from(SCALE[i][k]) * (1.0 - t) + f32::from(SCALE[i + 1][k]) * t)
    } else if v < 2.0 / TEXTURE_HEIGHT as f32 {
        MISSING.map(f32::from)
    } else {
        let i = (u * TEXTURE_WIDTH as f32) as usize;
        if i == 0 { PLAIN } else { GROUPS[(i - 1) % GROUPS.len()] }.map(f32::from)
    }
}
/// RGBA, top row first.
pub fn texture() -> Vec<u8> {
    let mut out = Vec::with_capacity(TEXTURE_WIDTH * TEXTURE_HEIGHT * 4);
    for y in 0..TEXTURE_HEIGHT {
        for x in 0..TEXTURE_WIDTH {
            let u = if y == 0 { x as f32 / (TEXTURE_WIDTH - 1) as f32 } else { (x as f32 + 0.5) / TEXTURE_WIDTH as f32 };
            let c = sample([u, (y as f32 + 0.5) / TEXTURE_HEIGHT as f32]);
            out.extend(c.map(|c| (c + 0.5) as u8));
            out.push(255);
        }
    }
    out
}

/// A run of vertices that belong to one face, line or point.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub first_vertex: u32,
    pub cell: u32,
    /// A surface element that lies on this face of a volume element, or `NONE`.
    pub other: u32,
}

/// What is drawn. Every face has vertices of its own, so that results per cell
/// can have sharp borders.
#[derive(Default, Debug)]
pub struct Model {
    /// Relative to `center`.
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// The point in the file, per vertex.
    pub nodes: Vec<u32>,
    pub faces: Vec<Face>,
    /// Three vertices per triangle.
    pub triangles: Vec<u32>,
    /// Two vertices per segment: the borders of the elements.
    pub edges: Vec<u32>,
    /// The part of `edges` at the border or at a sharp bend of the surface.
    pub features: Vec<u32>,
    /// Two vertices per segment: elements that are lines.
    pub lines: Vec<u32>,
    /// Elements that are points.
    pub points: Vec<u32>,
    /// The usual length of an edge.
    pub edge_length: f32,
    /// The middle of the bounding box, in the coordinates of the file.
    pub center: [f64; 3],
    pub size: [f64; 3],
    pub y_up: bool,

    pub fields: Vec<Field>,
    /// What can be shown. The first one is the mesh without results.
    pub entries: Vec<Entry>,
    pub default_entry: usize,
    /// The group of each cell, or empty.
    pub groups: Vec<u32>,
    pub group_names: Vec<String>,
    /// Use the groups of the surface elements, not of the volumes.
    pub surface_groups: bool,

    /// "Gmsh 4.1"
    pub format: String,
    pub point_count: u64,
    pub cell_count: u64,
    /// Sentences for the user about what is not shown.
    pub notes: Vec<String>,
}

impl Model {
    pub fn triangle_count(&self) -> usize {
        self.triangles.len() / 3
    }

    pub(crate) fn recenter(&mut self, origin: [f64; 3]) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mut middle = [0f32; 3];
        for k in 0..3 {
            middle[k] = ((f64::from(lo[k]) + f64::from(hi[k])) / 2.0) as f32;
            self.center[k] = origin[k] + f64::from(middle[k]);
            self.size[k] = f64::from(hi[k]) - f64::from(lo[k]);
        }
        for p in &mut self.positions {
            for k in 0..3 {
                p[k] -= middle[k];
            }
        }
    }

    fn group_of(&self, face: &Face) -> Option<usize> {
        let pick = |cell: u32| self.groups.get(cell as usize).copied().filter(|&g| g != NONE);
        let group = if self.surface_groups { pick(face.other).or_else(|| pick(face.cell)) } else { pick(face.cell) };
        group.map(|g| g as usize)
    }
    /// The groups that can be seen, with their colors.
    pub fn visible_groups(&self) -> Vec<(usize, [u8; 3])> {
        let mut seen = vec![false; self.group_names.len()];
        for g in self.faces.iter().filter_map(|f| self.group_of(f)) {
            if let Some(s) = seen.get_mut(g) {
                *s = true;
            }
        }
        (0..seen.len()).filter(|&g| seen[g]).map(|g| (g, GROUPS[g % GROUPS.len()])).collect()
    }

    /// The step to begin with: the end of a calculation.
    pub fn last_step(&self, entry: usize) -> usize {
        let field = self.entries.get(entry).and_then(|e| self.fields.get(e.field?));
        field.map_or(0, |f| f.steps.len().saturating_sub(1))
    }

    /// The smallest and the largest value.
    pub fn range(&self, entry: usize, step: usize) -> Option<[f32; 2]> {
        let e = self.entries.get(entry)?;
        let f = self.fields.get(e.field?)?;
        f.steps.get(step)?.ranges.get(e.part).copied().filter(|r| r[0] <= r[1])
    }

    /// Where the color of each vertex is in the texture.
    pub fn coordinates(&self, entry: usize, step: usize) -> Vec<[f32; 2]> {
        let mut out = Vec::with_capacity(self.positions.len());
        let ends = self.faces.iter().skip(1).map(|f| f.first_vertex).chain([self.positions.len() as u32]);
        let spans = self.faces.iter().zip(ends);
        let shown = self.entries.get(entry).and_then(|e| Some((e, self.fields.get(e.field?)?)));
        let Some((e, field)) = shown else {
            for (face, end) in spans {
                // Column 0 is the color without a group.
                let column = self.group_of(face).map_or(0, |g| 1 + g % GROUPS.len());
                out.resize(end as usize, [(column as f32 + 0.5) / TEXTURE_WIDTH as f32, GROUP_ROW]);
            }
            return out;
        };
        let [lo, hi] = self.range(entry, step).unwrap_or([0.0, 0.0]).map(f64::from);
        let place = |v: Option<f32>| {
            let v = f64::from(v.filter(|v| v.is_finite())?);
            let t = if hi > lo { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32 } else { 0.5 };
            // From the middle of the first pixel to the middle of the last one.
            Some((0.5 + t * (TEXTURE_WIDTH - 1) as f32) / TEXTURE_WIDTH as f32)
        };
        const GRAY: [f32; 2] = [0.5, MISSING_ROW];
        for (face, end) in spans {
            match field.location {
                Location::Cell => {
                    let u = place(field.value(step, face.cell, e.part)).or_else(|| place(field.value(step, face.other, e.part)));
                    out.resize(end as usize, u.map_or(GRAY, |u| [u, SCALE_ROW]));
                }
                Location::Point => {
                    let first = out.len();
                    for &node in &self.nodes[face.first_vertex as usize..end as usize] {
                        out.push(place(field.value(step, node, e.part)).map_or(GRAY, |u| [u, SCALE_ROW]));
                    }
                    // Colors can't fade into "no value".
                    if out[first..].iter().any(|c| c[1] != SCALE_ROW) {
                        out[first..].fill(GRAY);
                    }
                }
            }
        }
        out
    }
}
