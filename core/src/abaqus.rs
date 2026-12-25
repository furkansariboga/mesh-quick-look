//! Input files of Abaqus and CalculiX: the keywords that describe the mesh.
//! Written from the public descriptions of the keywords.

use crate::element::Element;
use crate::mesh::Mesh;
use crate::model::{Result, NONE, TOO_LARGE};
use crate::scan::{self, Cursor};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

const MAX_INCLUDES: usize = 200;
const MAX_INCLUDE_DEPTH: usize = 8;
const MAX_INCLUDED_BYTES: u64 = 1_500_000_000;

/// The element, the number of its nodes in the file, and the fewest that are enough.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kind {
    element: Element,
    nodes: usize,
    least: usize,
}

/// What a name such as C3D8R stands for.
fn kind(name: &str) -> Option<Kind> {
    use Element::*;
    let name = name.to_ascii_uppercase();
    let of = |element: Element, nodes: usize| Some(Kind { element, nodes, least: nodes });
    // The number at the start of the rest of the name.
    let number = |rest: &str| rest.bytes().take_while(u8::is_ascii_digit).try_fold(0usize, |n, b| n.checked_mul(10)?.checked_add(usize::from(b - b'0')));
    let after = |prefixes: &[&str]| prefixes.iter().find_map(|p| name.strip_prefix(p)).and_then(number).filter(|&n| n > 0);

    if let Some(n) = after(&["DCC3D", "DC3D", "AC3D", "C3D", "COH3D", "CSS", "EMC3D", "Q3D", "SC", "F3D", "FC3D", "PC3D", "DGAP", "EC3D"]) {
        return match n {
            4 => of(Tet4, 4),
            5 => of(Pyramid5, 5),
            6 => of(Wedge6, 6),
            8 => of(Hex8, 8),
            10 => of(Tet10, 10),
            15 if name.contains('V') => Some(Kind { element: Wedge15, nodes: 18, least: 15 }),
            15 => of(Wedge15, 15),
            20 => of(Hex20, 20),
            27 => Some(Kind { element: Hex20, nodes: 27, least: 20 }),
            _ => None,
        };
    }
    match &name[..] {
        "STRI65" => return of(Tri6, 6),
        "MASS" | "ROTARYI" | "HEATCAP" | "PC3D" => return of(Point, 1),
        "SPRING1" | "DASHPOT1" => return of(Point, 1),
        "SPRING2" | "DASHPOT2" | "SPRINGA" | "DASHPOTA" | "CONN3D2" | "CONN2D2" | "GAPUNI" | "GAPCYL" | "GAPSPHER" => return of(Line, 2),
        _ => {}
    }
    // Lines in space, and lines that stand for a surface.
    for (prefixes, extra) in [(&["PIPE", "ELBOW", "FRAME", "B"][..], true), (&["T2D", "T3D", "R2D", "RB2D", "RB3D", "DC1D", "DCC1D", "AC1D"][..], false)] {
        if let Some(rest) = prefixes.iter().find_map(|p| name.strip_prefix(p)).filter(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
            // B31: in 3D, linear. T3D2: in 3D, two nodes.
            let digit = rest.as_bytes().get(usize::from(extra)).copied().unwrap_or(b'1');
            let nodes = match (extra, digit) {
                (true, b'2') => 3,
                (true, _) => 2,
                (false, d) => usize::from(d.saturating_sub(b'0')).min(3),
            };
            return if nodes >= 2 { of(Line, nodes) } else { None };
        }
    }
    if let Some(n) = after(&["SAX", "DSAX", "MAX", "MGAX", "SFMAX", "SFMGAX"]) {
        return if n <= 2 { of(Line, n + 1) } else { None };
    }
    if name.starts_with("RAX") {
        return of(Line, 2);
    }
    let flat = [
        "DCC2D", "DC2D", "AC2D", "DCCAX", "DCAX", "ACAX", "CPEG", "CPE", "CPS", "CGAX", "CAX", "STRI", "SFM3D", "M3D", "R3D", "DS", "S", "WARP2D",
        "WARPF2D", "Q2D", "F2D", "FAX", "COH2D", "COHAX",
    ];
    match after(&flat)? {
        3 => of(Tri3, 3),
        4 => of(Quad4, 4),
        6 => of(Tri6, 6),
        8 => of(Quad8, 8),
        9 => Some(Kind { element: Quad8, nodes: 9, least: 8 }),
        _ => None,
    }
}

