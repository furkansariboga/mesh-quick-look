//! The legacy VTK format, from the description in "VTK File Formats".

use crate::array::{parse_text, Array, Kind};
use crate::element::Element;
use crate::field::{Field, Location};
use crate::mesh::Mesh;
use crate::model::{Error, Result, NONE};
use crate::scan::{self, Cursor};
use crate::structured::{self, Selection};
use std::borrow::Cow;

const DAMAGED: &str = "The file is damaged or incomplete.";

/// Adds a cell with the number that VTK gives to its type. `base` is added to all nodes.
pub fn add_cell(mesh: &mut Mesh, kind: i64, nodes: &mut Vec<u32>, base: u32) -> Result<()> {
    use Element::*;
    let n = nodes.len();
    if kind == 42 {
        // The nodes of a polyhedron come with the number of faces and of their nodes.
        let mut at = 1;
        for _ in 0..nodes.first().copied().unwrap_or(0) {
            let Some(&m) = nodes.get(at) else { break };
            let end = (at + 1).saturating_add(m as usize).min(n);
            nodes[at + 1..end].iter_mut().for_each(|i| *i = i.saturating_add(base));
            at = end;
        }
        return mesh.add_element(Polyhedron, nodes, NONE);
    }
    nodes.iter_mut().for_each(|i| *i = i.saturating_add(base));
    let element = match kind {
        0 => Hidden,
        1 => Point,
        2 => Points,
        3 | 4 => Line,
        5 => Tri3,
        6 => Strip,
        7 => Polygon,
        8 if n >= 4 => {
            nodes.swap(2, 3);
            Quad4
        }
        9 | 30 => Quad4,
        10 => Tet4,
        11 if n >= 8 => {
            nodes.swap(2, 3);
            nodes.swap(6, 7);
            Hex8
        }
        12 => Hex8,
        13 | 31 => Wedge6,
        14 => Pyramid5,
        15 => PentagonalPrism,
        16 => HexagonalPrism,
        // Both ends come first.
        21 | 35 | 60 | 68 | 75 if n > 2 => {
            let end = nodes.remove(1);
            nodes.push(end);
            Line
        }
        60 | 68 | 75 => Line,
        22 | 34 => Tri6,
        23 | 28 => Quad8,
        24 => Tet10,
        25 | 29 | 33 => Hex20,
        26 | 32 => Wedge15,
        27 | 37 => Pyramid13,
        36 if n >= 6 && n.is_multiple_of(2) => {
            let ring = (0..n / 2).flat_map(|i| [nodes[i], nodes[n / 2 + i]]).collect();
            *nodes = ring;
            Polygon
        }
        // Any order: the second one has nodes in the usual places. Others are
        // drawn with straight edges. The nodes of Bézier cells are not on them.
        61 | 69 if n == 6 => Tri6,
        62 | 70 if n == 8 || n == 9 => Quad8,
        64 | 71 if n == 10 => Tet10,
        61 | 69 | 76 => Tri3,
        62 | 70 | 77 => Quad4,
        64 | 71 | 78 => Tet4,
        67 | 72 | 79 => Hex8,
        65 | 73 | 80 => Wedge6,
        66 | 74 | 81 => Pyramid5,
        _ => Unknown,
    };
    mesh.add_element(element, nodes, NONE)
}

/// Copies of cells in other pieces, cells that were switched off, and cells
/// that finer ones replace.
const NOT_SHOWN: i64 = 1 | 32 | 8;
pub const GHOSTS: &str = "vtkGhostType";

/// Hides cells that VTK doesn't show either. `ghosts` has a number per cell of
/// the file, and `first` is the place of the first one of them in the mesh.
pub fn hide_ghosts(mesh: &mut Mesh, ghosts: &Array, first: usize, selection: Option<&Selection>) {
    let is_hidden = |i: usize| {
        let g = ghosts.integer(i);
        g > 0 && g & NOT_SHOWN != 0
    };
    if selection.is_some_and(|s| s.is_solid) {
        // What is behind a hidden cell was not stored.
        if (0..ghosts.len()).any(is_hidden) {
            mesh.note("Some cells of the grid are switched off in the file, but are shown here.");
        }
        return;
    }
    for (i, element) in mesh.elements[first..].iter_mut().enumerate() {
        if is_hidden(selection.map_or(i, |s| s.cells[i] as usize)) {
            *element = Element::Hidden;
        }
    }
}

