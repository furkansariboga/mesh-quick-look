//! Test meshes, written by the tests themselves so that no third-party files
//! are needed.
#![allow(dead_code)]

use miniz_oxide::deflate::compress_to_vec_zlib;

/// A block of 3 x 2 x 2 hexahedra, 3 by 2 by 2 in size: 36 nodes, 12 elements,
/// 32 faces outside. The first node is at (10, 20, 30).
pub struct Block {
    pub points: Vec<[f64; 3]>,
    pub cells: Vec<[u32; 8]>,
}
pub const N: [usize; 3] = [4, 3, 3];
pub const QUADS_OUTSIDE: usize = 2 * (3 * 2 + 2 * 2 + 3 * 2);

pub fn block() -> Block {
    let mut points = vec![];
    for k in 0..N[2] {
        for j in 0..N[1] {
            for i in 0..N[0] {
                points.push([10.0 + i as f64, 20.0 + j as f64, 30.0 + k as f64]);
            }
        }
    }
    let at = |i: usize, j: usize, k: usize| (i + N[0] * (j + N[1] * k)) as u32;
    let mut cells = vec![];
    for k in 0..N[2] - 1 {
        for j in 0..N[1] - 1 {
            for i in 0..N[0] - 1 {
                let ring = |k| [at(i, j, k), at(i + 1, j, k), at(i + 1, j + 1, k), at(i, j + 1, k)];
                let (a, b) = (ring(k), ring(k + 1));
                cells.push([a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]]);
            }
        }
    }
    Block { points, cells }
}
impl Block {
    /// Point results: the x coordinate, and a vector of length 5 x.
    pub fn temperature(&self) -> Vec<f64> {
        self.points.iter().map(|p| p[0]).collect()
    }
    pub fn vectors(&self) -> Vec<f64> {
        self.points.iter().flat_map(|p| [3.0 * p[0], 0.0, -4.0 * p[0]]).collect()
    }
    /// Cell results: 0 to 11.
    pub fn numbers(&self) -> Vec<f64> {
        (0..self.cells.len()).map(|i| i as f64).collect()
    }
}

/// Collects numbers as text or as bytes.
pub struct Out {
    pub data: Vec<u8>,
    pub binary: bool,
    pub big: bool,
}
impl Out {
    pub fn new(binary: bool, big: bool) -> Self {
        Out { data: vec![], binary, big }
    }
    pub fn text(&mut self, s: &str) {
        self.data.extend(s.as_bytes());
    }
    fn raw(&mut self, mut bytes: Vec<u8>) {
        if self.big {
            bytes.reverse();
        }
        self.data.extend(bytes);
    }
    pub fn int(&mut self, v: i64) {
        if self.binary { self.raw((v as i32).to_le_bytes().to_vec()) } else { self.text(&format!("{v} ")) }
    }
    pub fn long(&mut self, v: i64) {
        if self.binary { self.raw(v.to_le_bytes().to_vec()) } else { self.text(&format!("{v} ")) }
    }
    pub fn double(&mut self, v: f64) {
        if self.binary { self.raw(v.to_le_bytes().to_vec()) } else { self.text(&format!("{v} ")) }
    }
    pub fn float(&mut self, v: f64) {
        if self.binary { self.raw((v as f32).to_le_bytes().to_vec()) } else { self.text(&format!("{v} ")) }
    }
    pub fn end(&mut self) {
        self.text("\n");
    }
}

