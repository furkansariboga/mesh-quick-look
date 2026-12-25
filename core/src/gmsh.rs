//! Gmsh's MSH format, versions 2.x, 4.1 and 4.2, text and binary. Written from the
//! description of the file format in the Gmsh reference manual.

use crate::array::{Array, Kind};
use crate::element::Element;
use crate::field::{Location, MAX_COMPONENTS};
use crate::mesh::Mesh;
use crate::model::{Error, Result, NONE, TOO_LARGE};
use crate::scan::{self, Cursor};
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

const DAMAGED: &str = "The file is damaged or incomplete.";

/// The number of nodes of an element type.
fn node_count(kind: i64) -> Option<usize> {
    const COUNTS: [u16; 32] =
        [0, 2, 3, 4, 4, 8, 6, 5, 3, 6, 9, 10, 27, 18, 14, 1, 8, 20, 15, 13, 9, 10, 12, 15, 15, 21, 4, 5, 6, 20, 35, 56];
    let k = usize::try_from(kind).ok()?;
    // The orders of a family follow one another. `o` is the order.
    Some(match k {
        1..=31 => COUNTS[k].into(),
        62..=66 => k - 62 + 7, // lines
        42..=46 => {
            let o = k - 42 + 6;
            (o + 1) * (o + 2) / 2
        }
        36..=38 => (k - 36 + 4).pow(2),
        47..=51 => (k - 47 + 7).pow(2),
        71..=75 => {
            let o = k - 71 + 6;
            (o + 1) * (o + 2) * (o + 3) / 6
        }
        92..=98 => (k - 92 + 4).pow(3),
        90 | 91 | 106..=110 => {
            let o = if k < 100 { k - 90 + 3 } else { k - 106 + 5 };
            (o + 1).pow(2) * (o + 2) / 2
        }
        118..=124 => {
            let o = k - 118 + 3;
            (o + 1) * (o + 2) * (2 * o + 3) / 6
        }
        // With nodes on the edges only.
        52..=56 => 3 * (k - 52 + 6),
        39..=41 => 4 * (k - 39 + 3),
        57..=61 => 4 * (k - 57 + 6),
        137 => 16,
        32 | 33 => 4 + 6 * (k - 32 + 3),
        79..=83 => 4 + 6 * (k - 79 + 5),
        99..=105 => 8 + 12 * (k - 99 + 2),
        111..=117 => 6 + 9 * (k - 111 + 2),
        125..=131 => 5 + 8 * (k - 125 + 2),
        _ => return None,
    })
}

/// The element, and where VTK's order finds its nodes in Gmsh's order.
fn shape(kind: i64) -> (Element, &'static [u8]) {
    use Element::*;
    match kind {
        1 => (Line, &[0, 1]),
        8 => (Line, &[0, 2, 1]),
        26 => (Line, &[0, 2, 3, 1]),
        27 => (Line, &[0, 2, 3, 4, 1]),
        28 => (Line, &[0, 2, 3, 4, 5, 1]),
        // The ends, and straight in between.
        62..=66 => (Line, &[0, 1]),
        2 | 20..=25 | 42..=46 | 52..=56 => (Tri3, &[0, 1, 2]),
        3 | 36..=41 | 47..=51 | 57..=61 => (Quad4, &[0, 1, 2, 3]),
        4 | 29..=33 | 71..=75 | 79..=83 | 137 => (Tet4, &[0, 1, 2, 3]),
        5 | 92..=105 => (Hex8, &[0, 1, 2, 3, 4, 5, 6, 7]),
        6 | 90 | 91 | 106..=117 => (Wedge6, &[0, 1, 2, 3, 4, 5]),
        7 | 118..=131 => (Pyramid5, &[0, 1, 2, 3, 4]),
        9 => (Tri6, &[0, 1, 2, 3, 4, 5]),
        10 | 16 => (Quad8, &[0, 1, 2, 3, 4, 5, 6, 7]),
        11 => (Tet10, &[0, 1, 2, 3, 4, 5, 6, 7, 9, 8]),
        12 | 17 => (Hex20, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 11, 13, 9, 16, 18, 19, 17, 10, 12, 14, 15]),
        13 | 18 => (Wedge15, &[0, 1, 2, 3, 4, 5, 6, 9, 7, 12, 14, 13, 8, 10, 11]),
        14 | 19 => (Pyramid13, &[0, 1, 2, 3, 4, 5, 8, 10, 6, 7, 9, 11, 12]),
        15 => (Point, &[0]),
        _ => (Unknown, &[]),
    }
}

