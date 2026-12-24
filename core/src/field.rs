//! Results: numbers at the points or in the cells.

use crate::array::Array;
use crate::model::{LoadOptions, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Point,
    Cell,
}

#[derive(Debug)]
pub struct Step {
    pub time: Option<f64>,
    /// `components` numbers per point or cell. NaN: no value.
    pub values: Vec<f32>,
    /// Smallest and largest, per part. The first is above the second if there are no values.
    pub ranges: Vec<[f32; 2]>,
}

#[derive(Debug)]
pub struct Field {
    pub name: String,
    pub location: Location,
    pub components: usize,
    pub component_names: Vec<String>,
    pub steps: Vec<Step>,
    /// The file says that this one is meant to be shown.
    pub active: bool,
    /// Colors, normals, numbers of points and so on: not what a user looks for.
    pub minor: bool,
}

/// One line in the list of what can be shown.
#[derive(Debug, Clone)]
pub struct Entry {
    pub label: String,
    /// `None`: the mesh without results.
    pub field: Option<usize>,
    /// See `Field::parts`.
    pub part: usize,
}

pub const MAX_COMPONENTS: usize = 64;
const MAX_FIELDS: usize = 200;
/// Results of more steps than this are left out.
const MAX_STEPS: usize = 2000;

fn von_mises(xx: f64, yy: f64, zz: f64, xy: f64, yz: f64, xz: f64) -> f64 {
    let normal = (xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2);
    (normal / 2.0 + 3.0 * (xy * xy + yz * yz + xz * xz)).sqrt()
}

/// How many values are derived from the components: they come first.
fn derived(components: usize) -> usize {
    usize::from(matches!(components, 2 | 3 | 6 | 9))
}
fn part_value(v: &[f32], part: usize) -> f32 {
    let d = derived(v.len());
    if part >= d {
        return v.get(part - d).copied().unwrap_or(f32::NAN);
    }
    let w = |i: usize| f64::from(v[i]);
    match v.len() {
        2 => w(0).hypot(w(1)) as f32,
        3 => (w(0) * w(0) + w(1) * w(1) + w(2) * w(2)).sqrt() as f32,
        6 => von_mises(w(0), w(1), w(2), w(3), w(4), w(5)) as f32,
        // The mean of both halves, in case it is not symmetric.
        _ => von_mises(w(0), w(4), w(8), (w(1) + w(3)) / 2.0, (w(5) + w(7)) / 2.0, (w(2) + w(6)) / 2.0) as f32,
    }
}
fn part_count(components: usize) -> usize {
    derived(components) + components
}

impl Field {
    pub fn value(&self, step: usize, item: u32, part: usize) -> Option<f32> {
        let start = (item as usize).checked_mul(self.components)?;
        let v = self.steps.get(step)?.values.get(start..start.checked_add(self.components)?)?;
        Some(part_value(v, part))
    }
    fn parts(&self) -> Vec<String> {
        let own = |i: usize| self.component_names.get(i).filter(|n| !n.is_empty()).cloned();
        let usual: &[&str] = match self.components {
            1 => &[""],
            2 | 3 => &["X", "Y", "Z"],
            6 => &["XX", "YY", "ZZ", "XY", "YZ", "XZ"],
            9 => &["XX", "XY", "XZ", "YX", "YY", "YZ", "ZX", "ZY", "ZZ"],
            _ => &[],
        };
        let mut parts: Vec<String> = match self.components {
            2 | 3 => vec!["magnitude".into()],
            6 | 9 => vec!["von Mises".into()],
            _ => vec![],
        };
        let name = |i: usize| own(i).unwrap_or_else(|| usual.get(i).map_or_else(|| (i + 1).to_string(), |s| s.to_string()));
        parts.extend((0..self.components).map(name));
        parts
    }
}

fn looks_minor(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("vtk") || n.ends_with("ids") || n.ends_with("id") || ["normals", "color", "colors", "rgb", "rgba", "rank", "procid"].contains(&&n[..])
}

/// Fills `values` from an array with `items` tuples.
pub fn copy(array: &Array, items: usize, components: usize, select: Option<&[u32]>, values: &mut [f32]) {
    for (i, out) in values.chunks_exact_mut(components).enumerate() {
        let item = select.map_or(i, |s| s[i] as usize);
        if item < items {
            for (k, v) in out.iter_mut().enumerate() {
                *v = array.float(item * components + k) as f32;
            }
        }
    }
}

/// All results of a file, with a limit for their memory.
pub struct Fields {
    pub list: Vec<Field>,
    left: usize,
    pub skipped: usize,
}
impl Fields {
    pub fn new(options: &LoadOptions) -> Self {
        Fields { list: Vec::new(), left: options.max_values, skipped: 0 }
    }