fn vtk_head(binary: bool, version: &str, dataset: &str) -> Out {
    let mut o = Out::new(binary, true);
    o.text(&format!("# vtk DataFile Version {version}\nmade by a test\n{}\nDATASET {dataset}\n", if binary { "BINARY" } else { "ASCII" }));
    o
}
fn vtk_results(o: &mut Out, b: &Block) {
    o.text(&format!("CELL_DATA {}\nSCALARS number int 1\nLOOKUP_TABLE default\n", b.cells.len()));
    b.numbers().iter().for_each(|&v| o.int(v as i64));
    o.end();
    o.text(&format!("POINT_DATA {}\nSCALARS temperature%20(K) float\nLOOKUP_TABLE default\n", b.points.len()));
    b.temperature().iter().for_each(|&v| o.float(v));
    o.end();
    o.text("METADATA\nINFORMATION 0\n\nVECTORS displacement double\n");
    b.vectors().iter().for_each(|&v| o.double(v));
    o.end();
    o.text(&format!("FIELD FieldData 1\nsame 1 {} double\n", b.points.len()));
    b.temperature().iter().for_each(|&v| o.double(v));
    o.end();
}
pub fn vtk_unstructured(binary: bool, new: bool) -> Vec<u8> {
    let b = block();
    let mut o = vtk_head(binary, if new { "5.1" } else { "3.0" }, "UNSTRUCTURED_GRID");
    o.text("FIELD FieldData 1\nTimeValue 1 1 double\n");
    o.double(2.5);
    o.end();
    o.text(&format!("POINTS {} double\n", b.points.len()));
    b.points.iter().flatten().for_each(|&c| o.double(c));
    o.end();
    let n = b.cells.len();
    if new {
        o.text(&format!("CELLS {} {}\nOFFSETS vtktypeint64\n", n + 1, n * 8));
        (0..=n).for_each(|i| o.long(i as i64 * 8));
        o.text("\nCONNECTIVITY vtktypeint64\n");
        b.cells.iter().flatten().for_each(|&i| o.long(i.into()));
    } else {
        o.text(&format!("CELLS {n} {}\n", n * 9));
        for c in &b.cells {
            o.int(8);
            c.iter().for_each(|&i| o.int(i.into()));
        }
    }
    o.text(&format!("\nCELL_TYPES {n}\n"));
    (0..n).for_each(|_| o.int(12));
    o.end();
    vtk_results(&mut o, &b);
    o.data
}
/// `kind`: STRUCTURED_POINTS, STRUCTURED_GRID or RECTILINEAR_GRID.
pub fn vtk_structured(binary: bool, kind: &str) -> Vec<u8> {
    let b = block();
    let mut o = vtk_head(binary, "3.0", kind);
    o.text(&format!("DIMENSIONS {} {} {}\n", N[0], N[1], N[2]));
    match kind {
        "STRUCTURED_POINTS" => o.text("ORIGIN 10 20 30\nSPACING 1 1 1\n"),
        "STRUCTURED_GRID" => {
            o.text(&format!("POINTS {} float\n", b.points.len()));
            b.points.iter().flatten().for_each(|&c| o.float(c));
            o.end();
        }
        _ => {
            for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                o.text(&format!("{axis}_COORDINATES {} float\n", N[k]));
                (0..N[k]).for_each(|i| o.float((k + 1) as f64 * 10.0 + i as f64));
                o.end();
            }
        }
    }
    vtk_results(&mut o, &b);
    o.data
}

