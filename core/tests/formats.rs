//! Each format, with meshes whose surface and results are known.
mod fixtures;

use fixtures::{Store, Style, Xml, ASCII, PACKED, QUADS_OUTSIDE, RAW};
use mesh_core::{load, load_bytes, raster, LoadOptions, Location, Model, MESH_ONLY};
use std::path::Path;

#[track_caller]
fn read(name: &str, data: impl AsRef<[u8]>) -> Model {
    load_bytes(data.as_ref().to_vec(), Path::new(name), &LoadOptions::default()).unwrap_or_else(|e| panic!("{name}: {e}"))
}
#[track_caller]
fn message(name: &str, data: impl AsRef<[u8]>) -> String {
    load_bytes(data.as_ref().to_vec(), Path::new(name), &LoadOptions::default()).unwrap_err().to_string()
}
#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-5 * b.abs().max(1.0), "{a} is not {b}");
}
fn corner(m: &Model, i: u32) -> [f64; 3] {
    m.positions[i as usize].map(f64::from)
}
/// Positive when all faces look outward and nothing is missing.
fn volume(m: &Model) -> f64 {
    let of = |t: &[u32]| {
        let [a, b, c] = [corner(m, t[0]), corner(m, t[1]), corner(m, t[2])];
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    m.triangles.chunks_exact(3).map(of).sum::<f64>() / 6.0
}
fn entry(m: &Model, label: &str) -> usize {
    let labels: Vec<&str> = m.entries.iter().map(|e| &e.label[..]).collect();
    m.entries.iter().position(|e| e.label == label).unwrap_or_else(|| panic!("{label} is not in {labels:?}"))
}
#[track_caller]
fn range(m: &Model, label: &str, step: usize, lo: f64, hi: f64) {
    let r = m.range(entry(m, label), step).unwrap();
    near(r[0].into(), lo);
    near(r[1].into(), hi);
}

/// The block of the fixtures, however it was stored.
#[track_caller]
fn check_block(m: &Model) {
    assert_eq!((m.size, m.center), ([3.0, 2.0, 2.0], [11.5, 21.0, 31.0]));
    assert_eq!((m.point_count, m.triangle_count()), (36, QUADS_OUTSIDE * 2));
    near(volume(m), 12.0);
    // 32 quadrilaterals with 4 edges, each of which two of them share.
    let is_grid = m.edges.len() / 2 > QUADS_OUTSIDE * 2;
    if !is_grid {
        assert_eq!(m.edges.len() / 2, QUADS_OUTSIDE * 2);
        assert_eq!(m.features.len() / 2, 4 * (3 + 2 + 2));
    }
    assert!(m.normals.iter().all(|n| n.iter().filter(|c| c.abs() == 1.0).count() == 1), "a box has flat sides");
}
#[track_caller]
fn check_results(m: &Model, temperature: &str) {
    assert_eq!(m.cell_count, 12);
    range(m, temperature, 0, 10.0, 13.0);
    range(m, "displacement, magnitude", 0, 50.0, 65.0);
    range(m, "displacement, X", 0, 30.0, 39.0);
    range(m, "displacement, Z", 0, -52.0, -40.0);
    range(m, "number", 0, 0.0, 11.0);
    // The colors follow the results: blue on the left, red on the right.
    let c = m.coordinates(entry(m, temperature), 0);
    assert_eq!(c.len(), m.positions.len());
    for (p, c) in m.positions.iter().zip(&c) {
        assert!((c[0] - (0.5 + 255.0 * (p[0] + 1.5) / 3.0) / 256.0).abs() < 1e-4 && c[1] == 0.125);
    }
    // One color for each face, and the right one: cell 0 is at the lowest corner, 11 at the highest.
    let c = m.coordinates(entry(m, "number"), 0);
    for (f, face) in m.faces.iter().enumerate() {
        let end = m.faces.get(f + 1).map_or(c.len(), |n| n.first_vertex as usize);
        let own = face.first_vertex as usize..end;
        assert!(c[own.clone()].iter().all(|x| x == &c[own.start]));
        let middle = [0, 1, 2].map(|k| m.positions[own.clone()].iter().map(|p| p[k]).sum::<f32>() / own.len() as f32 + [1.5, 1.0, 1.0][k]);
        let cell = [0, 1, 2].map(|k| (middle[k] - 0.01).floor().max(0.0));
        let expected = cell[0] + 3.0 * (cell[1] + 2.0 * cell[2]);
        assert!((c[own.start][0] * 256.0 - 0.5 - expected / 11.0 * 255.0).abs() < 0.01, "{middle:?} {expected}");
    }
}

#[test]
fn vtk_legacy() {
    for binary in [false, true] {
        for new in [false, true] {
            let m = read("a.vtk", fixtures::vtk_unstructured(binary, new));
            check_block(&m);
            check_results(&m, "temperature (K)");
            assert_eq!(m.entries[m.default_entry].label, "number");
            assert_eq!(m.fields[0].steps[0].time, Some(2.5));
            assert_eq!(m.format, if new { "VTK 5.1" } else { "VTK 3.0" });
        }
        for kind in ["STRUCTURED_POINTS", "STRUCTURED_GRID", "RECTILINEAR_GRID"] {
            let m = read("a.vtk", fixtures::vtk_structured(binary, kind));
            check_block(&m);
            check_results(&m, "temperature (K)");
        }
    }
}

#[test]
fn vtk_polydata() {
    let m = read(
        "a.vtk",
        "# vtk DataFile Version 3.0\nshapes\nASCII\nDATASET POLYDATA\nPOINTS 8 float\n0 0 0 1 0 0 1 1 0 0 1 0 2 0 0 2 1 0 3 0 0 3 1 0\n\
         POLYGONS 1 5\n4 0 1 2 3\nTRIANGLE_STRIPS 1 7\n6 1 2 4 5 6 7\nLINES 1 4\n3 0 2 7\nVERTICES 1 2\n1 3\n\
         CELL_DATA 4\nSCALARS part int\nLOOKUP_TABLE default\n1 2 3 4\n",
    );
    assert_eq!((m.triangle_count(), m.lines.len(), m.points.len(), m.cell_count), (6, 4, 1, 4));
    // Vertices are counted first, then lines, polygons and strips.
    let c = m.coordinates(entry(&m, "part"), 0);
    let u = |v: u32| (f64::from(c[v as usize][0]) * 256.0 - 0.5) / 85.0 + 1.0;
    near(u(m.points[0]), 1.0);
    near(u(m.lines[0]), 2.0);
    near(u(m.triangles[0]), 3.0);
    near(u(*m.triangles.last().unwrap()), 4.0);
}

#[test]
fn vtk_xml() {
    for store in [Store::Ascii, Store::Base64, Store::AppendedRaw, Store::AppendedBase64] {
        for compressor in ["", "ZLib", "LZ4"] {
            for (big, wide) in [(false, false), (false, true), (true, false), (true, true)] {
                let style = Style { store, compressor, big, wide };
                println!("{style:?}");
                let m = read("a.vtu", fixtures::vtu(style));
                check_block(&m);
                check_results(&m, "temperature");
                assert_eq!(m.fields[0].steps[0].time, Some(2.5));
                for kind in ["ImageData", "StructuredGrid", "RectilinearGrid"] {
                    let m = read("a.vti", fixtures::xml_structured(style, kind));
                    check_block(&m);
                    check_results(&m, "temperature");
                }
            }
        }
    }
}

#[test]
fn vtk_xml_pieces_and_time_steps() {
    let m = read("a.vtu", fixtures::vtu_pieces(RAW));
    assert_eq!((m.point_count, m.cell_count, m.triangle_count()), (72, 24, 128));
    range(&m, "temperature", 0, 10.0, 113.0);
    assert_eq!(m.fields[0].steps[0].values.len(), 72);

    let mut x = Xml::new(PACKED, "PolyData");
    x.text("<PolyData TimeValues=\"0.25 0.5\"><Piece NumberOfPoints=\"3\" NumberOfPolys=\"1\"><PointData>");
    x.text("<DataArray type=\"Float32\" Name=\"p\" TimeStep=\"0\" format=\"ascii\">1 2 3</DataArray>");
    x.text("<DataArray type=\"Float32\" Name=\"p\" TimeStep=\"1\" format=\"ascii\">4 5 nan</DataArray></PointData>");
    x.text("<Points>").array("Points", "Float32", 3, &[0., 0., 0., 1., 0., 0., 0., 1., 0.]).text("</Points><Polys>");
    x.array("connectivity", "Int64", 1, &[0., 1., 2.]).array("offsets", "Int64", 1, &[3.]);
    let m = read("a.vtp", x.text("</Polys></Piece></PolyData>").finish());
    assert_eq!(m.fields[0].steps.iter().map(|s| s.time).collect::<Vec<_>>(), [Some(0.25), Some(0.5)]);
    range(&m, "p", 0, 1.0, 3.0);
    range(&m, "p", 1, 4.0, 5.0);
    // A corner without a value makes the face gray.
    assert!(m.coordinates(1, 1).iter().all(|c| c[1] == 0.375));
}

#[test]
fn vtk_xml_polyhedra() {
    // A cube as a polyhedron, in the old and in the new way, next to a hexahedron.
    let points: Vec<f64> = (0..12).flat_map(|i| [f64::from(i % 3), f64::from(i / 3 % 2), f64::from(i / 6)]).collect();
    let cube = [[0, 6, 9, 3], [1, 4, 10, 7], [0, 1, 7, 6], [3, 9, 10, 4], [0, 3, 4, 1], [6, 7, 10, 9]];
    let old: Vec<f64> = std::iter::once(6.0).chain(cube.iter().flat_map(|f| [4, f[0], f[1], f[2], f[3]].map(f64::from))).collect();
    for new in [false, true] {
        let mut x = Xml::new(ASCII, "UnstructuredGrid");
        x.text("<UnstructuredGrid><Piece NumberOfPoints=\"12\" NumberOfCells=\"2\"><Points>").array("Points", "Float32", 3, &points);
        x.text("</Points><Cells>");
        x.array("connectivity", "Int64", 1, &[0., 1., 3., 4., 6., 7., 9., 10., 1., 2., 5., 4., 7., 8., 11., 10.]);
        x.array("offsets", "Int64", 1, &[8., 16.]).array("types", "UInt8", 1, &[42., 12.]);
        if new {
            let nodes: Vec<f64> = cube.iter().flatten().map(|&i| f64::from(i)).collect();
            x.array("face_connectivity", "Int64", 1, &nodes).array("face_offsets", "Int64", 1, &[4., 8., 12., 16., 20., 24.]);
            x.array("polyhedron_to_faces", "Int64", 1, &[0., 1., 2., 3., 4., 5.]).array("polyhedron_offsets", "Int64", 1, &[6., 6.]);
        } else {
            x.array("faces", "Int64", 1, &old).array("faceoffsets", "Int64", 1, &[old.len() as f64, -1.0]);
        }
        let m = read("a.vtu", x.text("</Cells></Piece></UnstructuredGrid>").finish());
        assert_eq!(m.triangle_count(), 20, "the face between them is inside");
        near(volume(&m), 2.0);
    }
}

#[test]
fn gmsh() {
    for version in ["2.2", "4.1", "4.2"] {
        for (binary, big) in [(false, false), (true, false), (true, true)] {
            println!("{version} {binary} {big}");
            let m = read("a.msh", fixtures::gmsh(version, binary, big));
            check_block_with_gmsh_groups(&m);
            assert_eq!(m.format, format!("Gmsh {version}"));
            assert!(m.notes.is_empty(), "{:?}", m.notes);
            let f = &m.fields[0];
            assert_eq!((&f.name[..], f.location, f.steps.len()), ("temperature", Location::Point, 2));
            assert_eq!(f.steps.iter().map(|s| s.time).collect::<Vec<_>>(), [Some(0.0), Some(0.5)]);
            range(&m, "temperature", 0, 10.0, 13.0);
            range(&m, "temperature", 1, 20.0, 26.0);
            range(&m, "number", 0, 0.0, 11.0);
            range(&m, "corners", 0, 10.0, 13.0);
            assert_eq!(m.last_step(m.default_entry), 1);
        }
    }
}
#[track_caller]
fn check_block_with_gmsh_groups(m: &Model) {
    assert_eq!(m.size, [3.0, 2.0, 2.0]);
    assert_eq!((m.point_count, m.cell_count), (36, 14));
    // The quadrilateral lies on a face of a hexahedron: it isn't drawn twice, and gives it its name.
    assert_eq!((m.triangle_count(), m.lines.len()), (QUADS_OUTSIDE * 2, 0));
    near(volume(m), 12.0);
    assert_eq!(m.visible_groups().iter().map(|g| &m.group_names[g.0][..]).collect::<Vec<_>>(), ["steel body", "inlet"]);
    let c = m.coordinates(MESH_ONLY, 0);
    let first = c[0];
    assert!(c.iter().any(|x| *x != first) && c.iter().all(|x| x[1] == 0.625));
}

#[test]
fn gmsh_polytopes() {
    let mesh = "$MeshFormat\n4.2 0 8\n$EndMeshFormat\n$Nodes\n1 6 1 6\n2 1 0 6\n1 2 3 4 5 6\n0 0 0 1 0 0 1 1 0 0 1 0 2 0 0 2 1 0\n$EndNodes\n";
    let polygons = "$Polytopes\n1 2 1 2\n2 1 34 2\n0 7 14\n1 4 1 2 3 4 0\n2 4 2 5 6 3 1 2 5 6\n$EndPolytopes\n";
    let m = read("a.msh", format!("{mesh}{polygons}"));
    assert_eq!((m.triangle_count(), m.cell_count, m.edges.len() / 2), (4, 2, 7));
    let solid = "$Polytopes\n1 1 1 1\n3 1 35 1\n0 19\n1 4 3 1 3 2 3 1 2 4 3 2 3 4 3 3 1 4 0\n$EndPolytopes\n";
    let m = read("a.msh", format!("{}{solid}", mesh.replace("0 1 0 2 0 0", "0 0 1 2 0 0")));
    near(volume(&m), 1.0 / 6.0);
}

#[test]
fn abaqus() {
    let m = read("a.inp", fixtures::abaqus());
    check_block(&m);
    assert_eq!((m.cell_count, &m.group_names[..]), (12, &["Body (Steel)".to_string()][..]));
    assert_eq!(m.entries.len(), 1);
    assert!(m.notes.is_empty());

    let m = read("a.inp", fixtures::abaqus_assembly());
    assert_eq!((m.point_count, m.cell_count, m.triangle_count()), (72, 24, 128));
    near(volume(&m), 24.0);
    let names = ["one: Left Half (Steel)", "one: right (Copper)", "two: Left Half (Steel)", "two: right (Copper)"];
    assert_eq!(m.group_names, names);
    // The second one is at (100 + 10…13, 20…22), turned to (-20…-22, 110…113).
    assert_eq!(m.center, [-4.5, 66.5, 31.0]);
    assert_eq!(m.size, [35.0, 93.0, 2.0]);
}

#[test]
fn abaqus_generated_mesh() {
    let m = read(
        "a.inp",
        "*NODE\n1, 0., 0.\n5, 4., 0.\n21, 0., 2.\n25, 4., 2.\n*NGEN, NSET=LOW\n1, 5\n*NGEN, NSET=HIGH\n21, 25, 1\n\
         *NFILL\nLOW, HIGH, 2, 10\n*ELEMENT, TYPE=CPS4, ELSET=PLATE\n1, 1, 2, 12, 11\n*ELGEN, ELSET=PLATE\n1, 4, 1, 1, 2, 10, 10\n",
    );
    assert_eq!((m.point_count, m.cell_count, m.triangle_count()), (15, 8, 16));
    assert_eq!((m.size, m.features.len() / 2), ([4.0, 2.0, 0.0], 12));
    let m = read("a.inp", "*NODE, SYSTEM=C\n1, 1., 0., 0.\n2, 1., 90., 0.\n3, 1., 180., 0.\n*ELEMENT, TYPE=S3\n1, 1, 2, 3\n");
    near(m.size[0], 2.0);
    near(m.size[1], 1.0);
    let m = read("a.inp", "*SYSTEM\n5., 0., 0., 5., 1., 0.\n4., 0., 0.\n*NODE\n1, 0., 0.\n2, 2., 0.\n3, 0., 1.\n*ELEMENT, TYPE=S3\n1, 1, 2, 3\n");
    assert_eq!((m.size, m.center), ([1.0, 2.0, 0.0], [4.5, 1.0, 0.0]));
}

#[test]
fn abaqus_includes() {
    let folder = std::env::temp_dir().join(format!("mesh-core-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(folder.join("nodes.txt"), "1, 0, 0, 0\n2, 1, 0, 0\n3, 0, 1, 0\n").unwrap();
    std::fs::write(folder.join("sub/elements.inp"), "*Element, type=S3\n1, 1, 2, 3\n*Include, input=main.inp\n").unwrap();
    std::fs::write(folder.parent().unwrap().join("mesh-core-outside.inp"), "*Element, type=S3\n2, 1, 2, 3\n").unwrap();
    let main = "*Heading\n*Node, input=nodes.txt\n*Include, input=sub\\elements.inp\n*Include, input=../mesh-core-outside.inp\n*Include, input=/etc/passwd\n";
    std::fs::write(folder.join("main.inp"), main).unwrap();
    let m = load(&folder.join("main.inp"), &LoadOptions::default());
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::remove_file(folder.parent().unwrap().join("mesh-core-outside.inp")).unwrap();
    let m = m.unwrap();
    // The file includes itself, which is ignored.
    assert_eq!((m.triangle_count(), m.cell_count), (1, 1));
    assert!(m.notes[0].contains("main.inp, ../mesh-core-outside.inp, /etc/passwd"), "{:?}", m.notes);
    let e = message("a.inp", "*Heading\n*Include, input=mesh.inp\n");
    assert!(e.contains("mesh.inp"), "{e}");
}

type Shape = (&'static str, i64, i64, Vec<[f64; 3]>, f64);
/// One element of each kind, with nodes in VTK's order.
fn shapes() -> Vec<Shape> {
    let tet = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let hex = vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
    let wedge = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [0., 1., 1.]];
    let pyramid = vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.]];
    // Adds the nodes between two corners.
    let with = |corners: &Vec<[f64; 3]>, pairs: &[(usize, usize)]| {
        let middle = |&(a, b): &(usize, usize)| [0, 1, 2].map(|k| (corners[a][k] + corners[b][k]) / 2.0);
        corners.iter().copied().chain(pairs.iter().map(middle)).collect::<Vec<_>>()
    };
    let tet10 = with(&tet, &[(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)]);
    let tet10_gmsh = with(&tet, &[(0, 1), (1, 2), (2, 0), (3, 0), (3, 2), (3, 1)]);
    let hex20 = with(&hex, &[(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)]);
    let hex20_gmsh = with(&hex, &[(0, 1), (0, 3), (0, 4), (1, 2), (1, 5), (2, 3), (2, 6), (3, 7), (4, 5), (4, 7), (5, 6), (6, 7)]);
    let wedge15 = with(&wedge, &[(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3), (0, 3), (1, 4), (2, 5)]);
    let wedge15_gmsh = with(&wedge, &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 4), (2, 5), (3, 4), (3, 5), (4, 5)]);
    let pyramid13 = with(&pyramid, &[(0, 1), (1, 2), (2, 3), (3, 0), (0, 4), (1, 4), (2, 4), (3, 4)]);
    let pyramid13_gmsh = with(&pyramid, &[(0, 1), (0, 3), (0, 4), (1, 2), (1, 4), (2, 3), (2, 4), (3, 4)]);
    let voxel = [0, 1, 3, 2, 4, 5, 7, 6].map(|i| hex[i]).to_vec();
    let round = |n: usize| {
        let ring = |z: f64| (0..n).map(move |i| (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos()).map(move |(s, c)| [c, s, z]);
        ring(0.0).chain(ring(1.0)).collect::<Vec<_>>()
    };
    let area = |n: f64| n / 2.0 * (std::f64::consts::TAU / n).sin();
    vec![
        ("C3D4", 10, 4, tet, 1.0 / 6.0),
        ("C3D8", 12, 5, hex, 1.0),
        ("C3D6", 13, 6, wedge, 0.5),
        ("C3D5", 14, 7, pyramid, 1.0 / 3.0),
        ("C3D10", 24, 0, tet10, 1.0 / 6.0),
        ("C3D20", 25, 0, hex20, 1.0),
        ("C3D15", 26, 0, wedge15, 0.5),
        ("", 27, 0, pyramid13, 1.0 / 3.0),
        ("", 0, 11, tet10_gmsh, 1.0 / 6.0),
        ("", 0, 17, hex20_gmsh, 1.0),
        ("", 0, 18, wedge15_gmsh, 0.5),
        ("", 0, 19, pyramid13_gmsh, 1.0 / 3.0),
        ("", 11, 0, voxel, 1.0),
        ("", 15, 0, round(5), area(5.0)),
        ("", 16, 0, round(6), area(6.0)),
    ]
}

