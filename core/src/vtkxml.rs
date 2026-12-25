//! VTK's XML formats, from the description in "VTK File Formats": .vtu, .vtp,
//! .vts, .vtr and .vti.

use crate::array::{parse_text, Array, Compressor, Encoding, Kind};
use crate::field::{self, Location};
use crate::mesh::Mesh;
use crate::model::{Error, Result, TOO_LARGE};
use crate::scan::{self, Cursor};
use crate::structured;
use crate::vtk::{add_cell, hide_ghosts, Cells, GHOSTS};
use crate::xml::{Element as Tag, Node, Xml};

const DAMAGED: &str = "The file is damaged or incomplete.";

#[derive(Clone, Copy, PartialEq)]
enum Source<'a> {
    Text(&'a [u8]),
    Base64(&'a [u8]),
    Appended(usize),
}

/// A DataArray element. Its numbers are decoded only when they are needed.
struct Raw<'a> {
    parent: Vec<u8>,
    name: String,
    kind: Option<Kind>,
    components: usize,
    component_names: Vec<String>,
    step: Option<i64>,
    source: Source<'a>,
    active: bool,
}

struct Decoder<'a> {
    encoding: Encoding,
    /// The data after the underscore, and if it is base64.
    appended: Option<(&'a [u8], bool)>,
    /// How much compressed data may still expand to.
    budget: usize,
}
impl<'a> Decoder<'a> {
    fn decode(&mut self, raw: &Raw<'a>, most: usize, mesh: &Mesh) -> Result<Array<'a>> {
        mesh.options.check()?;
        let kind = raw.kind.ok_or("The file has an array of an unknown type.")?;
        let most_bytes = most.checked_mul(kind.size()).ok_or(TOO_LARGE)?;
        let (data, is_base64) = match raw.source {
            Source::Text(text) => return Ok(Array::Numbers(parse_text(&mut Cursor::new(text), most, mesh.options)?)),
            Source::Base64(text) => (text.trim_ascii(), true),
            Source::Appended(offset) => {
                let (all, is_base64) = self.appended.ok_or(DAMAGED)?;
                (all.get(offset..).ok_or(DAMAGED)?, is_base64)
            }
        };
        Ok(Array::Bytes { kind, big: self.encoding.big, data: self.encoding.decode(data, is_base64, most_bytes, &mut self.budget)? })
    }
}

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "Int8" => Kind::I8,
        "UInt8" => Kind::U8,
        "Int16" => Kind::I16,
        "UInt16" => Kind::U16,
        "Int32" => Kind::I32,
        "UInt32" => Kind::U32,
        "Int64" => Kind::I64,
        "UInt64" => Kind::U64,
        "Float32" => Kind::F32,
        "Float64" => Kind::F64,
        _ => return None,
    })
}
fn numbers<const N: usize>(tag: &Tag, name: &str) -> Option<[f64; N]> {
    let text = tag.string(name)?;
    let list: Vec<f64> = scan::words(text.as_bytes()).filter_map(scan::number).filter(|v| v.is_finite()).collect();
    list.try_into().ok()
}
fn size(tag: &Tag, name: &str) -> usize {
    tag.integer(name).and_then(|n| usize::try_from(n).ok()).unwrap_or(0)
}

/// Results that are put together at the same time, each step on its own.
const MAX_PENDING: usize = 4000;

/// Results of one kind, put together from all pieces.
struct Pending {
    name: String,
    location: Location,
    components: usize,
    component_names: Vec<String>,
    step: Option<i64>,
    active: bool,
    values: Vec<f32>,
}

#[derive(Default)]
struct Piece<'a> {
    points: usize,
    cells: usize,
    /// Vertices, lines, polygons, strips.
    lists: [usize; 4],
    extent: Option<[f64; 6]>,
    arrays: Vec<Raw<'a>>,
}

struct Grid {
    shape: Vec<u8>,
    extent: Option<[f64; 6]>,
    origin: [f64; 3],
    spacing: [f64; 3],
    direction: [f64; 9],
}