/// Lists of nodes, one after the other.
pub struct Cells<'a> {
    /// Where each list ends. `None`: the length is in front of each list.
    pub ends: Option<Array<'a>>,
    /// `ends` has a zero in front.
    pub leading_zero: bool,
    pub nodes: Array<'a>,
    pub count: usize,
}
impl Cells<'_> {
    pub fn each(&self, mut visit: impl FnMut(usize, &mut Vec<u32>) -> Result<()>) -> Result<()> {
        let mut list = Vec::new();
        let mut at = 0usize;
        for i in 0..self.count {
            let end = match &self.ends {
                Some(ends) => usize::try_from(ends.integer(i + usize::from(self.leading_zero))).ok(),
                None => {
                    at += 1;
                    usize::try_from(self.nodes.integer(at - 1)).ok().and_then(|n| n.checked_add(at))
                }
            };
            let end = end.filter(|&e| e >= at && e <= self.nodes.len()).ok_or(DAMAGED)?;
            list.clear();
            list.extend((at..end).map(|k| self.nodes.index(k)));
            at = end;
            visit(i, &mut list)?;
        }
        Ok(())
    }
}

struct Reader<'a, 'm, 'o> {
    cursor: Cursor<'a>,
    binary: bool,
    mesh: &'m mut Mesh<'o>,
    time: Option<f64>,
}

/// The type of an array, and `None` for one bit per value.
fn kind(word: &[u8]) -> Option<Option<Kind>> {
    Some(Some(match &word.to_ascii_lowercase()[..] {
        b"bit" => return Some(None),
        b"unsigned_char" | b"vtktypeuint8" => Kind::U8,
        b"char" | b"signed_char" | b"vtktypeint8" => Kind::I8,
        b"unsigned_short" | b"vtktypeuint16" => Kind::U16,
        b"short" | b"vtktypeint16" => Kind::I16,
        b"unsigned_int" | b"vtktypeuint32" => Kind::U32,
        // Legacy files always have 32 bits for a vtkIdType.
        b"int" | b"vtkidtype" | b"vtktypeint32" => Kind::I32,
        b"unsigned_long" | b"unsigned_long_long" | b"vtktypeuint64" => Kind::U64,
        b"long" | b"long_long" | b"vtktypeint64" => Kind::I64,
        b"float" => Kind::F32,
        b"double" => Kind::F64,
        _ => return None,
    }))
}

fn count(word: Option<&[u8]>) -> Result<usize> {
    word.and_then(scan::integer).and_then(|n| usize::try_from(n).ok()).ok_or(Error::from(DAMAGED))
}

/// Names have their special characters as %20 and so on.
fn name(word: &[u8]) -> String {
    let mut out = Vec::new();
    let mut i = 0;
    while i < word.len() {
        let code = word.get(i + 1..i + 3).filter(|_| word[i] == b'%');
        match code.and_then(|c| std::str::from_utf8(c).ok()).and_then(|c| u8::from_str_radix(c, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(word[i]);
                i += 1;
            }
        }
    }
    scan::label(&out)
}