/// Turns, and moves: the rows of a matrix with a fourth column.
type Transform = [[f64; 4]; 3];
const IDENTITY: Transform = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
fn apply(t: &Transform, p: [f64; 3]) -> [f64; 3] {
    t.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
}
fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = v.iter().map(|c| c * c).sum::<f64>().sqrt();
    (length > 0.0 && length.is_finite()).then(|| v.map(|c| c / length))
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Moves first, then turns about the axis from `a` to `b`.
fn instance_transform(data: &[Vec<f64>]) -> Transform {
    let get = |row: usize, i: usize| data.get(row).and_then(|r| r.get(i)).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    let shift = [get(0, 0), get(0, 1), get(0, 2)];
    let mut t = IDENTITY;
    (0..3).for_each(|k| t[k][3] = shift[k]);
    let (a, b) = ([get(1, 0), get(1, 1), get(1, 2)], [get(1, 3), get(1, 4), get(1, 5)]);
    let Some(axis) = unit(difference(b, a)) else { return t };
    let (s, c) = get(1, 6).to_radians().sin_cos();
    let [x, y, z] = axis;
    let around = [[0.0, -z, y], [z, 0.0, -x], [-y, x, 0.0]];
    let mut turn = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            turn[i][j] = axis[i] * axis[j] * (1.0 - c) + s * around[i][j] + if i == j { c } else { 0.0 };
        }
    }
    let moved = difference(shift, a);
    for i in 0..3 {
        let offset: f64 = (0..3).map(|j| turn[i][j] * moved[j]).sum();
        t[i] = [turn[i][0], turn[i][1], turn[i][2], offset + a[i]];
    }
    t
}

/// *SYSTEM: the coordinate system for the nodes that follow.
fn system(data: &[Vec<f64>]) -> Transform {
    let row = |r: usize, i: usize| data.get(r).and_then(|d| Some([*d.get(i)?, *d.get(i + 1)?, *d.get(i + 2)?]));
    let mut t = IDENTITY;
    let Some(a) = row(0, 0) else { return t };
    (0..3).for_each(|k| t[k][3] = a[k]);
    let Some(x) = row(0, 3).and_then(|b| unit(difference(b, a))) else { return t };
    let in_plane = row(1, 0).map_or([-x[1], x[0], 0.0], |c| difference(c, a));
    let Some(z) = unit(cross(x, in_plane)) else { return t };
    let y = cross(z, x);
    for k in 0..3 {
        t[k] = [x[k], y[k], z[k], a[k]];
    }
    t
}

struct Cell {
    kind: Element,
    first: u32,
    count: u32,
    set: u32,
}

/// The mesh of a part, or of a file without parts.
#[derive(Default)]
struct Part {
    numbers: Vec<i64>,
    points: Vec<[f64; 3]>,
    /// From the number of a node to its place.
    known: HashMap<i64, u32>,
    cell_numbers: Vec<i64>,
    cells: Vec<Cell>,
    /// Numbers of nodes.
    nodes: Vec<i64>,
    node_sets: HashMap<String, Vec<i64>>,
    element_sets: HashMap<String, Vec<Range>>,
    /// The sets that have a section, and the text for the user.
    sections: Vec<(String, String)>,
}
#[derive(Clone, Copy)]
struct Range {
    first: i64,
    last: i64,
    step: i64,
}
impl Range {
    fn has(&self, n: i64) -> bool {
        n >= self.first && n <= self.last && n.abs_diff(self.first).is_multiple_of(self.step.unsigned_abs())
    }
}

fn add_member(ranges: &mut Vec<Range>, n: i64) {
    match ranges.last_mut() {
        Some(r) if r.step == 1 && r.last.checked_add(1) == Some(n) => r.last = n,
        _ => ranges.push(Range { first: n, last: n, step: 1 }),
    }
}

impl Part {
    fn add_node(&mut self, number: i64, p: [f64; 3], most: usize) -> Result<()> {
        if self.points.len() >= most {
            return Err(TOO_LARGE.into());
        }
        // A node that comes again replaces the first one.
        if let Some(&i) = self.known.get(&number) {
            self.points[i as usize] = p;
            return Ok(());
        }
        self.known.insert(number, self.points.len() as u32);
        self.numbers.push(number);
        self.points.push(p);
        Ok(())
    }
    fn node(&self, number: i64) -> Option<[f64; 3]> {
        self.known.get(&number).map(|&i| self.points[i as usize])
    }
    /// Adds the nodes between two others, at even distances. Returns all of them.
    fn line(&mut self, first: i64, last: i64, step: i64, most: usize) -> Result<Vec<i64>> {
        let (Some(p), Some(q)) = (self.node(first), self.node(last)) else { return Ok(vec![]) };
        let count = last.saturating_sub(first).saturating_abs() / step.max(1);
        if count == 0 || count > most as i64 {
            return Ok(vec![first, last]);
        }
        let step = if last < first { -step } else { step };
        let mut members = vec![first];
        for i in 1..count {
            let t = i as f64 / count as f64;
            self.add_node(first + i * step, [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t), most)?;
            members.push(first + i * step);
        }
        members.push(last);
        Ok(members)
    }
    fn add_cell(&mut self, number: i64, kind: Element, nodes: &[i64], set: u32, most: usize) -> Result<()> {
        if self.cells.len() >= most || self.nodes.len() + nodes.len() >= NONE as usize {
            return Err(TOO_LARGE.into());
        }
        self.cells.push(Cell { kind, first: self.nodes.len() as u32, count: nodes.len() as u32, set });
        self.cell_numbers.push(number);
        self.nodes.extend(nodes);
        Ok(())
    }
}