#[test]
fn every_shape_is_closed() {
    for (abaqus, vtk, gmsh, points, size) in shapes() {
        let n = points.len();
        let place = |p: &[f64; 3]| format!("{} {} {}", p[0], p[1], p[2]);
        let list = |first: usize, sep: &str| (first..first + n).map(|i| i.to_string()).collect::<Vec<_>>().join(sep);
        let coordinates = points.iter().map(place).collect::<Vec<_>>().join("\n");
        let mut models = vec![];
        if vtk > 0 {
            let head = "# vtk DataFile Version 2.0\n\nASCII\nDATASET UNSTRUCTURED_GRID\n";
            let text = format!("{head}POINTS {n} double\n{coordinates}\nCELLS 1 {}\n{n} {}\nCELL_TYPES 1\n{vtk}\n", n + 1, list(0, " "));
            models.push(read("a.vtk", text));
        }
        if gmsh > 0 {
            let nodes: String = points.iter().enumerate().map(|(i, p)| format!("{} {}\n", i + 1, place(p))).collect();
            let text = format!(
                "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n{n}\n{nodes}$EndNodes\n$Elements\n1\n1 {gmsh} 2 0 1 {}\n$EndElements\n",
                list(1, " ")
            );
            models.push(read("a.msh", text));
        }
        if !abaqus.is_empty() {
            let nodes: String = points.iter().enumerate().map(|(i, p)| format!("{}, {}\n", i + 1, place(p).replace(' ', ", "))).collect();
            models.push(read("a.inp", format!("*NODE\n{nodes}*ELEMENT, TYPE={abaqus}\n1, {}\n", list(1, ", "))));
        }
        for m in models {
            println!("{} {abaqus} {vtk} {gmsh}", m.format);
            near(volume(&m), size);
            // No edge is open, and with middle nodes each edge has two parts.
            assert!(m.notes.is_empty(), "{:?}", m.notes);
            let nodes: std::collections::HashSet<u32> = m.nodes.iter().copied().collect();
            assert_eq!(nodes.len(), n);
            // Euler: nodes - edges + faces = 2.
            assert_eq!(n + m.faces.len(), m.edges.len() / 2 + 2);
        }
    }
}