/// From the numbers in the file to places in a list.
enum Numbers {
    /// 1, 2, 3, …
    Sequence(usize),
    Table(Vec<u32>),
    Map(HashMap<i64, u32>),
}
impl Numbers {
    fn new(tags: &[i64]) -> Self {
        if tags.iter().enumerate().all(|(i, &t)| t == i as i64 + 1) {
            return Numbers::Sequence(tags.len());
        }
        let most = tags.iter().copied().max().unwrap_or(0);
        if tags.iter().all(|&t| t >= 0) && most < tags.len() as i64 * 4 + 1000 {
            let mut table = vec![NONE; most as usize + 1];
            tags.iter().enumerate().for_each(|(i, &t)| table[t as usize] = i as u32);
            return Numbers::Table(table);
        }
        Numbers::Map(tags.iter().enumerate().map(|(i, &t)| (t, i as u32)).collect())
    }
    fn find(&self, tag: i64) -> u32 {
        match self {
            Numbers::Sequence(n) => u32::try_from(tag.saturating_sub(1)).ok().filter(|&t| (t as usize) < *n).unwrap_or(NONE),
            Numbers::Table(t) => usize::try_from(tag).ok().and_then(|i| t.get(i)).copied().unwrap_or(NONE),
            Numbers::Map(m) => m.get(&tag).copied().unwrap_or(NONE),
        }
    }
}

struct Reader<'a, 'm, 'o> {
    cursor: Cursor<'a>,
    binary: bool,
    big: bool,
    /// The size of a size_t in version 4.
    word: Kind,
    version: f64,
    mesh: &'m mut Mesh<'o>,
    node_tags: Vec<i64>,
    /// Made from `node_tags`, and good for the same number of them.
    node_numbers: (usize, Rc<Numbers>),
    element_tags: Vec<i64>,
    /// The names of the physical groups, by dimension and number.
    names: HashMap<(i64, i64), String>,
    /// The first physical group of an entity.
    entities: HashMap<(i64, i64), i64>,
}

/// Reads numbers in the way of the file.
struct Records<'c, 'a> {
    cursor: &'c mut Cursor<'a>,
    binary: bool,
    big: bool,
}
impl<'a> Records<'_, 'a> {
    fn list(&mut self, kind: Kind, n: usize) -> Result<Array<'a>> {
        if self.binary {
            let data = n.checked_mul(kind.size()).and_then(|size| self.cursor.take(size)).ok_or(DAMAGED)?;
            return Ok(Array::Bytes { kind, big: self.big, data: Cow::Borrowed(data) });
        }
        // Each number needs two bytes at least.
        if n > self.cursor.rest().len() {
            return Err(DAMAGED.into());
        }
        let mut values = Vec::with_capacity(n);
        for _ in 0..n {
            values.push(self.cursor.word().and_then(scan::number).ok_or(DAMAGED)?);
        }
        Ok(Array::Numbers(values))
    }
    fn one(&mut self, kind: Kind) -> Result<i64> {
        Ok(self.list(kind, 1)?.integer(0))
    }
}