impl<'a> Reader<'a, '_, '_> {
    /// Fails if the file has fewer values.
    fn array(&mut self, kind: Option<Kind>, n: usize) -> Result<Array<'a>> {
        if !self.binary {
            let values = parse_text(&mut self.cursor, n, self.mesh.options)?;
            return if values.len() == n { Ok(Array::Numbers(values)) } else { Err(DAMAGED.into()) };
        }
        let Some(kind) = kind else {
            let bits = self.cursor.take(n.div_ceil(8)).ok_or(DAMAGED)?;
            return Ok(Array::Bytes { kind: Kind::U8, big: true, data: (0..n).map(|i| bits[i / 8] >> (7 - i % 8) & 1).collect::<Vec<_>>().into() });
        };
        let data = n.checked_mul(kind.size()).and_then(|size| self.cursor.take(size)).ok_or(DAMAGED)?;
        Ok(Array::Bytes { kind, big: true, data: Cow::Borrowed(data) })
    }
    fn typed(&mut self, word: Option<&[u8]>, n: usize) -> Result<Array<'a>> {
        let kind = word.and_then(kind).ok_or(DAMAGED)?;
        self.array(kind, n)
    }

    fn cells(&mut self, first: usize, second: usize) -> Result<Cells<'a>> {
        // Since version 5, there are two arrays with a type each.
        let before = self.cursor.at;
        let is_new = self.cursor.full_line().is_some_and(|l| l.to_ascii_uppercase().starts_with(b"OFFSETS"));
        self.cursor.at = before;
        if !is_new {
            return Ok(Cells { ends: None, leading_zero: false, nodes: self.array(Some(Kind::I32), second)?, count: first });
        }
        let mut part = |n: usize| {
            let line = self.cursor.full_line().ok_or(DAMAGED)?;
            self.typed(scan::words(line).nth(1), n)
        };
        let ends = part(first)?;
        let nodes = part(second)?;
        Ok(Cells { ends: Some(ends), leading_zero: true, nodes, count: first.saturating_sub(1) })
    }

    /// Text takes one line each, or its length in front when binary.
    fn skip_strings(&mut self, n: usize) -> Result<()> {
        for _ in 0..n {
            if !self.binary {
                self.cursor.line().ok_or(DAMAGED)?;
                continue;
            }
            let first = *self.cursor.rest().first().ok_or(DAMAGED)?;
            let size = 1usize << (3 - (first >> 6));
            let head = self.cursor.take(size).ok_or(DAMAGED)?;
            let length = head[1..].iter().fold(u64::from(first & 63), |v, &b| v << 8 | u64::from(b));
            self.cursor.take(usize::try_from(length).map_err(|_| DAMAGED)?).ok_or(DAMAGED)?;
        }
        Ok(())
    }

    fn skip_metadata(&mut self) {
        while self.cursor.line().is_some_and(|l| !l.trim_ascii().is_empty()) {}
    }

    /// `place` is `None` for data that belongs to the whole file.
    fn fields(&mut self, arrays: usize, place: Option<Location>, selection: Option<&Selection>) -> Result<()> {
        let mut left = arrays;
        while left > 0 {
            let line = self.cursor.full_line().ok_or(DAMAGED)?;
            if line.eq_ignore_ascii_case(b"METADATA") {
                self.skip_metadata();
                continue;
            }
            left -= 1;
            let mut w = scan::words(line);
            let title = name(w.next().unwrap_or_default());
            if title == "NULL_ARRAY" && w.clone().count() < 3 {
                continue;
            }
            let (components, tuples) = (count(w.next())?, count(w.next())?);
            let n = components.checked_mul(tuples).ok_or(DAMAGED)?;
            let kind_word = w.next().ok_or(DAMAGED)?;
            if kind(kind_word).is_none() {
                self.skip_strings(n)?;
                continue;
            }
            let array = self.typed(Some(kind_word), n)?;
            match place {
                Some(place) => {
                    self.result(title, place, components, &array, tuples, selection);
                }
                None if n == 1 && ["timevalue", "time"].contains(&&title.to_lowercase()[..]) => self.time = Some(array.float(0)),
                None => {}
            }
        }
        Ok(())
    }

    fn result(&mut self, title: String, place: Location, components: usize, array: &Array, items: usize, selection: Option<&Selection>) -> Option<&mut Field> {
        if title == GHOSTS {
            if place == Location::Cell {
                hide_ghosts(self.mesh, array, 0, selection);
            }
            return None;
        }
        let select = selection.map(|s| if place == Location::Point { &s.points[..] } else { &s.cells[..] });
        self.mesh.fields.add_array(title, place, components, self.time, array, items, select)
    }

    fn attributes(&mut self, selection: Option<&Selection>) -> Result<()> {
        let mut place = Location::Point;
        let mut items = 0;
        let mut first = true;
        while let Some(line) = self.cursor.full_line() {
            let mut w = scan::words(line);
            let word = w.next().unwrap_or_default().to_ascii_uppercase();
            self.mesh.options.check()?;
            let title = name(w.clone().next().unwrap_or_default());
            let mut minor = false;
            let (components, kind_word): (usize, Cow<[u8]>) = match &word[..] {
                b"POINT_DATA" | b"CELL_DATA" => {
                    place = if word[0] == b'P' { Location::Point } else { Location::Cell };
                    items = count(w.next())?;
                    continue;
                }
                b"METADATA" => {
                    self.skip_metadata();
                    continue;
                }
                b"FIELD" => {
                    let n = count(w.nth(1))?;
                    self.fields(n, Some(place), selection)?;
                    continue;
                }
                b"LOOKUP_TABLE" => {
                    let n = count(w.nth(1))?;
                    self.array(Some(Kind::U8), n.checked_mul(4).ok_or(DAMAGED)?)?;
                    continue;
                }
                b"SCALARS" => {
                    w.next();
                    let kind_word = w.next().ok_or(DAMAGED)?;
                    let components = w.next().map_or(Ok(1), |c| count(Some(c)))?;
                    // The next line should name a color table.
                    let before = self.cursor.at;
                    if !self.cursor.full_line().is_some_and(|l| l.to_ascii_uppercase().starts_with(b"LOOKUP_TABLE")) {
                        self.cursor.at = before;
                    }
                    (components, kind_word.into())
                }
                b"COLOR_SCALARS" => {
                    minor = true;
                    w.next();
                    (count(w.next())?, b"unsigned_char"[..].into())
                }
                b"VECTORS" => (3, w.nth(1).ok_or(DAMAGED)?.into()),
                b"NORMALS" => {
                    minor = true;
                    (3, w.nth(1).ok_or(DAMAGED)?.into())
                }
                b"TENSORS" => (9, w.nth(1).ok_or(DAMAGED)?.into()),
                b"TENSORS6" => (6, w.nth(1).ok_or(DAMAGED)?.into()),
                b"TEXTURE_COORDINATES" => {
                    minor = true;
                    w.next();
                    let n = count(w.next())?;
                    (n, w.next().ok_or(DAMAGED)?.into())
                }
                b"GLOBAL_IDS" | b"PEDIGREE_IDS" | b"EDGE_FLAGS" => {
                    minor = true;
                    let kind_word = w.nth(1).ok_or(DAMAGED)?;
                    if kind(kind_word).is_none() {
                        self.skip_strings(items)?;
                        continue;
                    }
                    (1, kind_word.into())
                }
                _ => return Err(DAMAGED.into()),
            };
            let n = components.checked_mul(items).ok_or(DAMAGED)?;
            let array = self.typed(Some(&kind_word), n)?;
            if let Some(field) = self.result(title, place, components, &array, items, selection) {
                field.minor |= minor;
                field.active = !field.minor && first;
                first &= !field.active;
            }
        }
        Ok(())
    }
}