#[test]
fn flat_shapes() {
    let square = "0 0 0 1 0 0 1 1 0 0 1 0 0.5 0 0 1 0.5 0 0.5 1 0 0 0.5 0 0.5 0.5 0";
    let area = |m: &Model| {
        let of = |t: &[u32]| {
            let [a, b, c] = [corner(m, t[0]), corner(m, t[1]), corner(m, t[2])];
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        };
        m.triangles.chunks_exact(3).map(of).sum::<f64>()
    };
    let cases = [
        (5, "0 1 2", 0.5),
        (7, "0 1 2 3", 1.0),
        (8, "0 1 3 2", 1.0),
        (9, "0 1 2 3", 1.0),
        (22, "0 1 2 4 5 8", 0.5),
        (23, "0 1 2 3 4 5 6 7", 1.0),
        (28, "0 1 2 3 4 5 6 7 8", 1.0),
        (36, "0 1 2 3 4 5 6 7", 1.0),
        (70, "0 1 2 3 4 5 6 7 8", 1.0),
        // An L: not convex.
        (7, "0 1 5 8 6 3", 0.75),
        (9, "0 1 8 3", 0.5),
    ];
    for (kind, nodes, size) in cases {
        let n = nodes.split(' ').count();
        let text = format!(
            "# vtk DataFile Version 2.0\n\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 9 float\n{square}\nCELLS 1 {}\n{n} {nodes}\nCELL_TYPES 1\n{kind}\n",
            n + 1
        );
        println!("{kind}");
        near(area(&read("a.vtk", text)), size);
    }
}