pub fn base64(data: &[u8]) -> String {
    const CODE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let v = c.iter().fold(0u32, |v, &b| v << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            s.push(if i <= c.len() { CODE[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}
/// An LZ4 block of literals only.
pub fn lz4(data: &[u8]) -> Vec<u8> {
    let mut out = vec![if data.len() < 15 { (data.len() as u8) << 4 } else { 0xF0 }];
    if data.len() >= 15 {
        let mut n = data.len() - 15;
        while n >= 255 {
            out.push(255);
            n -= 255;
        }
        out.push(n as u8);
    }
    out.extend(data);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Store {
    Ascii,
    Base64,
    AppendedRaw,
    AppendedBase64,
}
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub store: Store,
    /// "", "ZLib" or "LZ4"
    pub compressor: &'static str,
    pub big: bool,
    pub wide: bool,
}
pub const ASCII: Style = Style { store: Store::Ascii, compressor: "", big: false, wide: false };
pub const RAW: Style = Style { store: Store::AppendedRaw, compressor: "", big: false, wide: true };
pub const PACKED: Style = Style { store: Store::Base64, compressor: "ZLib", big: false, wide: false };

/// Writes VTK XML files.
pub struct Xml {
    style: Style,
    kind: &'static str,
    body: String,
    appended: Vec<u8>,
}
impl Xml {
    pub fn new(style: Style, kind: &'static str) -> Self {
        Xml { style, kind, body: String::new(), appended: vec![] }
    }
    pub fn text(&mut self, s: &str) -> &mut Self {
        self.body += s;
        self
    }
    /// `kind`: Float64, Float32, Int64 or UInt8.
    pub fn array(&mut self, name: &str, kind: &str, components: usize, values: &[f64]) -> &mut Self {
        let s = self.style;
        let head = format!("<DataArray type=\"{kind}\" Name=\"{name}\" NumberOfComponents=\"{components}\"");
        if s.store == Store::Ascii {
            let text: Vec<String> = values.iter().map(|v| v.to_string()).collect();
            self.body += &format!("{head} format=\"ascii\">\n{}\n</DataArray>\n", text.join(" "));
            return self;
        }
        let mut o = Out::new(true, s.big);
        for &v in values {
            match kind {
                "Float64" => o.double(v),
                "Float32" => o.float(v),
                "Int64" => o.long(v as i64),
                _ => o.data.push(v as u8),
            }
        }
        let number = |o: &mut Out, v: usize| if s.wide { o.long(v as i64) } else { o.int(v as i64) };
        let mut first = Out::new(true, s.big);
        let mut second = vec![];
        if s.compressor.is_empty() {
            number(&mut first, o.data.len());
            first.data.extend(&o.data);
        } else {
            let size = 100; // small, to have several blocks
            let blocks: Vec<&[u8]> = o.data.chunks(size).collect();
            let rest = o.data.len() % size;
            [blocks.len(), size, rest].into_iter().for_each(|v| number(&mut first, v));
            for b in blocks {
                let packed = if s.compressor == "LZ4" { lz4(b) } else { compress_to_vec_zlib(b, 6) };
                number(&mut first, packed.len());
                second.extend(packed);
            }
        }
        let encode = |first: &[u8], second: &[u8]| base64(first) + &if second.is_empty() { String::new() } else { base64(second) };
        if s.store == Store::Base64 {
            self.body += &format!("{head} format=\"binary\">\n  {}\n</DataArray>\n", encode(&first.data, &second));
        } else {
            self.body += &format!("{head} format=\"appended\" offset=\"{}\"/>\n", self.appended.len());
            if s.store == Store::AppendedRaw {
                self.appended.extend(first.data);
                self.appended.extend(second);
            } else {
                self.appended.extend(encode(&first.data, &second).bytes());
            }
        }
        self
    }
    pub fn finish(&self) -> Vec<u8> {
        let s = self.style;
        let compressor = if s.compressor.is_empty() { String::new() } else { format!(" compressor=\"vtk{}DataCompressor\"", s.compressor) };
        let mut out = format!(
            "<?xml version=\"1.0\"?>\n<VTKFile type=\"{}\" version=\"1.0\" byte_order=\"{}\" header_type=\"{}\"{compressor}>\n{}",
            self.kind,
            if s.big { "BigEndian" } else { "LittleEndian" },
            if s.wide { "UInt64" } else { "UInt32" },
            self.body
        )
        .into_bytes();
        if !self.appended.is_empty() {
            let encoding = if s.store == Store::AppendedRaw { "raw" } else { "base64" };
            out.extend(format!("<AppendedData encoding=\"{encoding}\">\n  _").bytes());
            out.extend(&self.appended);
            out.extend(b"\n</AppendedData>\n");
        }
        out.extend(b"</VTKFile>\n");
        out
    }
}
fn xml_results(x: &mut Xml, b: &Block) {
    x.text("<PointData Vectors=\"displacement\">");
    x.array("temperature", "Float32", 1, &b.temperature()).array("displacement", "Float64", 3, &b.vectors());
    x.text("</PointData><CellData>").array("number", "Int64", 1, &b.numbers()).text("</CellData>");
}
fn flat(points: &[[f64; 3]]) -> Vec<f64> {
    points.iter().flatten().copied().collect()
}
fn piece(x: &mut Xml, b: &Block) {
    x.text(&format!("<Piece NumberOfPoints=\"{}\" NumberOfCells=\"{}\">", b.points.len(), b.cells.len()));
    xml_results(x, b);
    x.text("<Points>").array("Points", "Float64", 3, &flat(&b.points)).text("</Points><Cells>");
    let nodes: Vec<f64> = b.cells.iter().flatten().map(|&i| i.into()).collect();
    let ends: Vec<f64> = (1..=b.cells.len()).map(|i| i as f64 * 8.0).collect();
    x.array("connectivity", "Int64", 1, &nodes).array("offsets", "Int64", 1, &ends).array("types", "UInt8", 1, &vec![12.0; b.cells.len()]);
    x.text("</Cells></Piece>");
}
pub fn vtu(style: Style) -> Vec<u8> {
    let mut x = Xml::new(style, "UnstructuredGrid");
    x.text("<UnstructuredGrid><FieldData>").array("TimeValue", "Float64", 1, &[2.5]).text("</FieldData>");
    piece(&mut x, &block());
    x.text("</UnstructuredGrid>").finish()
}
/// The second piece is moved by 100.
pub fn vtu_pieces(style: Style) -> Vec<u8> {
    let mut b = block();
    let mut x = Xml::new(style, "UnstructuredGrid");
    x.text("<UnstructuredGrid>");
    piece(&mut x, &b);
    b.points.iter_mut().for_each(|p| p[0] += 100.0);
    piece(&mut x, &b);
    x.text("</UnstructuredGrid>").finish()
}
/// `kind`: ImageData, StructuredGrid or RectilinearGrid.
pub fn xml_structured(style: Style, kind: &'static str) -> Vec<u8> {
    let b = block();
    let mut x = Xml::new(style, kind);
    let e = "0 3 0 2 5 7";
    let image = if kind == "ImageData" { " Origin=\"10 20 25\" Spacing=\"1 1 1\"" } else { "" };
    x.text(&format!("<{kind} WholeExtent=\"{e}\"{image}><Piece Extent=\"{e}\">"));
    xml_results(&mut x, &b);
    if kind == "StructuredGrid" {
        x.text("<Points>").array("Points", "Float32", 3, &flat(&b.points)).text("</Points>");
    } else if kind == "RectilinearGrid" {
        x.text("<Coordinates>");
        for k in 0..3 {
            let axis: Vec<f64> = (0..N[k]).map(|i| (k + 1) as f64 * 10.0 + i as f64).collect();
            x.array(["x", "y", "z"][k], "Float32", 1, &axis);
        }
        x.text("</Coordinates>");
    }
    x.text(&format!("</Piece></{kind}>")).finish()
}

/// Node and element numbers have gaps.
fn node_tag(i: usize) -> i64 {
    i as i64 * 2 + 5
}
fn element_tag(i: usize) -> i64 {
    i as i64 + 100
}
fn gmsh_results(o: &mut Out, b: &Block, blocks: bool) {
    // Version 4.2 has all tags of a block first, and then the values.
    let mut add = |section: &str, name: &str, time: f64, step: i64, kind: Option<i64>, tags: &[i64], values: &[f64]| {
        o.text(&format!("${section}\n1\n\"{name}\"\n1\n{time}\n3\n{step}\n1\n{}\n", tags.len()));
        let row = values.len() / tags.len();
        if blocks {
            [1, tags.len() as i64, 1, 1000].into_iter().for_each(|n| o.long(n));
            if let Some(kind) = kind {
                o.int(kind);
                o.int(row as i64);
            }
            o.long(tags.len() as i64);
            tags.iter().for_each(|&t| o.long(t));
            values.iter().for_each(|&v| o.double(v));
        } else {
            for (t, v) in tags.iter().zip(values.chunks(row)) {
                o.int(*t);
                if kind.is_some() {
                    o.int(row as i64);
                }
                v.iter().for_each(|&v| o.double(v));
            }
        }
        o.text(&format!("\n$End{section}\n"));
    };
    let nodes: Vec<i64> = (0..b.points.len()).map(node_tag).collect();
    let elements: Vec<i64> = (0..b.cells.len()).map(element_tag).collect();
    let later: Vec<f64> = b.temperature().iter().map(|v| v * 2.0).collect();
    add("NodeData", "temperature", 0.5, 1, None, &nodes, &later);
    add("NodeData", "temperature", 0.0, 0, None, &nodes, &b.temperature());
    add("ElementData", "number", 0.0, 0, None, &elements, &b.numbers());
    let corners: Vec<f64> = b.cells.iter().flatten().map(|&n| b.points[n as usize][0]).collect();
    add("ElementNodeData", "corners", 0.0, 0, Some(5), &elements, &corners);
}
/// The block, with a quadrilateral that is called "inlet" on one side, and a line on that.
pub fn gmsh(version: &str, binary: bool, big: bool) -> Vec<u8> {
    let b = block();
    let mut o = Out::new(binary, big);
    o.text(&format!("$MeshFormat\n{version} {} 8\n", u8::from(binary)));
    if binary {
        o.int(1);
        o.end();
    }
    o.text("$EndMeshFormat\n$PhysicalNames\n2\n2 7 \"inlet\"\n3 9 \"steel body\"\n$EndPhysicalNames\n");
    let quad = [0u32, 4, 16, 12];
    let new = version.starts_with('4');
    if new {
        o.text("$Entities\n");
        [0, 1, 1, 1].into_iter().for_each(|n| o.long(n));
        for (tag, group) in [(3, 0), (4, 7), (5, 9)] {
            o.int(tag);
            (0..6).for_each(|_| o.double(0.0));
            o.long(i64::from(group != 0));
            if group != 0 {
                o.int(group);
            }
            o.long(1);
            o.int(1);
            if version == "4.2" {
                o.long(1);
                o.int(0);
                o.int(1);
            }
        }
        o.text("\n$EndEntities\n$Nodes\n");
        [1, b.points.len() as i64, 5, node_tag(b.points.len())].into_iter().for_each(|n| o.long(n));
        [3, 5, 0].into_iter().for_each(|n| o.int(n));
        o.long(b.points.len() as i64);
        (0..b.points.len()).for_each(|i| o.long(node_tag(i)));
        b.points.iter().flatten().for_each(|&c| o.double(c));
        o.text("\n$EndNodes\n$Elements\n");
        [3, b.cells.len() as i64 + 2, 1, 200].into_iter().for_each(|n| o.long(n));
        [3, 5, 5].into_iter().for_each(|n| o.int(n));
        o.long(b.cells.len() as i64);
        for (i, c) in b.cells.iter().enumerate() {
            o.long(element_tag(i));
            c.iter().for_each(|&n| o.long(node_tag(n as usize)));
        }
        [2, 4, 3].into_iter().for_each(|n| o.int(n));
        o.long(1);
        o.long(1);
        quad.iter().for_each(|&n| o.long(node_tag(n as usize)));
        [1, 3, 1].into_iter().for_each(|n| o.int(n));
        o.long(1);
        o.long(2);
        quad[..2].iter().for_each(|&n| o.long(node_tag(n as usize)));
    } else {
        o.text(&format!("$Nodes\n{}\n", b.points.len()));
        for (i, p) in b.points.iter().enumerate() {
            o.int(node_tag(i));
            p.iter().for_each(|&c| o.double(c));
        }
        o.text(&format!("\n$EndNodes\n$Elements\n{}\n", b.cells.len() + 2));
        let mut add = |kind: i64, tags: [i64; 2], tag: i64, nodes: &[u32]| {
            let head = if binary { [kind, 1, 2, tag] } else { [tag, kind, 2, 0] };
            head[..if binary { 4 } else { 3 }].iter().for_each(|&n| o.int(n));
            tags.iter().for_each(|&n| o.int(n));
            nodes.iter().for_each(|&n| o.int(node_tag(n as usize)));
        };
        b.cells.iter().enumerate().for_each(|(i, c)| add(5, [9, 5], element_tag(i), c));
        add(3, [7, 4], 1, &quad);
        add(1, [0, 3], 2, &quad[..2]);
    }
    o.text("\n$EndElements\n");
    gmsh_results(&mut o, &b, version == "4.2");
    o.data
}

fn abaqus_mesh() -> String {
    let b = block();
    let mut s = String::from("*Node\n");
    b.points.iter().enumerate().for_each(|(i, p)| s += &format!("{:>7}, {}, {}, {}\n", i + 1, p[0], p[1], p[2]));
    s += "*Element, type=C3D8R, elset=Body\n";
    for (i, c) in b.cells.iter().enumerate() {
        let nodes: Vec<String> = c.iter().map(|n| (n + 1).to_string()).collect();
        s += &format!("{}, {},\n {}\n", i + 1, nodes[..5].join(", "), nodes[5..].join(", "));
    }
    s
}
pub fn abaqus() -> String {
    format!("** a comment\n*Heading\n a title, with * and ,\n{}*Solid Section, elset=Body, material=Steel\n,\n*Material, name=Steel\n", abaqus_mesh())
}
/// Two instances. The second one is moved by 100 and turned by 90 degrees about Z.
pub fn abaqus_assembly() -> String {
    let sets = "*Elset, elset=\"Left Half\", generate\n1, 6, 1\n*ELSET, ELSET=Right\n7, 8, 9,\n10, 11, 12\n\
                *Solid Section, elset=\"Left Half\", material=Steel\n*Solid Section, elset=right,\n material=Copper\n";
    format!(
        "*Heading\n*Part, name=Block\n{}{sets}*End Part\n*Assembly, name=A\n*Instance, name=one, part=Block\n*End Instance\n\
         *Instance, name=two, part=BLOCK\n100., 0., 0.\n0., 0., 0., 0., 0., 1., 90.\n*End Instance\n\
         *Elset, elset=other, instance=one\n1, 2\n*End Assembly\n*Step\n*Node\n999, 1e9, 0, 0\n",
        abaqus_mesh()
    )
}