struct Instance {
    name: String,
    part: String,
    transform: Transform,
    /// Nodes and elements that the instance has itself.
    own: Part,
}

/// A line that starts with one asterisk.
struct Keyword {
    /// In capitals, without spaces.
    name: String,
    options: Vec<(String, String)>,
}
impl Keyword {
    fn parse(line: &[u8]) -> Self {
        let text = scan::text(line);
        let mut parts = vec![];
        let (mut start, mut quoted) = (0, false);
        for (i, c) in text.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ',' if !quoted => {
                    parts.push(&text[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        parts.push(&text[start..]);
        let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
        let name = squeeze(parts[0].trim_start_matches('*'));
        let option = |p: &&str| {
            let (key, value) = p.split_once('=').unwrap_or((p, ""));
            (squeeze(key), value.trim().trim_matches('"').to_owned())
        };
        Keyword { name, options: parts[1..].iter().map(option).filter(|o| !o.0.is_empty()).collect() }
    }
    fn option(&self, key: &str) -> Option<&str> {
        self.options.iter().find(|o| o.0 == key).map(|o| &o.1[..])
    }
    /// Names are the same in capitals and small letters.
    fn name_of(&self, key: &str) -> Option<String> {
        self.option(key).filter(|v| !v.is_empty()).map(str::to_ascii_uppercase)
    }
}

enum Scope {
    Model,
    Part(String),
    Instance(usize),
}

struct Reader<'m, 'o> {
    mesh: &'m mut Mesh<'o>,
    folder: Option<PathBuf>,
    /// The files that are being read, from the first one on.
    open: Vec<PathBuf>,
    includes: usize,
    included_bytes: u64,
    model: Part,
    parts: HashMap<String, Part>,
    instances: Vec<Instance>,
    scope: Scope,
    system: Transform,
    /// The names of the element sets as the file writes them.
    set_names: Vec<String>,
    /// From the names in capitals to places in `set_names`.
    set_numbers: HashMap<String, u32>,
    missing: Vec<String>,
    unsupported: Vec<String>,
}

fn is_data(line: &[u8]) -> bool {
    !line.starts_with(b"*")
}

impl Reader<'_, '_> {
    fn part(&mut self) -> &mut Part {
        match &self.scope {
            Scope::Model => &mut self.model,
            Scope::Part(name) => self.parts.entry(name.clone()).or_default(),
            Scope::Instance(i) => &mut self.instances[*i].own,
        }
    }

    /// The next line with data. `None` when a keyword or the end comes first.
    fn data_line<'a>(cursor: &mut Cursor<'a>) -> Option<&'a [u8]> {
        loop {
            let before = cursor.at;
            let line = cursor.full_line()?;
            if line.starts_with(b"**") {
                continue;
            }
            if !is_data(line) {
                cursor.at = before;
                return None;
            }
            return Some(line);
        }
    }
    fn cells_of(line: &[u8]) -> impl Iterator<Item = &[u8]> {
        line.split(|&b| b == b',').map(<[u8]>::trim_ascii)
    }
    fn number_rows(cursor: &mut Cursor, most: usize) -> Vec<Vec<f64>> {
        let mut rows = vec![];
        while rows.len() < most {
            let Some(line) = Self::data_line(cursor) else { break };
            rows.push(Self::cells_of(line).take(32).map(|w| scan::number(w).unwrap_or(0.0)).collect());
        }
        rows
    }

    fn sentence(names: &[String]) -> String {
        let shown: Vec<&str> = names.iter().take(3).map(|s| &s[..]).collect();
        format!("{}{}", shown.join(", "), if names.len() > 3 { " and others" } else { "" })
    }

    /// Reads a file next to the first one. Anything else could be a way to look
    /// into folders that have nothing to do with the preview.
    fn include(&mut self, name: &str) -> Option<(PathBuf, Vec<u8>)> {
        let relative = PathBuf::from(name.replace('\\', "/"));
        let is_inside = relative.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        let data = (|| {
            let folder = self.folder.as_ref().filter(|_| is_inside && self.mesh.options.read_includes)?;
            if self.includes >= MAX_INCLUDES || self.open.len() > MAX_INCLUDE_DEPTH {
                return None;
            }
            let path = folder.join(&relative).canonicalize().ok()?;
            let info = std::fs::metadata(&path).ok()?;
            if !path.starts_with(folder.canonicalize().ok()?) || !info.is_file() || self.open.contains(&path) {
                return None;
            }
            self.includes += 1;
            self.included_bytes += info.len();
            if self.included_bytes > MAX_INCLUDED_BYTES {
                return None;
            }
            let data = std::fs::read(&path).ok()?;
            Some((path, data))
        })();
        let title = scan::label(name.as_bytes());
        if data.is_none() && !self.missing.contains(&title) && self.missing.len() < 10 {
            self.missing.push(title);
        }
        data
    }

    fn nodes(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        let most = self.mesh.options.max_items;
        let transform = self.system;
        let kind = k.name_of("SYSTEM").unwrap_or_default();
        let set = k.name_of("NSET");
        let mut members = vec![];
        let mut i = 0usize;
        while let Some(line) = Self::data_line(cursor) {
            if i & 0xFFFF == 0 {
                self.mesh.options.check()?;
            }
            i += 1;
            let mut w = Self::cells_of(line);
            let Some(number) = w.next().and_then(whole) else { continue };
            let mut next = || w.next().filter(|w| !w.is_empty()).map_or(0.0, |w| scan::number(w).unwrap_or(f64::NAN));
            let (a, b, c) = (next(), next(), next());
            let p = match &kind[..] {
                "C" => [a * b.to_radians().cos(), a * b.to_radians().sin(), c],
                "S" => {
                    let (b, c) = (b.to_radians(), c.to_radians());
                    [a * b.cos() * c.cos(), a * b.sin() * c.cos(), a * c.sin()]
                }
                _ => [a, b, c],
            };
            self.part().add_node(number, apply(&transform, p), most)?;
            if set.is_some() {
                members.push(number);
            }
        }
        if let Some(set) = set {
            self.part().node_sets.entry(set).or_default().extend(members);
        }
        Ok(())
    }

    fn set_number(&mut self, name: Option<&str>) -> u32 {
        let Some(name) = name.filter(|n| !n.is_empty()) else { return NONE };
        let key = name.to_ascii_uppercase();
        if let Some(&i) = self.set_numbers.get(&key) {
            return i;
        }
        if self.set_names.len() >= 20_000 {
            return NONE;
        }
        self.set_names.push(name.to_owned());
        let i = self.set_names.len() as u32 - 1;
        self.set_numbers.insert(key, i);
        i
    }

    fn elements(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        let most = self.mesh.options.max_items;
        let type_name = k.name_of("TYPE").unwrap_or_default();
        let Some(kind) = kind(&type_name) else {
            let title = scan::label(type_name.as_bytes());
            if !self.unsupported.contains(&title) && self.unsupported.len() < 10 {
                self.unsupported.push(title);
            }
            return Ok(());
        };
        let set = self.set_number(k.option("ELSET"));
        let mut members: Vec<Range> = vec![];
        let mut record: Vec<i64> = vec![];
        let mut too_long = false;
        let mut i = 0usize;
        while let Some(line) = Self::data_line(cursor) {
            if i & 0xFFFF == 0 {
                self.mesh.options.check()?;
            }
            i += 1;
            // A long element goes on in the next line.
            let goes_on = line.ends_with(b",");
            if too_long {
                too_long = goes_on;
                continue;
            }
            let room = kind.nodes + 1 - record.len();
            // Some programs write more nodes than the type has: these lines are no new elements.
            too_long = goes_on && Self::cells_of(line).filter(|w| !w.is_empty()).nth(room).is_some();
            record.extend(Self::cells_of(line).filter(|w| !w.is_empty()).take(room).map(|w| whole(w).unwrap_or(-1)));
            if record.len() > kind.nodes || (record.len() > kind.least && !goes_on) {
                let count = kind.element.nodes().unwrap_or(kind.nodes);
                self.part().add_cell(record[0], kind.element, &record[1..=count], set, most)?;
                add_member(&mut members, record[0]);
                record.clear();
            }
        }
        self.add_to_set(k, members);
        Ok(())
    }

    /// The elements of *ELEMENT and *ELGEN may be members of a set, which other sets can name.
    fn add_to_set(&mut self, k: &Keyword, members: Vec<Range>) {
        if let Some(set) = k.name_of("ELSET") {
            self.part().element_sets.entry(set).or_default().extend(members);
        }
    }

    fn sets(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        let is_nodes = k.name == "NSET";
        let Some(name) = k.name_of(if is_nodes { "NSET" } else { "ELSET" }) else { return Ok(()) };
        // In an assembly the numbers belong to an instance, whose sections are known already.
        if k.option("INSTANCE").is_some() {
            return Ok(());
        }
        let generate = k.option("GENERATE").is_some();
        let most = self.mesh.options.max_items;
        let part = self.part();
        let mut nodes = vec![];
        let mut ranges: Vec<Range> = vec![];
        while let Some(line) = Self::data_line(cursor) {
            if generate {
                let v: Vec<i64> = Self::cells_of(line).filter_map(whole).collect();
                let (Some(&first), Some(&last)) = (v.first(), v.get(1)) else { continue };
                ranges.push(Range { first, last, step: v.get(2).copied().unwrap_or(1).max(1) });
                continue;
            }
            for w in Self::cells_of(line).filter(|w| !w.is_empty()) {
                match whole(w) {
                    Some(n) => add_member(&mut ranges, n),
                    None => {
                        let other = scan::text(w).trim_matches('"').to_ascii_uppercase();
                        if is_nodes {
                            nodes.extend(part.node_sets.get(&other).into_iter().flatten());
                        } else {
                            ranges.extend(part.element_sets.get(&other).cloned().into_iter().flatten());
                        }
                    }
                }
                if ranges.len() + nodes.len() > most {
                    return Err(TOO_LARGE.into());
                }
            }
        }
        if !is_nodes {
            part.element_sets.entry(name).or_default().extend(ranges);
            return Ok(());
        }
        for r in ranges {
            // Only numbers that exist matter, and there can't be more of these.
            let count = (r.last.saturating_sub(r.first) / r.step).saturating_add(1).max(0) as usize;
            if count > part.points.len().saturating_mul(4) + 1000 || nodes.len() + count > most {
                continue;
            }
            nodes.extend((0..count as i64).map(|i| r.first + i * r.step));
        }
        part.node_sets.entry(name).or_default().extend(nodes);
        Ok(())
    }

    /// *NGEN: nodes on the line between two others.
    fn generate_nodes(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        if k.option("LINE").is_some_and(|l| !l.is_empty()) {
            self.unsupported.push("*NGEN with a curve".into());
            return Ok(());
        }
        let most = self.mesh.options.max_items;
        let set = k.name_of("NSET");
        for row in Self::number_rows(cursor, usize::MAX) {
            self.mesh.options.check()?;
            let get = |i: usize| row.get(i).copied().unwrap_or(0.0) as i64;
            let (first, last) = (get(0), get(1));
            let step = match get(2) {
                0 => 1,
                s => s.saturating_abs(),
            };
            let members = self.part().line(first, last, step, most)?;
            if let Some(set) = &set {
                self.part().node_sets.entry(set.clone()).or_default().extend(members);
            }
        }
        Ok(())
    }

    /// *NFILL: nodes between the nodes of two sets.
    fn fill_nodes(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        if ["BIAS", "SINGULAR", "TWOSTEP"].iter().any(|o| k.option(o).is_some()) {
            self.unsupported.push("*NFILL with uneven distances".into());
            return Ok(());
        }
        let most = self.mesh.options.max_items;
        while let Some(line) = Self::data_line(cursor) {
            let w: Vec<&[u8]> = Self::cells_of(line).collect();
            let [from, to, intervals, ..] = w[..] else { continue };
            let intervals = whole(intervals).unwrap_or(1).max(1);
            let step = w.get(3).and_then(|w| whole(w)).unwrap_or(1).max(1);
            let part = self.part();
            let set = |w: &[u8]| part.node_sets.get(&scan::text(w).trim_matches('"').to_ascii_uppercase()).cloned().unwrap_or_default();
            let (mut from, mut to) = (set(from), set(to));
            if k.option("NSET").is_none() {
                from.sort_unstable();
                to.sort_unstable();
            }
            let mut members = vec![];
            for (&a, &b) in from.iter().zip(&to) {
                let (Some(p), Some(q)) = (part.node(a), part.node(b)) else { continue };
                for i in 1..intervals {
                    let t = i as f64 / intervals as f64;
                    let number = a.saturating_add(i.saturating_mul(step));
                    part.add_node(number, [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t), most)?;
                    members.push(number);
                }
                members.extend([a, b]);
            }
            if let Some(set) = k.name_of("NSET") {
                part.node_sets.entry(set).or_default().extend(members);
            }
            self.mesh.options.check()?;
        }
        Ok(())
    }

    /// *ELGEN: copies of one element, in rows, layers and blocks.
    fn generate_elements(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        let most = self.mesh.options.max_items;
        let set = self.set_number(k.option("ELSET"));
        let mut members = vec![];
        for row in Self::number_rows(cursor, usize::MAX) {
            self.mesh.options.check()?;
            let get = |i: usize, usual: i64| row.get(i).map(|&v| v as i64).filter(|&v| v != 0).unwrap_or(usual);
            let part = self.part();
            let master = get(0, 0);
            let Some(i) = part.cell_numbers.iter().rposition(|&n| n == master) else { continue };
            let c = &part.cells[i];
            let (kind, own_set) = (c.kind, c.set);
            let nodes = part.nodes[c.first as usize..(c.first + c.count) as usize].to_vec();
            let set = if set == NONE { own_set } else { set };
            add_member(&mut members, master);
            let along = [(get(1, 1), get(2, 1), get(3, 1)), (get(4, 1), get(5, 0), get(6, 0)), (get(7, 1), get(8, 0), get(9, 0))];
            let total = along.iter().try_fold(1i64, |t, a| t.checked_mul(a.0.max(1))).filter(|&t| t <= most as i64).ok_or(TOO_LARGE)?;
            for n in 1..total {
                let (a, b) = (along[0].0.max(1), along[1].0.max(1));
                let at = [n % a, n / a % b, n / a / b];
                let sum = |pick: fn(&(i64, i64, i64)) -> i64| (0..3).fold(0i64, |s, k| s.wrapping_add(at[k].wrapping_mul(pick(&along[k]))));
                let (node_step, number_step) = (sum(|a| a.1), sum(|a| a.2));
                // Zero stands for a node that is not there.
                let copy: Vec<i64> = nodes.iter().map(|&n| if n == 0 { 0 } else { n.wrapping_add(node_step) }).collect();
                part.add_cell(master.wrapping_add(number_step), kind, &copy, set, most)?;
                add_member(&mut members, master.wrapping_add(number_step));
            }
        }
        self.add_to_set(k, members);
        Ok(())
    }

    fn read(&mut self, data: &[u8]) -> Result<()> {
        let mut cursor = Cursor::new(data);
        while let Some(line) = cursor.full_line() {
            if line.starts_with(b"**") || is_data(line) {
                continue;
            }
            self.mesh.options.check()?;
            let mut whole_line = line.to_vec();
            while whole_line.ends_with(b",") && whole_line.len() < 10_000 {
                let Some(more) = Self::data_line(&mut cursor) else { break };
                whole_line.extend_from_slice(more);
            }
            let k = Keyword::parse(&whole_line);
            // The lines may be in another file.
            let input = k.option("INPUT").filter(|i| !i.is_empty()).map(str::to_owned);
            let external = match &input {
                Some(name) if ["NODE", "ELEMENT", "NSET", "ELSET", "INCLUDE"].contains(&&k.name[..]) => match self.include(name) {
                    Some(d) => Some(d),
                    None => continue,
                },
                _ => None,
            };
            if k.name == "INCLUDE" {
                if let Some((path, d)) = external {
                    self.open.push(path);
                    self.read(&d)?;
                    self.open.pop();
                }
                continue;
            }
            if k.name == "STEP" {
                break; // what follows doesn't describe the mesh
            }
            match external {
                Some((_, d)) => self.keyword(&k, &mut Cursor::new(&d))?,
                None => self.keyword(&k, &mut cursor)?,
            }
        }
        Ok(())
    }

    fn keyword(&mut self, k: &Keyword, cursor: &mut Cursor) -> Result<()> {
        match &k.name[..] {
            "NODE" => self.nodes(k, cursor)?,
            "ELEMENT" => self.elements(k, cursor)?,
            "NSET" | "ELSET" => self.sets(k, cursor)?,
            "NGEN" => self.generate_nodes(k, cursor)?,
            "NFILL" => self.fill_nodes(k, cursor)?,
            "ELGEN" => self.generate_elements(k, cursor)?,
            "NCOPY" | "ELCOPY" | "NMAP" | "SUBSTRUCTUREGENERATE" if self.unsupported.len() < 10 => self.unsupported.push(format!("*{}", k.name)),
            "SYSTEM" => self.system = system(&Self::number_rows(cursor, 2)),
            "PART" => {
                self.system = IDENTITY;
                self.scope = Scope::Part(k.name_of("NAME").unwrap_or_default());
                self.part();
            }
            "INSTANCE" => {
                if self.instances.len() >= 100_000 {
                    return Err(TOO_LARGE.into());
                }
                let rows = Self::number_rows(cursor, 2);
                self.instances.push(Instance {
                    name: k.option("NAME").unwrap_or_default().to_owned(),
                    part: k.name_of("PART").unwrap_or_default(),
                    transform: instance_transform(&rows),
                    own: Part::default(),
                });
                if k.option("LIBRARY").is_some() {
                    self.unsupported.push("instances from results of another analysis".into());
                }
                self.scope = Scope::Instance(self.instances.len() - 1);
            }
            "ENDPART" | "ENDINSTANCE" | "ASSEMBLY" | "ENDASSEMBLY" => {
                self.system = IDENTITY;
                self.scope = Scope::Model;
            }
            name if name.ends_with("SECTION") => {
                if let Some(set) = k.name_of("ELSET") {
                    let shown = k.option("ELSET").unwrap_or_default();
                    let text = match k.option("MATERIAL").filter(|m| !m.is_empty()) {
                        Some(m) if !m.eq_ignore_ascii_case(shown) => format!("{shown} ({m})"),
                        _ => shown.to_owned(),
                    };
                    let part = self.part();
                    if part.sections.len() < 2000 {
                        part.sections.push((set, text));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn place(&mut self, part: &Part, transform: &Transform, instance: &str) -> Result<()> {
        self.mesh.options.check()?;
        let base = self.mesh.points.len() as u32;
        if let Some(&p) = part.points.get(part.points.len() / 2) {
            self.mesh.center_on(apply(transform, p));
        }
        for &p in &part.points {
            self.mesh.add_point(apply(transform, p))?;
        }
        // Sections say what the parts are made of. Without them, use the sets.
        let mut from_ranges: Vec<Option<usize>> = vec![None; part.cells.len()];
        let mut places: Option<Vec<(i64, u32)>> = None;
        let mut work = 0usize;
        for (s, (set, _)) in part.sections.iter().enumerate() {
            let Some(ranges) = part.element_sets.get(set) else { continue };
            let sorted = places.get_or_insert_with(|| {
                let mut p: Vec<(i64, u32)> = part.cell_numbers.iter().enumerate().map(|(i, &n)| (n, i as u32)).collect();
                p.sort_unstable();
                p
            });
            for r in ranges {
                let start = sorted.partition_point(|p| p.0 < r.first);
                for &(n, i) in sorted[start..].iter().take_while(|p| p.0 <= r.last) {
                    if r.has(n) {
                        from_ranges[i as usize] = Some(s);
                    }
                    work += 1;
                }
                // Ranges can overlap as often as the file likes.
                work += 16;
                if work > 5_000_000 {
                    self.mesh.options.check()?;
                    work = 0;
                }
            }
        }
        let mut nodes = vec![];
        let mut last: Option<((Option<usize>, u32), u32)> = None;
        for (i, c) in part.cells.iter().enumerate() {
            let section = from_ranges[i];
            let group = match last {
                Some((key, group)) if key == (section, c.set) => group,
                _ => {
                    let own = match section {
                        Some(s) => &part.sections[s].1,
                        None => self.set_names.get(c.set as usize).map_or("", |s| &s[..]),
                    };
                    let name = match (instance.is_empty(), own.is_empty()) {
                        (true, true) => "",
                        (true, false) => own,
                        (false, true) => instance,
                        (false, false) => &format!("{instance}: {own}"),
                    };
                    let group = if name.is_empty() { NONE } else { self.mesh.group(name) };
                    last = Some(((section, c.set), group));
                    group
                }
            };
            nodes.clear();
            let list = &part.nodes[c.first as usize..(c.first + c.count) as usize];
            nodes.extend(list.iter().map(|n| part.known.get(n).map_or(NONE, |i| i + base)));
            self.mesh.add_element(c.kind, &nodes, group)?;
        }
        Ok(())
    }
}

fn whole(word: &[u8]) -> Option<i64> {
    scan::integer(word).or_else(|| scan::number(word).filter(|v| v.fract() == 0.0 && v.abs() < 1e15).map(|v| v as i64))
}

/// Many solvers use this extension.
fn looks_right(data: &[u8]) -> bool {
    const KNOWN: [&str; 24] = [
        "HEADING", "NODE", "ELEMENT", "PART", "ASSEMBLY", "INSTANCE", "INCLUDE", "PREPRINT", "NSET", "ELSET", "MATERIAL", "PARAMETER", "SYSTEM",
        "NGEN", "RESTART", "AMPLITUDE", "SURFACE", "STEP", "SOLIDSECTION", "SHELLSECTION", "BOUNDARY", "MODEL", "PHYSICALCONSTANTS", "ORIENTATION",
    ];
    let mut cursor = Cursor::new(&data[..data.len().min(1_000_000)]);
    while let Some(line) = cursor.full_line() {
        if line.starts_with(b"**") {
            continue;
        }
        return line.starts_with(b"*") && KNOWN.contains(&&Keyword::parse(line).name[..]);
    }
    false
}

pub fn read(data: &[u8], path: &Path, mesh: &mut Mesh) -> Result<()> {
    if !looks_right(data) {
        return Err("This .inp file is not from Abaqus or CalculiX, so it can't be shown.".into());
    }
    mesh.format = "Abaqus input".into();
    let mut r = Reader {
        mesh,
        folder: path.parent().map(|p| if p.as_os_str().is_empty() { Path::new(".") } else { p }.to_owned()),
        open: path.canonicalize().into_iter().collect(),
        includes: 0,
        included_bytes: 0,
        model: Part::default(),
        parts: HashMap::new(),
        instances: vec![],
        scope: Scope::Model,
        system: IDENTITY,
        set_names: vec![],
        set_numbers: HashMap::new(),
        missing: vec![],
        unsupported: vec![],
    };
    r.read(data)?;
    let model = std::mem::take(&mut r.model);
    r.place(&model, &IDENTITY, "")?;
    let mut parts: HashMap<String, Rc<Part>> = r.parts.drain().map(|(k, v)| (k, Rc::new(v))).collect();
    let instances = std::mem::take(&mut r.instances);
    if instances.is_empty() {
        // Parts that no assembly places.
        let mut names: Vec<&String> = parts.keys().collect();
        names.sort();
        for name in names {
            r.place(&parts[name], &IDENTITY, name)?;
        }
    }
    for i in instances {
        if let Some(part) = parts.get_mut(&i.part) {
            r.place(&part.clone(), &i.transform, &i.name)?;
        }
        r.place(&i.own, &i.transform, &i.name)?;
    }
    let (missing, unsupported) = (std::mem::take(&mut r.missing), std::mem::take(&mut r.unsupported));
    if !missing.is_empty() {
        let text = format!("Not shown, because a preview can't read other files: {}.", Reader::sentence(&missing));
        if r.mesh.elements.is_empty() {
            return Err(format!("The mesh is in other files, which a preview can't read: {}.", Reader::sentence(&missing)).into());
        }
        r.mesh.note(text);
    }
    if !unsupported.is_empty() {
        let text = format!("Not supported, and not shown: {}.", Reader::sentence(&unsupported));
        if r.mesh.elements.is_empty() {
            return Err(text.into());
        }
        r.mesh.note(text);
    }
    if r.mesh.points.is_empty() {
        return Err("The file has no nodes.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_names() {
        let is = |name: &str, element: Element, nodes: usize| assert_eq!(kind(name).map(|k| (k.element, k.nodes)), Some((element, nodes)), "{name}");
        is("C3D4", Element::Tet4, 4);
        is("C3D8R", Element::Hex8, 8);
        is("C3D10M", Element::Tet10, 10);
        is("c3d20rh", Element::Hex20, 20);
        is("DC3D6", Element::Wedge6, 6);
        is("SC8R", Element::Hex8, 8);
        is("EC3D8R", Element::Hex8, 8);
        is("COH2D4", Element::Quad4, 4);
        is("COHAX4P", Element::Quad4, 4);
        is("COH3D8", Element::Hex8, 8);
        is("S4R5", Element::Quad4, 4);
        is("S3", Element::Tri3, 3);
        is("S8R", Element::Quad8, 8);
        is("S9R5", Element::Quad8, 9);
        is("STRI3", Element::Tri3, 3);
        is("STRI65", Element::Tri6, 6);
        is("CPE4RH", Element::Quad4, 4);
        is("CAX8", Element::Quad8, 8);
        is("M3D4", Element::Quad4, 4);
        is("R3D3", Element::Tri3, 3);
        is("B31", Element::Line, 2);
        is("B32R", Element::Line, 3);
        is("T3D2", Element::Line, 2);
        is("T3D3", Element::Line, 3);
        is("PIPE31", Element::Line, 2);
        is("SAX1", Element::Line, 2);
        is("RAX2", Element::Line, 2);
        is("MASS", Element::Point, 1);
        for name in ["", "U1", "C3D", "C3D99", "S", "B", "CONN", "S99999999999999999999999", "Ü"] {
            assert_eq!(kind(name), None, "{name}");
        }
    }

    #[test]
    fn turning_an_instance() {
        // Moves by (1, 0, 0), then turns 90 degrees about the Z axis.
        let t = instance_transform(&[vec![1., 0., 0.], vec![0., 0., 0., 0., 0., 1., 90.]]);
        let near = |a: [f64; 3], b: [f64; 3]| assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-12), "{a:?} {b:?}");
        near(apply(&t, [1., 0., 5.]), [0., 2., 5.]);
        near(apply(&t, [0., 1., 0.]), [-1., 1., 0.]);
        // About X and Y.
        let x = instance_transform(&[vec![], vec![0., 0., 0., 1., 0., 0., 90.]]);
        near(apply(&x, [0., 1., 0.]), [0., 0., 1.]);
        let y = instance_transform(&[vec![], vec![0., 0., 0., 0., 1., 0., 90.]]);
        near(apply(&y, [0., 0., 1.]), [1., 0., 0.]);
        // About an axis that is not at zero.
        let o = instance_transform(&[vec![], vec![1., 0., 0., 1., 0., 1., 180.]]);
        near(apply(&o, [0., 0., 0.]), [2., 0., 0.]);
    }
}