#[test]
fn lines_and_points() {
    let m = read("a.inp", "*NODE\n1,0,0,0\n2,1,0,0\n3,2,1,0\n*ELEMENT,TYPE=B32\n1,1,2,3\n*ELEMENT,TYPE=MASS\n2,3\n");
    assert_eq!((m.lines.len(), m.points.len(), m.triangle_count()), (4, 1, 0));
    let cloud = read("a.vtk", "# vtk DataFile Version 2.0\n\nASCII\nDATASET POLYDATA\nPOINTS 3 float\n0 0 0 1 0 0 0 1 0\nPOINT_DATA 3\nSCALARS a float\nLOOKUP_TABLE default\n1 2 3\n");
    assert_eq!((cloud.points.len(), cloud.default_entry), (3, 1));
    for m in [m, cloud] {
        assert!(raster::render(&m, 64, 64).chunks(4).any(|p| p[3] > 0));
    }
}

#[test]
fn stress_has_von_mises() {
    let m = read(
        "a.vtk",
        "# vtk DataFile Version 3.0\n\nASCII\nDATASET POLYDATA\nPOINTS 3 float\n0 0 0 1 0 0 0 1 0\nPOLYGONS 1 4\n3 0 1 2\nPOINT_DATA 3\n\
         TENSORS Stress float\n100 0 0 0 0 0 0 0 0\n0 50 0 50 0 0 0 0 0\n-70 0 0 0 -70 0 0 0 -70\n",
    );
    let e = entry(&m, "Stress, von Mises");
    assert_eq!(m.default_entry, e);
    let values: Vec<f32> = (0..3).map(|i| m.fields[0].value(0, i, m.entries[e].part).unwrap()).collect();
    near(values[0].into(), 100.0);
    near(values[1].into(), 50.0 * 3f64.sqrt());
    near(values[2].into(), 0.0);
    range(&m, "Stress, XX", 0, -70.0, 100.0);
}