    /// Asks for the memory of some values. False: there is too much already.
    pub fn reserve(&mut self, items: usize, components: usize) -> bool {
        let n = items.checked_mul(components).filter(|&n| n <= self.left && (1..=MAX_COMPONENTS).contains(&components));
        self.left -= n.unwrap_or(0);
        self.skipped += usize::from(n.is_none());
        n.is_some()
    }
    pub fn allocate(&mut self, items: usize, components: usize) -> Option<Vec<f32>> {
        self.reserve(items, components).then(|| vec![f32::NAN; items * components])
    }

    /// The same name, place and number of components make one field with several steps.
    pub fn add(&mut self, name: String, location: Location, components: usize, time: Option<f64>, values: Vec<f32>) -> Option<&mut Field> {
        let known = self.list.iter().position(|f| f.name == name && f.location == location && f.components == components);
        let i = match known {
            Some(i) if self.list[i].steps.len() < MAX_STEPS => i,
            None if self.list.len() < MAX_FIELDS => {
                let minor = looks_minor(&name);
                self.list.push(Field { name, location, components, component_names: vec![], steps: vec![], active: false, minor });
                self.list.len() - 1
            }
            _ => {
                self.skipped += 1;
                return None;
            }
        };
        self.list[i].steps.push(Step { time, values, ranges: vec![] });
        Some(&mut self.list[i])
    }

    /// Copies an array of a file. `select` has the numbers of the wanted items.
    #[allow(clippy::too_many_arguments)]
    pub fn add_array(
        &mut self,
        name: String,
        location: Location,
        components: usize,
        time: Option<f64>,
        array: &Array,
        items: usize,
        select: Option<&[u32]>,
    ) -> Option<&mut Field> {
        if components == 0 || array.len() / components < items || items == 0 {
            self.skipped += 1; // damaged
            return None;
        }
        let mut values = self.allocate(select.map_or(items, |s| s.len()), components)?;
        copy(array, items, components, select, &mut values);
        self.add(name, location, components, time, values)
    }

    /// Sorts the steps, and finds the ranges.
    pub fn finish(mut self, options: &LoadOptions) -> Result<(Vec<Field>, usize)> {
        for f in &mut self.list {
            f.steps.sort_by(|a, b| a.time.unwrap_or(0.0).total_cmp(&b.time.unwrap_or(0.0)));
            let parts = part_count(f.components);
            for s in &mut f.steps {
                options.check()?;
                s.ranges = vec![[f32::INFINITY, f32::NEG_INFINITY]; parts];
                for v in s.values.chunks_exact(f.components) {
                    for (part, r) in s.ranges.iter_mut().enumerate() {
                        let x = part_value(v, part);
                        if x.is_finite() {
                            *r = [r[0].min(x), r[1].max(x)];
                        }
                    }
                }
            }
        }
        self.list.retain(|f| f.steps.iter().any(|s| s.ranges.iter().any(|r| r[0] <= r[1])));
        Ok((self.list, self.skipped))
    }
}

/// The list for the user, and the entry to begin with.
pub fn entries(fields: &[Field], has_groups: bool) -> (Vec<Entry>, usize) {
    let mut list = vec![Entry { label: if has_groups { "Mesh by group" } else { "Mesh" }.into(), field: None, part: 0 }];
    let mut best = (0, 0);
    for (i, f) in fields.iter().enumerate() {
        let twins = fields.iter().filter(|o| o.name == f.name).count() > 1;
        let place = match f.location {
            _ if !twins => "",
            Location::Point => " (points)",
            Location::Cell => " (cells)",
        };
        let first = list.len();
        for (part, p) in f.parts().into_iter().enumerate() {
            let label = if p.is_empty() { format!("{}{place}", f.name) } else { format!("{}{place}, {p}", f.name) };
            list.push(Entry { label, field: Some(i), part });
        }
        // Von Mises only means something for stresses.
        let name = f.name.to_lowercase();
        let stress = name == "s" || ["stress", "sigma", "cauchy"].iter().any(|s| name.contains(s));
        let part = if matches!(f.components, 6 | 9) && !stress { 1 } else { 0 };
        let changes = f.steps.last().is_some_and(|s| s.ranges.get(part).is_some_and(|r| r[0] < r[1]));
        let score = if !changes { 0 } else if f.minor { 1 } else if f.active { 3 } else { 2 };
        if score > best.0 {
            best = (score, first + part);
        }
    }
    (list, best.1)
}