impl<'a> Piece<'a> {
    fn find(&self, parent: &[u8], name: &str) -> Option<&Raw<'a>> {
        self.arrays.iter().find(|a| a.parent == parent && a.name.eq_ignore_ascii_case(name))
    }
    fn lists_of(&self, d: &mut Decoder<'a>, mesh: &Mesh, parent: &[u8], count: usize) -> Result<Cells<'a>> {
        let (Some(ends), Some(nodes)) = (self.find(parent, "offsets"), self.find(parent, "connectivity")) else { return Err(DAMAGED.into()) };
        let ends = d.decode(ends, count, mesh)?;
        if ends.len() < count {
            return Err(DAMAGED.into());
        }
        let total = if count == 0 { 0 } else { usize::try_from(ends.integer(count - 1)).map_err(|_| DAMAGED)? };
        Ok(Cells { ends: Some(ends), leading_zero: false, nodes: d.decode(nodes, total, mesh)?, count })
    }

    /// The faces of the polyhedra, each as the number of faces and then each face.
    fn polyhedra(&self, d: &mut Decoder<'a>, mesh: &Mesh) -> Result<Option<Vec<Vec<u32>>>> {
        let count = self.cells;
        let mut out = vec![Vec::new(); count];
        let limit = mesh.options.max_items;
        if let (Some(faces), Some(ends)) = (self.find(b"Cells", "faces"), self.find(b"Cells", "faceoffsets")) {
            let ends = d.decode(ends, count, mesh)?;
            let faces = d.decode(faces, limit, mesh)?;
            // An offset is where the faces of a cell end, or -1.
            let mut start = 0;
            for (i, list) in out.iter_mut().enumerate() {
                let Ok(end) = usize::try_from(ends.integer(i)) else { continue };
                if end < start || end > faces.len() {
                    return Err(DAMAGED.into());
                }
                list.extend((start..end).map(|k| faces.index(k)));
                start = end;
            }
            return Ok(Some(out));
        }
        let names = ["face_connectivity", "face_offsets", "polyhedron_to_faces", "polyhedron_offsets"].map(|n| self.find(b"Cells", n));
        let [Some(nodes), Some(ends), Some(cell_faces), Some(cell_ends)] = names else { return Ok(None) };
        let nodes = d.decode(nodes, limit, mesh)?;
        let ends = d.decode(ends, limit, mesh)?;
        let cell_faces = d.decode(cell_faces, limit, mesh)?;
        let cell_ends = d.decode(cell_ends, count, mesh)?;
        let (mut start, mut stored) = (0, 0);
        for (i, list) in out.iter_mut().enumerate() {
            let end = usize::try_from(cell_ends.integer(i)).ok().filter(|&e| e >= start && e <= cell_faces.len()).ok_or(DAMAGED)?;
            if end > start {
                list.push((end - start) as u32);
            }
            for k in start..end {
                let f = cell_faces.index(k) as usize;
                let from = if f == 0 { 0 } else { ends.integer(f - 1) };
                let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(ends.integer(f))) else { return Err(DAMAGED.into()) };
                stored += to.saturating_sub(from);
                if from > to || to > nodes.len() || stored > limit {
                    return Err(DAMAGED.into());
                }
                list.push((to - from) as u32);
                list.extend((from..to).map(|n| nodes.index(n)));
            }
            start = end;
        }
        Ok(Some(out))
    }

    fn read(&self, grid: &Grid, d: &mut Decoder<'a>, mesh: &mut Mesh, pending: &mut Vec<Pending>) -> Result<()> {
        let (first_point, first_cell) = (mesh.points.len(), mesh.elements.len());
        let mut selection = None;
        let is_block = !matches!(&grid.shape[..], b"UnstructuredGrid" | b"PolyData");
        if !is_block {
            if self.points == 0 {
                return Ok(());
            }
            if self.points > mesh.options.max_items || self.cells > mesh.options.max_items {
                return Err(TOO_LARGE.into());
            }
            let points = self.arrays.iter().find(|a| a.parent == b"Points").ok_or(DAMAGED)?;
            let points = d.decode(points, self.points * 3, mesh)?;
            if points.len() < self.points * 3 {
                return Err(DAMAGED.into());
            }
            mesh.center_on([0, 1, 2].map(|k| points.float(3 * (self.points / 2) + k)));
            for i in 0..self.points {
                mesh.add_point([0, 1, 2].map(|k| points.float(3 * i + k)))?;
            }
        }
        let base = first_point as u32;
        match &grid.shape[..] {
            b"UnstructuredGrid" => {
                if self.cells > 0 {
                    let cells = self.lists_of(d, mesh, b"Cells", self.cells)?;
                    let types = d.decode(self.find(b"Cells", "types").ok_or(DAMAGED)?, self.cells, mesh)?;
                    if types.len() < self.cells {
                        return Err(DAMAGED.into());
                    }
                    let polyhedra = if (0..self.cells).any(|i| types.integer(i) == 42) { self.polyhedra(d, mesh)? } else { None };
                    cells.each(|i, nodes| {
                        let kind = types.integer(i);
                        if kind == 42 {
                            nodes.clear();
                            nodes.extend(polyhedra.iter().flat_map(|p| &p[i]));
                        }
                        add_cell(mesh, kind, nodes, base)
                    })?;
                }
            }
            b"PolyData" => {
                for (i, (parent, kind)) in [(&b"Verts"[..], 2), (b"Lines", 4), (b"Polys", 7), (b"Strips", 6)].into_iter().enumerate() {
                    if self.lists[i] > mesh.options.max_items {
                        return Err(TOO_LARGE.into());
                    }
                    if self.lists[i] > 0 {
                        self.lists_of(d, mesh, parent, self.lists[i])?.each(|_, nodes| add_cell(mesh, kind, nodes, base))?;
                    }
                }
            }
            _ => {
                let e = self.extent.or(grid.extent).ok_or(DAMAGED)?;
                let dimensions = [0, 1, 2].map(|k| ((e[2 * k + 1] - e[2 * k]) as i64).saturating_add(1));
                let (all, _) = structured::counts(dimensions).ok_or("The size of the grid is damaged, or it is too large to preview.")?;
                let n = dimensions.map(|d| d as usize);
                selection = Some(match &grid.shape[..] {
                    b"ImageData" => structured::add(mesh, dimensions, |i| {
                        let local = [0, 1, 2].map(|k| grid.spacing[k] * (e[2 * k] + i[k] as f64));
                        [0, 1, 2].map(|k| grid.origin[k] + (0..3).map(|j| grid.direction[3 * k + j] * local[j]).sum::<f64>())
                    })?,
                    b"RectilinearGrid" => {
                        let raw: Vec<&Raw> = self.arrays.iter().filter(|a| a.parent == b"Coordinates").collect();
                        let [x, y, z] = raw[..] else { return Err(DAMAGED.into()) };
                        let (x, y, z) = (d.decode(x, n[0], mesh)?, d.decode(y, n[1], mesh)?, d.decode(z, n[2], mesh)?);
                        if x.len() < n[0] || y.len() < n[1] || z.len() < n[2] {
                            return Err(DAMAGED.into());
                        }
                        structured::add(mesh, dimensions, |i| [x.float(i[0]), y.float(i[1]), z.float(i[2])])?
                    }
                    _ => {
                        let points = self.arrays.iter().find(|a| a.parent == b"Points").ok_or(DAMAGED)?;
                        let points = d.decode(points, all.checked_mul(3).ok_or(TOO_LARGE)?, mesh)?;
                        if points.len() / 3 < all {
                            return Err(DAMAGED.into());
                        }
                        structured::add(mesh, dimensions, |i| {
                            let at = i[0] + n[0] * (i[1] + n[1] * i[2]);
                            [0, 1, 2].map(|k| points.float(3 * at + k))
                        })?
                    }
                });
            }
        }

        if let Some(raw) = self.find(b"CellData", GHOSTS) {
            let all = selection.as_ref().map_or(mesh.elements.len() - first_cell, |s| s.all_cells);
            let ghosts = d.decode(raw, all, mesh)?;
            hide_ghosts(mesh, &ghosts, first_cell, selection.as_ref());
        }
        for raw in &self.arrays {
            let (location, first, stored) = match &raw.parent[..] {
                b"PointData" => (Location::Point, first_point, mesh.points.len() - first_point),
                b"CellData" => (Location::Cell, first_cell, mesh.elements.len() - first_cell),
                _ => continue,
            };
            if raw.kind.is_none() || stored == 0 || raw.name == GHOSTS {
                continue; // text, or nothing to show
            }
            let (items, select) = match (&selection, location) {
                (Some(s), Location::Point) => (s.all_points, Some(&s.points[..])),
                (Some(s), Location::Cell) => (s.all_cells, Some(&s.cells[..])),
                _ => (stored, None),
            };
            let c = raw.components;
            if pending.len() >= MAX_PENDING && !pending.iter().any(|p| p.name == raw.name) {
                mesh.fields.skipped += 1;
                continue; // before decoding it
            }
            let array = match d.decode(raw, items.saturating_mul(c), mesh) {
                Ok(a) if a.len() / c.max(1) >= items => a,
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                _ => {
                    mesh.fields.skipped += 1;
                    continue;
                }
            };
            let same = |p: &Pending| p.name == raw.name && p.location == location && p.components == c && p.step == raw.step;
            let known = pending.iter().position(same);
            if known.is_none() && pending.len() >= MAX_PENDING {
                mesh.fields.skipped += 1;
                continue;
            }
            let before = known.map_or(0, |i| pending[i].values.len() / c);
            if first < before || !mesh.fields.reserve(first + stored - before, c) {
                continue;
            }
            let index = known.unwrap_or_else(|| {
                pending.push(Pending {
                    name: raw.name.clone(),
                    location,
                    components: c,
                    component_names: raw.component_names.clone(),
                    step: raw.step,
                    active: raw.active,
                    values: vec![],
                });
                pending.len() - 1
            });
            let values = &mut pending[index].values;
            values.resize((first + stored) * c, f32::NAN);
            field::copy(&array, items, c, select, &mut values[first * c..]);
        }
        Ok(())
    }
}