#[test]
fn files_of_other_programs_are_named() {
    assert!(message("a.msh", "(0 \"GAMBIT to Fluent File\")\n(2 3)\n").contains("Fluent"));
    assert!(message("a.msh", "3 1 3\n0 0 1\n").contains("not from Gmsh"));
    assert!(message("a.msh", "$NOD\n1\n1 0 0 0\n$ENDNOD\n").contains("4.1"));
    assert!(message("a.msh", "$MeshFormat\n4 0 8\n$EndMeshFormat\n").contains("4.1"));
    assert!(message("a.inp", "[TITLE]\nA water network\n[JUNCTIONS]\n").contains("not from Abaqus"));
    assert!(message("a.inp", "/PREP7\nET,1,SOLID185\n").contains("not from Abaqus"));
    assert!(message("a.vtk", "# vtk DataFile Version 3.0\n\nASCII\nDATASET TABLE\n").contains("not supported"));
    assert!(message("a.vtu", "<VTKFile type=\"PUnstructuredGrid\"></VTKFile>").contains("parts"));
    assert!(message("a.vtu", &fixtures::vtu(ASCII)[..60]).contains("damaged"));
    let lzma = String::from_utf8(fixtures::vtu(ASCII)).unwrap().replacen("byte_order", "compressor=\"vtkLZMADataCompressor\" byte_order", 1);
    assert!(message("a.vtu", lzma).contains("compressed"));
}