fn three(w: &mut dyn Iterator<Item = &[u8]>) -> Option<[f64; 3]> {
    let mut next = || w.next().and_then(scan::number).filter(|v| v.is_finite());
    Some([next()?, next()?, next()?])
}

pub fn read(data: &[u8], mesh: &mut Mesh) -> Result<()> {
    let mut cursor = Cursor::new(data);
    let version = cursor.line().and_then(|l| scan::words(l).last()).map(scan::label).unwrap_or_default();
    cursor.line(); // a title
    let binary = match &cursor.full_line().unwrap_or_default().to_ascii_uppercase()[..] {
        b"BINARY" => true,
        b"ASCII" => false,
        _ => return Err(DAMAGED.into()),
    };
    mesh.format = format!("VTK {version}");
    let mut r = Reader { cursor, binary, mesh, time: None };

    let mut shape = Vec::new();
    let mut dimensions = None;
    let (mut origin, mut spacing) = ([0.0; 3], [1.0; 3]);
    let mut axes: [Option<Array>; 3] = [None, None, None];
    let mut points: Option<Array> = None;
    // The order in which the results count them: vertices, lines, polygons, strips.
    let mut lists: [Option<Cells>; 4] = [None, None, None, None];
    let mut types: Option<Array> = None;
    loop {
        let before = r.cursor.at;
        let Some(line) = r.cursor.full_line() else { break };
        let mut w = scan::words(line);
        let word = w.next().unwrap_or_default().to_ascii_uppercase();
        match &word[..] {
            b"DATASET" => shape = w.next().unwrap_or_default().to_ascii_uppercase(),
            b"DIMENSIONS" => dimensions = three(&mut w).map(|d| d.map(|d| d as i64)),
            b"ORIGIN" => origin = three(&mut w).ok_or(DAMAGED)?,
            b"SPACING" | b"ASPECT_RATIO" => spacing = three(&mut w).ok_or(DAMAGED)?,
            b"X_COORDINATES" | b"Y_COORDINATES" | b"Z_COORDINATES" => {
                let n = count(w.next())?;
                axes[usize::from(word[0] - b'X')] = Some(r.typed(w.next(), n)?);
            }
            b"POINTS" => {
                let n = count(w.next())?;
                points = Some(r.typed(w.next(), n.checked_mul(3).ok_or(DAMAGED)?)?);
            }
            b"CELLS" | b"VERTICES" | b"LINES" | b"POLYGONS" | b"TRIANGLE_STRIPS" => {
                let (first, second) = (count(w.next())?, count(w.next())?);
                let list = match word[0] {
                    b'L' => 1,
                    b'P' => 2,
                    b'T' => 3,
                    _ => 0,
                };
                lists[list] = Some(r.cells(first, second)?);
            }
            b"CELL_TYPES" => {
                let n = count(w.next())?;
                types = Some(r.array(Some(Kind::I32), n)?);
            }
            b"FIELD" => {
                let n = count(w.nth(1))?;
                r.fields(n, None, None)?;
            }
            b"METADATA" => r.skip_metadata(),
            b"POINT_DATA" | b"CELL_DATA" => {
                r.cursor.at = before;
                break;
            }
            _ => return Err(DAMAGED.into()),
        }
    }

    let mesh = &mut *r.mesh;
    let mut selection = None;
    match &shape[..] {
        b"UNSTRUCTURED_GRID" | b"POLYDATA" => {
            let points = points.ok_or(DAMAGED)?;
            let n = points.len() / 3;
            mesh.center_on([0, 1, 2].map(|k| points.float(3 * (n / 2) + k)));
            for i in 0..n {
                mesh.add_point([0, 1, 2].map(|k| points.float(3 * i + k)))?;
            }
            if shape[0] == b'U' {
                if let Some(cells) = &lists[0] {
                    let types = types.ok_or(DAMAGED)?;
                    cells.each(|i, nodes| add_cell(mesh, types.integer(i), nodes, 0))?;
                }
            } else {
                for (cells, kind) in lists.iter().zip([2, 4, 7, 6]) {
                    if let Some(cells) = cells {
                        cells.each(|_, nodes| add_cell(mesh, kind, nodes, 0))?;
                    }
                }
            }
        }
        b"STRUCTURED_POINTS" => {
            let place = |i: [usize; 3]| [0, 1, 2].map(|k| origin[k] + spacing[k] * i[k] as f64);
            selection = Some(structured::add(mesh, dimensions.ok_or(DAMAGED)?, place)?);
        }
        b"STRUCTURED_GRID" => {
            let (d, points) = (dimensions.ok_or(DAMAGED)?, points.ok_or(DAMAGED)?);
            if structured::counts(d).is_none_or(|(n, _)| n > points.len() / 3) {
                return Err(DAMAGED.into());
            }
            let place = |i: [usize; 3]| {
                let n = i[0] + d[0] as usize * (i[1] + d[1] as usize * i[2]);
                [0, 1, 2].map(|k| points.float(3 * n + k))
            };
            selection = Some(structured::add(mesh, d, place)?);
        }
        b"RECTILINEAR_GRID" => {
            let [Some(x), Some(y), Some(z)] = &axes else { return Err(DAMAGED.into()) };
            let d = [x, y, z].map(|a| a.len() as i64);
            selection = Some(structured::add(mesh, d, |i| [x.float(i[0]), y.float(i[1]), z.float(i[2])])?);
        }
        b"FIELD" => return Err("This VTK file has a table, not a mesh.".into()),
        _ => return Err("This kind of VTK file is not supported.".into()),
    }
    match r.attributes(selection.as_ref()) {
        Err(Error::Message(_)) => r.mesh.note("A part of the results is damaged, and is left out."),
        other => other?,
    }
    r.mesh.options.check()
}