pub fn read(data: &[u8], mesh: &mut Mesh) -> Result<()> {
    // What follows this tag may be anything but XML.
    let (markup, tail) = match scan::find(data, b"<AppendedData") {
        Some(at) => data.split_at(at),
        None => (data, &data[data.len()..]),
    };
    let head_end = tail.iter().position(|&b| b == b'>').unwrap_or(0);
    let appended = tail[head_end..].iter().take(4096).position(|&b| b == b'_').map(|i| {
        let is_base64 = scan::find(&tail[..head_end], b"base64").is_some();
        (&tail[head_end + i + 1..], is_base64)
    });
    let encoding = Encoding { big: false, header: Kind::U32, compressor: Compressor::None };
    let budget = data.len().saturating_mul(1100).clamp(1_000_000, 1_500_000_000);
    let mut decoder = Decoder { encoding, appended, budget };

    // The parser takes UTF-8 only. Other files are most likely Latin-1, and only names can have such letters.
    let converted = std::str::from_utf8(markup).is_err().then(|| markup.iter().map(|&b| char::from(b)).collect::<String>());
    let mut xml = Xml::new(converted.as_ref().map_or(markup, |s| s.as_bytes()));
    let mut grid = Grid { shape: vec![], extent: None, origin: [0.0; 3], spacing: [1.0; 3], direction: [1., 0., 0., 0., 1., 0., 0., 0., 1.] };
    let mut times: Vec<f64> = vec![];
    let mut time = None;
    let mut path: Vec<Vec<u8>> = vec![];
    let mut piece: Option<Piece> = None;
    let mut active: [Option<String>; 2] = [None, None];
    let mut whole: Vec<Raw> = vec![]; // of the file, not of a piece
    let mut pending = vec![];
    let mut done = 0;
    let mut result = Ok(());
    let mut nodes = 0usize;
    loop {
        if nodes & 0xFFFF == 0 {
            mesh.options.check()?;
        }
        nodes += 1;
        let node = match xml.next() {
            Ok(Some(n)) => n,
            Ok(None) => break,
            Err(e) => {
                result = Err(e);
                break;
            }
        };
        match node {
            Node::Start(tag) => {
                let parent = path.last().cloned().unwrap_or_default();
                match tag.name() {
                    b"VTKFile" => {
                        let shape = tag.string("type").unwrap_or_default();
                        mesh.format = format!("VTK {}", scan::label(shape.as_bytes()));
                        match &shape[..] {
                            "UnstructuredGrid" | "PolyData" | "StructuredGrid" | "RectilinearGrid" | "ImageData" => {}
                            _ if shape.starts_with('P') => return Err("This file only lists the parts of a mesh. Open the parts instead.".into()),
                            _ => return Err("This kind of VTK file is not supported.".into()),
                        }
                        grid.shape = shape.into_bytes();
                        decoder.encoding.big = tag.string("byte_order").is_some_and(|b| b == "BigEndian");
                        if tag.string("header_type").is_some_and(|h| h == "UInt64") {
                            decoder.encoding.header = Kind::U64;
                        }
                        decoder.encoding.compressor = match tag.string("compressor").as_deref() {
                            None | Some("") => Compressor::None,
                            Some("vtkZLibDataCompressor") => Compressor::Zlib,
                            Some("vtkLZ4DataCompressor") => Compressor::Lz4,
                            Some(_) => return Err("This file is compressed in a way that is not supported. Save it with zlib, LZ4 or no compression.".into()),
                        };
                    }
                    name if name == grid.shape && parent == b"VTKFile" => {
                        grid.extent = numbers(&tag, "WholeExtent");
                        grid.origin = numbers(&tag, "Origin").unwrap_or(grid.origin);
                        grid.spacing = numbers(&tag, "Spacing").unwrap_or(grid.spacing);
                        grid.direction = numbers(&tag, "Direction").unwrap_or(grid.direction);
                        let list = tag.string("TimeValues").unwrap_or_default();
                        times = scan::words(list.as_bytes()).filter_map(scan::number).take(100_000).collect();
                    }
                    b"Piece" => {
                        let lists = ["NumberOfVerts", "NumberOfLines", "NumberOfPolys", "NumberOfStrips"].map(|n| size(&tag, n));
                        let (points, cells) = (size(&tag, "NumberOfPoints"), size(&tag, "NumberOfCells"));
                        piece = Some(Piece { points, cells, lists, extent: numbers(&tag, "Extent"), arrays: vec![] });
                    }
                    b"PointData" => active[0] = tag.string("Scalars"),
                    b"CellData" => active[1] = tag.string("Scalars"),
                    b"DataArray" | b"Array" => {
                        let components = tag.integer("NumberOfComponents").map_or(1, |c| usize::try_from(c).unwrap_or(0).max(1));
                        let name = scan::label(tag.string("Name").unwrap_or_default().as_bytes());
                        let format = tag.string("format").unwrap_or_default();
                        let source = match &format[..] {
                            "appended" => Source::Appended(size(&tag, "offset")),
                            "binary" => Source::Base64(b""),
                            _ => Source::Text(b""),
                        };
                        let component_names = (0..components.min(field::MAX_COMPONENTS))
                            .map(|i| scan::label(tag.string(&format!("ComponentName{i}")).unwrap_or_default().as_bytes()))
                            .collect();
                        let raw = Raw {
                            active: active[usize::from(parent == b"CellData")].as_deref() == Some(&name),
                            parent,
                            name,
                            kind: tag.string("type").and_then(|t| kind(&t)),
                            components,
                            component_names,
                            step: tag.integer("TimeStep"),
                            source,
                        };
                        let list = piece.as_mut().map_or(&mut whole, |p| &mut p.arrays);
                        // The same points for each time step: one is enough.
                        list.push(raw);
                        if list.len() > 100_000 {
                            return Err(TOO_LARGE.into());
                        }
                    }
                    _ => {}
                }
                if path.len() > 64 {
                    return Err(DAMAGED.into());
                }
                path.push(tag.name().to_vec());
            }
            Node::Text(text) => {
                if path.last().is_some_and(|p| p == b"DataArray") && !text.trim_ascii().is_empty() {
                    if let Some(raw) = piece.as_mut().map_or(&mut whole, |p| &mut p.arrays).last_mut() {
                        match raw.source {
                            Source::Text(b"") => raw.source = Source::Text(text),
                            Source::Base64(b"") => raw.source = Source::Base64(text),
                            _ => {}
                        }
                    }
                }
            }
            Node::End(name) => {
                path.pop();
                if name == b"Piece" {
                    if let Some(p) = piece.take() {
                        for raw in whole.drain(..) {
                            if raw.name.eq_ignore_ascii_case("TimeValue") && raw.kind.is_some() {
                                time = decoder.decode(&raw, 1, mesh).ok().filter(|a| a.len() > 0).map(|a| a.float(0));
                            }
                        }
                        p.read(&grid, &mut decoder, mesh, &mut pending)?;
                        done += 1;
                    }
                }
            }
        }
    }
    if done == 0 {
        result?;
        return Err(DAMAGED.into());
    }
    if result.is_err() || piece.is_some() {
        mesh.note("The file is damaged. Only a part of it is shown.");
    }
    for p in pending {
        let time = match p.step.and_then(|s| usize::try_from(s).ok()) {
            Some(s) => Some(times.get(s).copied().unwrap_or(s as f64)),
            None => time,
        };
        if let Some(f) = mesh.fields.add(p.name, p.location, p.components, time, p.values) {
            f.active |= p.active;
            f.component_names = p.component_names;
        }
    }
    Ok(())
}