#[test]
fn thumbnails_show_the_results() {
    let m = read("a.vtu", fixtures::vtu(RAW));
    let picture = raster::render(&m, 200, 200);
    let has = |f: fn(&[u8]) -> bool| picture.chunks(4).filter(|p| p[3] == 255 && f(p)).count() > 200;
    assert!(has(|p| p[0] > p[2].saturating_add(60)) && has(|p| p[2] > p[0].saturating_add(60)), "red and blue");
}

const SQUARE: &str = "*NODE\n1,0,0,0\n2,1,0,0\n3,1,1,0\n4,0,1,0\n";
const CUBE: &str = "*NODE\n1,0,0,0\n2,1,0,0\n3,1,1,0\n4,0,1,0\n5,0,0,1\n6,1,0,1\n7,1,1,1\n8,0,1,1\n";

fn groups(m: &Model) -> Vec<&str> {
    m.visible_groups().iter().map(|g| &m.group_names[g.0][..]).collect()
}

#[test]
fn abaqus_set_of_sets_has_the_section() {
    let elements = "5,2,0,0\n6,2,1,0\n*ELEMENT,TYPE=S4,ELSET=E1\n1,1,2,3,4\n*ELEMENT,TYPE=S4,ELSET=E2\n2,2,5,6,3\n";
    let m = read("a.inp", format!("{SQUARE}{elements}*ELSET,ELSET=ALL\nE1,E2\n*SHELL SECTION,ELSET=All,MATERIAL=steel\n1.\n"));
    assert_eq!(groups(&m), ["All (steel)"]);
}

