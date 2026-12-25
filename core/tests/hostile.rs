//! Damaged and malicious files must give an error or a partial model. They must
//! never panic, hang, or use memory that the file size doesn't justify.
mod fixtures;

use fixtures::{Store, Style, ASCII, PACKED, RAW};
use mesh_core::{load, load_bytes, raster, Error, LoadOptions, Model, Result};
use std::path::Path;
use std::time::{Duration, Instant};

fn read(name: &str, data: impl AsRef<[u8]>) -> Result<Model> {
    let m = load_bytes(data.as_ref().to_vec(), Path::new(name), &LoadOptions::default())?;
    let vertices = m.positions.len();
    for list in [&m.triangles, &m.edges, &m.features, &m.lines, &m.points] {
        assert!(list.iter().all(|&i| (i as usize) < vertices));
    }
    assert!(m.normals.len() == vertices && m.nodes.len() == vertices);
    assert!(m.positions.iter().chain(&m.normals).flatten().all(|c| c.is_finite()));
    for e in 0..m.entries.len() {
        let c = m.coordinates(e, m.last_step(e));
        assert!(c.len() == vertices && c.iter().flatten().all(|c| (0.0..=1.0).contains(c)));
    }
    Ok(m)
}

/// xorshift: the same damage in every run.
struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n.max(1)
    }
}

fn damage(name: &str, good: impl AsRef<[u8]>) {
    let good = good.as_ref();
    assert!(read(name, good).is_ok());
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    let mut shown = 0;
    for _ in 0..1500 {
        let mut s = good.to_vec();
        match random.below(4) {
            0 => s.truncate(random.below(good.len())),
            1 => {
                let start = random.below(s.len());
                let end = (start + 1 + random.below(40)).min(s.len());
                s.drain(start..end);
            }
            kind => {
                for _ in 0..=random.below(8) {
                    let i = random.below(s.len());
                    let likely = b"0-9.<>/\"\n e,*$";
                    s[i] = if kind == 2 { random.below(256) as u8 } else { likely[random.below(likely.len())] };
                }
            }
        }
        shown += usize::from(read(name, s).is_ok());
    }
    println!("{name}: {shown} of 1500 damaged files are shown");
}

#[test]
fn damaged_vtk() {
    damage("a.vtk", fixtures::vtk_unstructured(false, false));
    damage("a.vtk", fixtures::vtk_unstructured(false, true));
}
#[test]
fn damaged_binary_vtk() {
    damage("a.vtk", fixtures::vtk_unstructured(true, false));
    damage("a.vtk", fixtures::vtk_unstructured(true, true));
}
#[test]
fn damaged_structured_vtk() {
    for kind in ["STRUCTURED_POINTS", "STRUCTURED_GRID", "RECTILINEAR_GRID"] {
        damage("a.vtk", fixtures::vtk_structured(kind.len() % 2 == 0, kind));
    }
}
#[test]
fn damaged_xml() {
    damage("a.vtu", fixtures::vtu(ASCII));
    damage("a.vtu", fixtures::vtu_pieces(PACKED));
}
#[test]
fn damaged_appended_xml() {
    damage("a.vtu", fixtures::vtu(RAW));
    damage("a.vtu", fixtures::vtu(Style { store: Store::AppendedRaw, compressor: "LZ4", big: true, wide: true }));
}
#[test]
fn damaged_structured_xml() {
    for kind in ["ImageData", "StructuredGrid", "RectilinearGrid"] {
        damage("a.vti", fixtures::xml_structured(if kind.len() == 9 { ASCII } else { PACKED }, kind));
    }
}
#[test]
fn damaged_gmsh() {
    for version in ["2.2", "4.1", "4.2"] {
        damage("a.msh", fixtures::gmsh(version, false, false));
    }
}
#[test]
fn damaged_binary_gmsh() {
    for version in ["2.2", "4.1", "4.2"] {
        damage("a.msh", fixtures::gmsh(version, true, false));
    }
}
#[test]
fn damaged_abaqus() {
    damage("a.inp", fixtures::abaqus());
    damage("a.inp", fixtures::abaqus_assembly());
}