impl<'a> Reader<'a, '_, '_> {
    fn node_numbers(&mut self) -> Rc<Numbers> {
        if self.node_numbers.0 != self.node_tags.len() {
            self.node_numbers = (self.node_tags.len(), Rc::new(Numbers::new(&self.node_tags)));
        }
        self.node_numbers.1.clone()
    }
    fn list(&mut self, kind: Kind, n: usize) -> Result<Array<'a>> {
        Records { cursor: &mut self.cursor, binary: self.binary, big: self.big }.list(kind, n)
    }
    fn one(&mut self, kind: Kind) -> Result<i64> {
        Ok(self.list(kind, 1)?.integer(0))
    }
    fn int(&mut self) -> Result<i64> {
        self.one(Kind::I32)
    }
    fn size(&mut self) -> Result<usize> {
        usize::try_from(self.one(self.word)?).map_err(|_| DAMAGED.into())
    }
    /// A number that is text in binary files too.
    fn text_number(&mut self) -> Result<usize> {
        let word = self.cursor.word().and_then(scan::integer).and_then(|n| usize::try_from(n).ok());
        word.ok_or(DAMAGED.into())
    }
    fn text_count(&mut self) -> Result<usize> {
        let n = self.text_number()?;
        self.cursor.line(); // the data starts on the next line
        Ok(n)
    }

    fn group(&mut self, dimension: i64, physical: i64, entity: i64) -> u32 {
        if physical == 0 {
            return self.mesh.group(&format!("{} {entity}", ["Point", "Curve", "Surface", "Volume"][dimension.clamp(0, 3) as usize]));
        }
        // The sign is a direction.
        let physical = physical.saturating_abs();
        let name = self.names.get(&(dimension, physical)).cloned();
        self.mesh.group(&name.unwrap_or_else(|| format!("Group {physical} ({dimension}D)")))
    }

    fn physical_names(&mut self) -> Result<()> {
        for _ in 0..self.text_count()? {
            let line = self.cursor.full_line().ok_or(DAMAGED)?;
            let mut w = scan::words(line);
            let mut next = || w.next().and_then(scan::integer);
            let (Some(dimension), Some(tag)) = (next(), next()) else { return Err(DAMAGED.into()) };
            let mut parts = line.splitn(2, |&b| b == b'"');
            let name = parts.nth(1).map(|n| scan::label(n.strip_suffix(b"\"").unwrap_or(n))).unwrap_or_default();
            if !name.is_empty() {
                self.names.insert((dimension, tag), name);
            }
        }
        Ok(())
    }

    fn entities(&mut self, partitioned: bool) -> Result<()> {
        if partitioned {
            self.size()?;
            let ghosts = self.size()?;
            self.list(Kind::I32, ghosts.checked_mul(2).ok_or(DAMAGED)?)?;
        }
        let counts = [self.size()?, self.size()?, self.size()?, self.size()?];
        for (dimension, count) in counts.into_iter().enumerate() {
            for _ in 0..count {
                let tag = self.int()?;
                if partitioned {
                    self.list(Kind::I32, 2)?;
                    let partitions = self.size()?;
                    self.list(Kind::I32, partitions)?;
                }
                self.list(Kind::F64, if dimension == 0 { 3 } else { 6 })?;
                let groups = self.size()?;
                let groups = self.list(Kind::I32, groups)?;
                if groups.len() > 0 {
                    self.entities.insert((dimension as i64, tag), groups.integer(0));
                }
                if dimension > 0 {
                    let borders = self.size()?;
                    self.list(Kind::I32, borders)?;
                    if self.version > 4.15 {
                        let embedded = self.size()?;
                        self.list(Kind::I32, embedded.checked_mul(2).ok_or(DAMAGED)?)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn nodes_2(&mut self) -> Result<()> {
        let n = self.text_count()?;
        if n > self.mesh.options.max_items {
            return Err(TOO_LARGE.into());
        }
        for _ in 0..n {
            let tag = self.int()?;
            let p = self.list(Kind::F64, 3)?;
            self.node_tags.push(tag);
            self.mesh.add_point([p.float(0), p.float(1), p.float(2)])?;
        }
        Ok(())
    }
    fn nodes_4(&mut self) -> Result<()> {
        let blocks = self.size()?;
        self.list(self.word, 3)?;
        for _ in 0..blocks {
            let head = self.list(Kind::I32, 3)?;
            let per_node = if head.integer(2) == 0 { 3 } else { 3 + head.integer(0).clamp(0, 3) as usize };
            let n = self.size()?;
            let tags = self.list(self.word, n)?;
            self.node_tags.extend((0..n).map(|i| tags.integer(i)));
            let p = self.list(Kind::F64, n.checked_mul(per_node).ok_or(DAMAGED)?)?;
            for i in 0..n {
                self.mesh.add_point([0, 1, 2].map(|k| p.float(i * per_node + k)))?;
            }
        }
        Ok(())
    }

    fn add(&mut self, numbers: &Numbers, kind: i64, tag: i64, nodes: &Array, first: usize, group: u32) -> Result<()> {
        let (element, order) = shape(kind);
        let mut list = [0; 20];
        for (l, &o) in list.iter_mut().zip(order) {
            *l = numbers.find(nodes.integer(first + usize::from(o)));
        }
        self.element_tags.push(tag);
        self.mesh.add_element(element, &list[..order.len()], group)
    }
    fn elements_2(&mut self) -> Result<()> {
        let numbers = self.node_numbers();
        let n = self.text_count()?;
        let mut done = 0;
        while done < n {
            // Binary files have runs of elements of one type.
            let (kind, run, tags, own_tag) = if self.binary {
                let h = self.list(Kind::I32, 3)?;
                (h.integer(0), usize::try_from(h.integer(1)).unwrap_or(0).max(1), h.integer(2), None)
            } else {
                let h = self.list(Kind::I32, 3)?;
                (h.integer(1), 1, h.integer(2), Some(h.integer(0)))
            };
            let tags = usize::try_from(tags).ok().filter(|&t| t < 10_000).ok_or(DAMAGED)?;
            let size = node_count(kind).ok_or("The file has an element type that is not supported.")?;
            for _ in 0..run {
                let tag = match own_tag {
                    Some(t) => t,
                    None => self.int()?,
                };
                let t = self.list(Kind::I32, tags)?;
                let nodes = self.list(Kind::I32, size)?;
                let or_zero = |i: usize| if i < tags { t.integer(i) } else { 0 };
                let group = self.group(shape(kind).0.dimension().into(), or_zero(0), or_zero(1));
                self.add(&numbers, kind, tag, &nodes, 0, group)?;
            }
            done += run;
        }
        Ok(())
    }
    fn elements_4(&mut self) -> Result<()> {
        let numbers = self.node_numbers();
        let blocks = self.size()?;
        self.list(self.word, 3)?;
        for _ in 0..blocks {
            let head = self.list(Kind::I32, 3)?;
            let (dimension, entity, kind) = (head.integer(0), head.integer(1), head.integer(2));
            let n = self.size()?;
            let row = node_count(kind).ok_or("The file has an element type that is not supported.")? + 1;
            let physical = self.entities.get(&(dimension, entity)).copied().unwrap_or(0);
            let group = self.group(dimension, physical, entity);
            // In parts, so that text doesn't need much memory.
            let mut left = n;
            while left > 0 {
                let part = left.min(10_000);
                let list = self.list(self.word, part * row)?;
                for i in 0..part {
                    self.add(&numbers, kind, list.integer(i * row), &list, i * row + 1, group)?;
                }
                left -= part;
            }
        }
        Ok(())
    }

    /// Polygons and polyhedra, since version 4.2.
    fn polytopes(&mut self) -> Result<()> {
        let numbers = self.node_numbers();
        let blocks = self.size()?;
        self.list(self.word, 3)?;
        for _ in 0..blocks {
            let head = self.list(Kind::I32, 3)?;
            let (dimension, entity, kind) = (head.integer(0), head.integer(1), head.integer(2));
            let n = self.size()?;
            self.list(self.word, n.checked_add(1).ok_or(DAMAGED)?)?; // where each one starts
            let physical = self.entities.get(&(dimension, entity)).copied().unwrap_or(0);
            let group = self.group(dimension, physical, entity);
            let mut nodes = vec![];
            for _ in 0..n {
                let tag = self.one(self.word)?;
                nodes.clear();
                let faces = if kind == 34 { 1 } else { self.size()? };
                if kind != 34 {
                    nodes.push(u32::try_from(faces).map_err(|_| DAMAGED)?);
                }
                for _ in 0..faces {
                    let size = self.size()?;
                    let ring = self.list(self.word, size)?;
                    if kind != 34 {
                        nodes.push(size as u32);
                    }
                    nodes.extend((0..size).map(|i| numbers.find(ring.integer(i))));
                }
                // The parts that Gmsh divided it into.
                let parts = self.size()?;
                self.list(self.word, parts.checked_mul(if kind == 34 { 3 } else { 4 }).ok_or(DAMAGED)?)?;
                self.element_tags.push(tag);
                self.mesh.add_element(if kind == 34 { Element::Polygon } else { Element::Polyhedron }, &nodes, group)?;
            }
        }
        Ok(())
    }

    /// Text in quotation marks, one per line.
    fn strings(&mut self) -> Result<Vec<String>> {
        let n = self.text_count()?;
        let mut out = vec![];
        for _ in 0..n {
            let line = self.cursor.full_line().ok_or(DAMAGED)?;
            out.push(scan::label(line.strip_prefix(b"\"").map_or(line, |l| l.strip_suffix(b"\"").unwrap_or(l))));
        }
        Ok(out)
    }
    fn data(&mut self, section: &[u8], known: &mut [Option<Numbers>; 2]) -> Result<()> {
        let name = self.strings()?.into_iter().next().filter(|n| !n.is_empty()).unwrap_or_else(|| "Result".into());
        let mut time = None;
        for i in 0..self.text_number()? {
            let v = self.cursor.word().and_then(scan::number).ok_or(DAMAGED)?;
            if i == 0 {
                time = Some(v);
            }
        }
        let mut tags = vec![];
        for _ in 0..self.text_number()? {
            tags.push(self.cursor.word().and_then(scan::integer).ok_or(DAMAGED)?);
            if tags.len() > 100 {
                return Err(DAMAGED.into());
            }
        }
        self.cursor.line();
        let [_, components, count, ..] = tags[..] else { return Err(DAMAGED.into()) };
        let components = usize::try_from(components).ok().filter(|&c| (1..=MAX_COMPONENTS).contains(&c)).ok_or(DAMAGED)?;
        let is_node = section == b"NodeData";
        let per_corner = section == b"ElementNodeData";
        let location = if is_node || per_corner { Location::Point } else { Location::Cell };
        let items = if location == Location::Point { self.mesh.points.len() } else { self.mesh.elements.len() };
        let tags = if is_node { &self.node_tags } else { &self.element_tags };
        // The numbers don't change between two time steps.
        let numbers = known[usize::from(is_node)].take().unwrap_or_else(|| Numbers::new(tags));
        let Some(mut values) = self.mesh.fields.allocate(items, components) else { return Ok(()) };
        let mut seen = if per_corner { vec![0u32; items] } else { vec![] };
        let mesh = &*self.mesh;
        // The results of one node or element: `v` from the number `first` on.
        let mut store = |tag: i64, corners: usize, v: &Array, first: usize| {
            let item = numbers.find(tag) as usize;
            if !per_corner {
                if item < items {
                    for (k, o) in values[item * components..(item + 1) * components].iter_mut().enumerate() {
                        *o = v.float(first + k) as f32;
                    }
                }
                return;
            }
            let element = mesh.elements.get(item);
            let nodes = element.map(|_| mesh.nodes_of(item)).unwrap_or_default();
            // Only the corners: these have the same order here and in the file.
            for (c, &node) in nodes.iter().enumerate().take(corners.min(corner_count(element))) {
                let node = node as usize;
                if node >= items {
                    continue;
                }
                seen[node] += 1;
                for (k, o) in values[node * components..(node + 1) * components].iter_mut().enumerate() {
                    let x = v.float(first + c * components + k) as f32;
                    *o = if seen[node] == 1 { x } else { *o + (x - *o) / seen[node] as f32 };
                }
            }
        };
        let (word, mut left) = (self.word, count);
        let mut reader = Records { cursor: &mut self.cursor, binary: self.binary, big: self.big };
        if self.version > 4.15 {
            let blocks = reader.one(word)?;
            reader.list(word, 3)?;
            for _ in 0..blocks {
                mesh.options.check()?;
                let corners = if per_corner { reader.list(Kind::I32, 2)?.integer(1) } else { 1 };
                let corners = usize::try_from(corners).ok().filter(|&c| c < 1000).ok_or(DAMAGED)?;
                let n = usize::try_from(reader.one(word)?).map_err(|_| DAMAGED)?;
                let row = corners * components;
                let tags = reader.list(word, n)?;
                let v = reader.list(Kind::F64, n.checked_mul(row).ok_or(DAMAGED)?)?;
                (0..n).for_each(|i| store(tags.integer(i), corners, &v, i * row));
            }
            left = 0;
        }
        for i in 0..left {
            if i & 0xF_FFFF == 0 {
                mesh.options.check()?;
            }
            let tag = reader.one(Kind::I32)?;
            let corners = if per_corner { reader.one(Kind::I32)? } else { 1 };
            let corners = usize::try_from(corners).ok().filter(|&c| c < 1000).ok_or(DAMAGED)?;
            let v = reader.list(Kind::F64, corners * components)?;
            store(tag, corners, &v, 0);
        }
        known[usize::from(is_node)] = Some(numbers);
        self.mesh.fields.add(name, location, components, time, values);
        Ok(())
    }
}

fn corner_count(element: Option<&Element>) -> usize {
    use Element::*;
    match element {
        Some(Tri3 | Tri6) => 3,
        Some(Quad4 | Quad8 | Tet4 | Tet10) => 4,
        Some(Hex8 | Hex20) => 8,
        Some(Wedge6 | Wedge15) => 6,
        Some(Pyramid5 | Pyramid13) => 5,
        Some(Point) => 1,
        _ => 0,
    }
}

pub fn read(data: &[u8], mesh: &mut Mesh) -> Result<()> {
    let start = data.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
    let begin = &data[start..];
    if !begin.starts_with(b"$") {
        // Other programs use this extension too.
        return Err(match begin.starts_with(b"(") {
            true => "This is a mesh of Ansys Fluent, which is not supported. Mesh Quick Look reads .msh files of Gmsh.",
            false => "This .msh file is not from Gmsh, so it can't be shown.",
        }
        .into());
    }
    mesh.hide_border_lines = true;
    let mut r = Reader {
        cursor: Cursor::new(data),
        binary: false,
        big: false,
        word: Kind::U64,
        version: 0.0,
        mesh,
        node_tags: vec![],
        node_numbers: (0, Rc::new(Numbers::Sequence(0))),
        element_tags: vec![],
        names: HashMap::new(),
        entities: HashMap::new(),
    };
    let mut known = [None, None];
    while let Some(line) = r.cursor.full_line() {
        // Text between sections is a comment.
        let Some(section) = line.strip_prefix(b"$").filter(|s| !s.starts_with(b"End")) else { continue };
        r.mesh.options.check()?;
        let begin = r.cursor.at;
        let result = match section {
            b"MeshFormat" => {
                let line = r.cursor.full_line().ok_or(DAMAGED)?;
                let mut w = scan::words(line);
                let version = w.next().and_then(scan::number).ok_or(DAMAGED)?;
                r.mesh.format = format!("Gmsh {version}");
                r.binary = w.next() == Some(b"1");
                r.word = if w.next() == Some(b"4") { Kind::U32 } else { Kind::U64 };
                r.version = version;
                if !(2.0..3.0).contains(&version) && version != 4.1 && version != 4.2 {
                    return Err(format!("Version {version} of the Gmsh format is not supported. Save the mesh as version 4.2, 4.1 or 2.2.").into());
                }
                if r.binary {
                    let one = r.cursor.take(4).ok_or(DAMAGED)?;
                    r.big = one == [0, 0, 0, 1];
                }
                Ok(())
            }
            b"NOD" | b"ELM" => return Err("Version 1 of the Gmsh format is not supported. Save the mesh as version 4.2, 4.1 or 2.2.".into()),
            _ if r.version == 0.0 => return Err(DAMAGED.into()),
            b"PhysicalNames" => r.physical_names(),
            b"Entities" => r.entities(false),
            b"PartitionedEntities" => {
                r.entities.clear();
                r.entities(true)
            }
            b"Nodes" if r.version < 3.0 => r.nodes_2(),
            b"Nodes" => r.nodes_4(),
            b"Elements" if r.version < 3.0 => r.elements_2(),
            b"Elements" => r.elements_4(),
            b"Polytopes" => r.polytopes(),
            b"NodeData" | b"ElementData" | b"ElementNodeData" => match r.data(section, &mut known) {
                Err(Error::Message(_)) => {
                    r.mesh.note("A part of the results is damaged, and is left out.");
                    r.cursor.at = begin;
                    Ok(())
                }
                other => other,
            },
            _ => Ok(()), // Periodic, Parametrizations, …
        };
        result?;
        let mut end = b"$End".to_vec();
        end.extend_from_slice(section);
        match scan::find(r.cursor.rest(), &end) {
            Some(i) => r.cursor.at += i + end.len(),
            None => {
                if r.mesh.elements.is_empty() {
                    return Err(DAMAGED.into());
                }
                r.mesh.note("The file is incomplete.");
                break;
            }
        }
    }
    if r.mesh.points.is_empty() {
        return Err("The file has no mesh.".into());
    }
    Ok(())
}