#[test]
fn abaqus_elements_in_one_place() {
    let m = read("a.inp", format!("{CUBE}*ELEMENT,TYPE=C3D8,ELSET=A\n1,1,2,3,4,5,6,7,8\n*ELEMENT,TYPE=C3D8,ELSET=B\n2,1,2,3,4,5,6,7,8\n"));
    assert_eq!((m.faces.len(), m.cell_count), (6, 2));
    near(volume(&m), 1.0);
}

#[test]
fn abaqus_collapsed_brick_is_no_damage() {
    let m = read("a.inp", format!("{CUBE}*ELEMENT,TYPE=C3D8\n1,1,2,3,3,5,6,7,7\n"));
    assert_eq!((m.faces.len(), m.notes.len()), (5, 0), "{:?}", m.notes);
    near(volume(&m), 0.5);
    // A node that is not there still is.
    let m = read("a.inp", format!("{CUBE}*ELEMENT,TYPE=C3D8\n1,1,2,3,4,5,6,7,99\n"));
    assert_eq!(m.notes.len(), 1);
}

#[test]
fn abaqus_elements_with_more_nodes_than_their_type() {
    // Gmsh writes wedges of the second order as C3D6.
    let m = read("a.inp", format!("{CUBE}*ELEMENT,TYPE=C3D6\n1,1,2,3,5,6,7,1,1,1,\n2,3,4,5,6,7,8,1,2,\n3,4\n2,1,3,4,5,7,8\n"));
    assert_eq!((m.cell_count, m.faces.len()), (2, 8));
    near(volume(&m), 1.0);
}