#[test]
fn nonsense() {
    assert!(load(Path::new("/nonexistent/a.vtk"), &LoadOptions::default()).is_err());
    assert!(load(Path::new("/"), &LoadOptions::default()).is_err());
    for extension in ["vtk", "vtu", "vtp", "vts", "vtr", "vti", "msh", "inp", "txt", ""] {
        let name = format!("a.{extension}");
        for data in [&b""[..], b"\n", b"*", b"$", b"<", b"# vtk", b"*NODE\n", b"$MeshFormat\n", b"<VTKFile>", &[0; 1000], &[255; 1000]] {
            assert!(read(&name, data).is_err());
        }
    }
}

#[test]
fn numbers_that_promise_more_than_the_file_holds() {
    let start = Instant::now();
    let head = "# vtk DataFile Version 3.0\n\nBINARY\nDATASET";
    for body in [
        "UNSTRUCTURED_GRID\nPOINTS 999999999999 float\n1234",
        "UNSTRUCTURED_GRID\nPOINTS 9223372036854775807 double\n1234",
        "POLYDATA\nPOINTS 0 float\nPOLYGONS 999999999 9999999999\n1234",
        "STRUCTURED_POINTS\nDIMENSIONS 99999999 99999999 99999999\n",
        "STRUCTURED_POINTS\nDIMENSIONS -5 2 2\n",
        "STRUCTURED_GRID\nDIMENSIONS 1000 1000 1000\nPOINTS 1 float\n123456789012\n",
    ] {
        assert!(read("a.vtk", format!("{head} {body}")).is_err(), "{body}");
        assert!(read("a.vtk", format!("{head} {body}").replace("BINARY", "ASCII")).is_err(), "{body}");
    }
    for body in [
        "<UnstructuredGrid><Piece NumberOfPoints=\"99999999999\" NumberOfCells=\"9\"><Points><DataArray type=\"Float32\">1</DataArray></Points></Piece>",
        "<UnstructuredGrid><Piece NumberOfPoints=\"3\" NumberOfCells=\"99999999999999\"></Piece></UnstructuredGrid>",
    ] {
        assert!(read("a.vtu", format!("<VTKFile type=\"UnstructuredGrid\">{body}")).is_err());
    }
    let msh = "$MeshFormat\n4.1 0 8\n$EndMeshFormat\n$Nodes\n1 9999999999999 1 1\n2 1 0 9999999999999999\n1 1 1\n";
    assert!(read("a.msh", msh).is_err());
    assert!(read("a.msh", "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n18446744073709551615\n1 0 0 0\n").is_err());
    // A thousand sets with a billion members each.
    let mut inp = String::from("*NODE\n1,0,0\n2,1,0\n3,0,1\n*ELEMENT,TYPE=S3\n1,1,2,3\n*NSET,NSET=A,GENERATE\n");
    (0..1000).for_each(|_| inp += "1,999999999999,1\n");
    inp += "*ELSET,ELSET=B,GENERATE\n1,9223372036854775807,1\n-9223372036854775808,9223372036854775807\n*SHELL SECTION,ELSET=B\n*NGEN\n1,2000000000,1\n";
    assert_eq!(read("a.inp", inp).unwrap().triangle_count(), 1);
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
}

#[test]
fn large_grids_are_drawn_with_fewer_faces() {
    let m = read("a.vtk", "# vtk DataFile Version 3.0\n\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS 5000 1000 700\nSPACING 1 1 1\n").unwrap();
    assert_eq!((m.point_count, m.size), (3_500_000_000, [4999.0, 999.0, 699.0]));
    assert!(m.triangle_count() < 3_000_000 && !m.notes.is_empty());
}