#[test]
fn gmsh_elements_of_the_third_order() {
    // A square with border lines that have two nodes of their own between the ends.
    let mut s = String::from("$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n16\n");
    let corners = [[0, 0], [3, 0], [3, 3], [0, 3]];
    for p in corners {
        s += &format!("{} {} {} 0\n", 1 + corners.iter().position(|c| *c == p).unwrap(), p[0], p[1]);
    }
    let mut n = 5;
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        for t in 1..3 {
            s += &format!("{n} {} {} 0\n", a[0] + (b[0] - a[0]) / 3 * t, a[1] + (b[1] - a[1]) / 3 * t);
            n += 1;
        }
    }
    s += "13 1 1 0\n14 2 1 0\n15 2 2 0\n16 1 2 0\n$EndNodes\n$Elements\n2\n1 26 2 1 1 1 2 5 6\n";
    s += "2 36 2 2 1 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\n$EndElements\n";
    let m = read("a.msh", s);
    assert_eq!((m.faces.len(), m.lines.len()), (1, 0));

    // A pyramid with 30 nodes.
    let nodes: String = (1..=30).map(|i| format!("{i} {} {} {}\n", i % 2, i / 2 % 2, i / 4)).collect();
    let list: String = (1..=30).map(|i| format!(" {i}")).collect();
    let m = read("a.msh", format!("$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n30\n{nodes}$EndNodes\n$Elements\n1\n1 118 2 1 1{list}\n$EndElements\n"));
    assert_eq!(m.faces.len(), 5);
}

#[test]
fn vtk_cells_that_are_switched_off() {
    let ghosts = "CELL_DATA 4\nFIELD FieldData 1\nvtkGhostType 1 4 unsigned_char\n0 32 0 1\n";
    let points = "0 0 0 1 0 0 2 0 0 0 1 0 1 1 0 2 1 0 0 2 0 1 2 0 2 2 0";
    let m = read("a.vtk", format!("# vtk DataFile Version 3.0\nt\nASCII\nDATASET STRUCTURED_GRID\nDIMENSIONS 3 3 1\nPOINTS 9 float\n{points}\n{ghosts}"));
    assert_eq!((m.faces.len(), m.entries.len()), (2, 1));
    let cells = "CELLS 4 20\n4 0 1 4 3\n4 1 2 5 4\n4 3 4 7 6\n4 4 5 8 7\nCELL_TYPES 4\n9 9 9 9\n";
    let m = read("a.vtk", format!("# vtk DataFile Version 3.0\nt\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 9 float\n{points}\n{cells}{ghosts}"));
    assert_eq!((m.faces.len(), m.entries.len()), (2, 1));
    let array = |name: &str, kind: &str, c: usize, v: &str| format!("<DataArray type=\"{kind}\" Name=\"{name}\" NumberOfComponents=\"{c}\" format=\"ascii\">{v}</DataArray>");
    let m = read(
        "a.vts",
        format!(
            "<VTKFile type=\"StructuredGrid\"><StructuredGrid WholeExtent=\"0 2 0 2 0 0\"><Piece Extent=\"0 2 0 2 0 0\"><CellData>{}</CellData><Points>{}</Points></Piece></StructuredGrid></VTKFile>",
            array("vtkGhostType", "UInt8", 1, "0 32 0 1"),
            array("Points", "Float32", 3, points)
        ),
    );
    assert_eq!((m.faces.len(), m.entries.len()), (2, 1));
}

#[test]
fn vtk_xml_with_latin_1_names() {
    let good = String::from_utf8(fixtures::vtu(ASCII)).unwrap();
    assert!(good.contains("\"temperature\""));
    let data = good.replace("\"temperature\"", "\"#\"");
    let at = data.find("\"#\"").unwrap() + 1;
    let mut data = data.into_bytes();
    data[at] = 0xE7;
    entry(&read("a.vtu", data), "ç");
}

#[test]
fn first_point_far_from_the_mesh() {
    // At this distance, floats have steps of 0.5.
    let p = |x: f64, y: f64| format!("{} {} 0 ", 5e6 + x, 5e6 + y);
    let points = format!("0 0 0 {}{}{}{}", p(0.0, 0.0), p(0.1, 0.0), p(0.1, 0.1), p(0.0, 0.1));
    let m = read("a.vtk", format!("# vtk DataFile Version 3.0\nt\nASCII\nDATASET POLYDATA\nPOINTS 5 double\n{points}\nPOLYGONS 1 5\n4 1 2 3 4\n"));
    near(m.size[0], 0.1);
    near(m.size[1], 0.1);
}