#[test]
fn nodes_that_do_not_exist() {
    let m = read("a.inp", "*NODE\n1,0,0\n2,1,0\n3,0,1\n*ELEMENT,TYPE=S3\n1,1,2,3\n2,1,2,99\n3,1,-1,99999999999999999999\n").unwrap();
    assert!(m.triangle_count() == 1 && m.notes[0].starts_with("2 elements"));
    // Middle nodes may be missing: the edge is straight.
    let m = read("a.inp", "*NODE\n1,0,0\n2,1,0\n3,0,1\n*ELEMENT,TYPE=STRI65\n1,1,2,3,0,0,0\n").unwrap();
    assert!(m.triangle_count() == 1 && m.notes.is_empty());
    let nan = read("a.inp", "*NODE\n1,0,0\n2,1,0\n3,0,1\n4,nan,inf,1e300\n*ELEMENT,TYPE=S4\n1,1,2,3,4\n2,1,2,3,3\n").unwrap();
    assert_eq!((nan.triangle_count(), nan.size), (1, [1.0, 1.0, 0.0]));
}

#[test]
fn compression_bombs() {
    // A megabyte that says that it holds a terabyte.
    let style = Style { store: Store::AppendedRaw, compressor: "ZLib", big: false, wide: true };
    let good = fixtures::vtu(style);
    let at = good.windows(3).position(|w| w == b"\n  _".get(1..).unwrap()).unwrap() + 3;
    let mut bad = good.clone();
    bad[at + 8..at + 16].copy_from_slice(&(1u64 << 40).to_le_bytes()); // the size of a block
    let start = Instant::now();
    let _ = read("a.vtu", &bad);
    bad[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes()); // the number of blocks
    let _ = read("a.vtu", &bad);
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn everything_at_one_node() {
    // Every triangle has the first node, which makes a naive search quadratic.
    let n = 60_000;
    let mut inp = String::from("*NODE\n1,0,0,0\n");
    (2..=n).for_each(|i| inp += &format!("{i},{},{},1\n", (f64::from(i) * 1e-4).sin(), (f64::from(i) * 1e-4).cos()));
    inp += "*ELEMENT,TYPE=S3\n";
    (2..n).for_each(|i| inp += &format!("{i},1,{i},{}\n", i + 1));
    inp += "*ELEMENT,TYPE=T3D2\n";
    (2..n).for_each(|i| inp += &format!("{},1,{i}\n", i + n));
    let start = Instant::now();
    assert_eq!(read("a.inp", inp).unwrap().triangle_count(), n as usize - 2);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn polygons_that_cross_themselves() {
    let n = 5000u32;
    let point = |i: u32| (f64::from(i.wrapping_mul(7919) % n) * 1e-2).sin_cos();
    let mut vtk = format!("# vtk DataFile Version 3.0\n\nASCII\nDATASET POLYDATA\nPOINTS {n} float\n");
    (0..n).for_each(|i| vtk += &format!("{} {} 0\n", point(i).0, point(i).1));
    let (sizes, count) = ([300usize, 5000], 40);
    let total: usize = sizes.iter().map(|s| (s + 1) * count).sum();
    vtk += &format!("POLYGONS {} {total}\n", sizes.len() * count);
    for i in 0..count {
        for s in sizes {
            vtk += &format!("{s}");
            (0..s).for_each(|k| vtk += &format!(" {}", (k + i * 7) % n as usize));
            vtk += "\n";
        }
    }
    let start = Instant::now();
    let _ = read("a.vtk", vtk);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn degenerate_shapes() {
    let point = read("a.inp", "*NODE\n1,5,5,5\n2,5,5,5\n3,5,5,5\n*ELEMENT,TYPE=S3\n1,1,2,3\n").unwrap();
    assert_eq!(raster::render(&point, 32, 32).len(), 32 * 32 * 4);
    let huge = read("a.inp", "*NODE\n1,1e18,0\n2,0,1e18\n3,0,0,1e18\n*ELEMENT,TYPE=S3\n1,1,2,3\n").unwrap();
    assert_eq!(raster::render(&huge, 9999, 1).len(), 2048 * 4);
    // A hexahedron with an edge that has no length is a wedge.
    let collapsed = "*NODE\n1,0,0,0\n2,1,0,0\n3,1,1,0\n5,0,0,1\n6,1,0,1\n7,1,1,1\n*ELEMENT,TYPE=C3D8\n1,1,2,3,3,5,6,7,7\n";
    let m = read("a.inp", collapsed).unwrap();
    assert_eq!((m.faces.len(), m.edges.len() / 2), (5, 9));
}

#[test]
fn limits() {
    let block = fixtures::vtu(RAW);
    let with = |options: LoadOptions| load_bytes(block.clone(), Path::new("a.vtu"), &options);
    assert!(with(LoadOptions { max_faces: 5, ..LoadOptions::default() }).is_err());
    assert!(with(LoadOptions { max_items: 5, ..LoadOptions::default() }).is_err());
    assert_eq!(with(LoadOptions { cancelled: &|| true, ..LoadOptions::default() }).unwrap_err(), Error::Cancelled);
    assert!(with(LoadOptions { deadline: Some(Instant::now()), ..LoadOptions::default() }).unwrap_err().to_string().contains("too long"));
    // The mesh is worth showing without its results.
    let m = with(LoadOptions { max_values: 5, ..LoadOptions::default() }).unwrap();
    assert!(m.fields.is_empty() && m.notes[0].contains("results"));
}

#[test]
fn external_entities_are_not_read() {
    let xml = String::from_utf8(fixtures::vtu(ASCII)).unwrap();
    let xml = xml.replacen("<VTKFile", "<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><VTKFile", 1);
    assert!(read("a.vtu", xml.replacen("Name=\"temperature\"", "Name=\"&x;\"", 1)).unwrap().fields.iter().all(|f| !f.name.contains("root")));
}

#[track_caller]
fn quick(name: &str, data: impl AsRef<[u8]>) -> Result<Model> {
    let start = Instant::now();
    let result = read(name, data);
    assert!(start.elapsed() < Duration::from_secs(20), "{name} took {:?}", start.elapsed());
    result
}

const SQUARE: &str = "*NODE\n1,0,0,0\n2,1,0,0\n3,1,1,0\n4,0,1,0\n";

#[test]
fn many_sets_and_sections() {
    let set = |i: usize| format!("*ELEMENT,TYPE=S4,ELSET=setname{:06}\n{i},1,2,3,4\n", i % 20_000);
    let m = quick("a.inp", format!("{SQUARE}{}", (1..=200_000).map(set).collect::<String>())).unwrap();
    assert_eq!(m.cell_count, 200_000);
    let sections: String = (0..2000).map(|i| format!("*SHELL SECTION,ELSET=other{i}\n1.\n")).collect();
    let instances: String = (0..300).map(|i| format!("*INSTANCE,NAME=I{i},PART=P\n*END INSTANCE\n")).collect();
    let part: String = (1..=20_000).map(set).collect();
    quick("a.inp", format!("*PART,NAME=P\n{SQUARE}{part}{sections}*END PART\n{instances}")).unwrap();
}

#[test]
fn overlapping_ranges_stop_at_the_deadline() {
    let ranges = "1,1000000,999999\n".repeat(200_000);
    let data = format!("{SQUARE}*ELEMENT,TYPE=S4,ELSET=E\n1,1,2,3,4\n*ELGEN,ELSET=E\n1,1000000,0,1\n*ELSET,ELSET=Q,GENERATE\n{ranges}*SOLID SECTION,ELSET=Q\n1.\n");
    let start = Instant::now();
    let options = LoadOptions { deadline: Some(start + Duration::from_secs(3)), ..LoadOptions::default() };
    assert!(load_bytes(data.into_bytes(), Path::new("a.inp"), &options).is_err());
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
}

#[test]
fn many_sections_and_lines_in_gmsh_files() {
    let head = "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n";
    let n = 100_000;
    let nodes: String = (0..n).map(|i| format!("{} {i} {} 0\n", n - i, i % 7)).collect();
    let elements = "$Elements\n1\n1 2 0 1 2 3\n$EndElements\n".repeat(50_000);
    quick("a.msh", format!("{head}$Nodes\n{n}\n{nodes}$EndNodes\n{elements}")).unwrap();
    // A wheel: all faces and all lines meet at its hub.
    let rim = |i: usize| i % n + 2;
    let nodes: String = (0..n).map(|i| format!("{} {} {} 0\n", rim(i), (i as f64 / 1e4).cos(), (i as f64 / 1e4).sin())).collect();
    let faces: String = (0..n).map(|i| format!("{} 2 0 1 {} {}\n", i + 1, rim(i), rim(i + 1))).collect();
    let lines: String = (0..n).map(|i| format!("{} 1 0 1 {}\n", n + i + 1, rim(i))).collect();
    let m = quick("a.msh", format!("{head}$Nodes\n{}\n1 0 0 0\n{nodes}$EndNodes\n$Elements\n{}\n{faces}{lines}$EndElements\n", n + 1, 2 * n)).unwrap();
    assert_eq!(m.lines.len(), 0);
}

#[test]
fn many_results_and_wild_extents_in_xml() {
    let arrays: String = (0..50_000).map(|i| format!("<DataArray type=\"Float32\" Name=\"field{i:06}\">1</DataArray>")).collect();
    let head = "<VTKFile type=\"UnstructuredGrid\"><UnstructuredGrid><Piece NumberOfPoints=\"1\" NumberOfCells=\"0\"><Points><DataArray type=\"Float32\" NumberOfComponents=\"3\">0 0 0</DataArray></Points>";
    let m = quick("a.vtu", format!("{head}<PointData>{arrays}</PointData></Piece></UnstructuredGrid></VTKFile>")).unwrap();
    assert!(m.fields.len() <= 200 && !m.notes.is_empty());
    let grid = "<VTKFile type=\"ImageData\"><ImageData WholeExtent=\"-1e300 1e300 0 1 0 1\"><Piece Extent=\"-1e300 1e300 0 1 0 1\"></Piece></ImageData></VTKFile>";
    assert!(quick("a.vti", grid).is_err());
    // The last number that there is.
    let max = i64::MAX;
    quick("a.inp", format!("{SQUARE}*ELSET,ELSET=A\n{max},{}\n{max}\n*ELEMENT,TYPE=S4\n1,1,2,3,4\n", i64::MIN)).unwrap();
}

/// Triangles across the whole model, all from the same few points.
fn layers(count: usize) -> Vec<u8> {
    let k = 120;
    let points: String = (0..k).map(|i| (i as f64 * std::f64::consts::TAU / k as f64).sin_cos()).map(|(s, c)| format!("{c} {s} 0\n")).collect();
    let third = k / 3;
    let faces = (0..third).flat_map(|a| (third..2 * third).flat_map(move |b| (2 * third..k).map(move |c| format!("3 {a} {b} {c}\n"))));
    let faces: String = faces.take(count).collect();
    format!("# vtk DataFile Version 3.0\nt\nASCII\nDATASET POLYDATA\nPOINTS {k} float\n{points}POLYGONS {count} {}\n{faces}", 4 * count).into_bytes()
}

#[test]
fn layers_on_top_of_each_other() {
    // The graphics chip would have to draw all of them.
    assert!(quick("a.vtk", layers(60_000)).is_err());
    let m = quick("a.vtk", layers(2000)).unwrap();
    let start = Instant::now();
    assert!(raster::render_until(&m, 1024, 1024, Some(start)).is_none());
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert!(raster::render_until(&m, 32, 32, None).is_some());
}
