//! Writes the sample files for the tests and for the picture in the README:
//!
//! cargo run --release --example make-samples -- <directory> [large]
//!
//! With `large`, only a block of a million elements, to measure the speed.
#[path = "../tests/fixtures/mod.rs"]
mod fixtures;

use std::fmt::Write as _;
use std::path::PathBuf;

/// A plate with a hole that is pulled along x. The stresses are the solution
/// of G. Kirsch (1898) for a wide plate.
fn plate() -> String {
    const SIDE: usize = 14; // elements along a quarter of the hole
    const RINGS: usize = 11;
    const LAYERS: usize = 3;
    const HOLE: f64 = 15.0;
    const HALF: [f64; 2] = [60.0, 40.0];
    let around = 4 * SIDE;
    let mut points = vec![];
    let mut stress = vec![];
    let mut pull = vec![];
    for layer in 0..=LAYERS {
        for ring in 0..=RINGS {
            for i in 0..around {
                let t = (i % SIDE) as f64 / SIDE as f64 * 2.0 - 1.0;
                let (x, y) = match i / SIDE {
                    0 => (HALF[0], t * HALF[1]),
                    1 => (-t * HALF[0], HALF[1]),
                    2 => (-HALF[0], -t * HALF[1]),
                    _ => (t * HALF[0], -HALF[1]),
                };
                let angle = y.atan2(x);
                let s = (ring as f64 / RINGS as f64).powf(1.5);
                let x = HOLE * angle.cos() * (1.0 - s) + x * s;
                let y = HOLE * angle.sin() * (1.0 - s) + y * s;
                points.push([x, y, layer as f64 * 4.0]);
                let (r, a) = (x.hypot(y), y.atan2(x));
                let q = (HOLE / r).powi(2);
                let (c, d) = ((2.0 * a).cos(), (2.0 * a).sin());
                let radial = 0.5 * (1.0 - q) + 0.5 * (1.0 - 4.0 * q + 3.0 * q * q) * c;
                let hoop = 0.5 * (1.0 + q) - 0.5 * (1.0 + 3.0 * q * q) * c;
                let shear = -0.5 * (1.0 + 2.0 * q - 3.0 * q * q) * d;
                stress.push((radial * radial - radial * hoop + hoop * hoop + 3.0 * shear * shear).sqrt());
                pull.push([x * 4e-4, -y * 1.2e-4, 0.0]);
            }
        }
    }
    let mut out = String::from("$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$PhysicalNames\n2\n3 1 \"Around the hole\"\n3 2 \"Plate\"\n$EndPhysicalNames\n$Nodes\n");
    writeln!(out, "{}", points.len()).unwrap();
    for (i, p) in points.iter().enumerate() {
        writeln!(out, "{} {} {} {}", i + 1, p[0], p[1], p[2]).unwrap();
    }
    writeln!(out, "$EndNodes\n$Elements\n{}", LAYERS * RINGS * around).unwrap();
    let node = |layer: usize, ring: usize, i: usize| 1 + (layer * (RINGS + 1) + ring) * around + i % around;
    let mut number = 0;
    for layer in 0..LAYERS {
        for ring in 0..RINGS {
            for i in 0..around {
                number += 1;
                let group = if ring < 4 { 1 } else { 2 };
                write!(out, "{number} 5 2 {group} {group}").unwrap();
                for l in [layer, layer + 1] {
                    for (r, i) in [(ring, i), (ring + 1, i), (ring + 1, i + 1), (ring, i + 1)] {
                        write!(out, " {}", node(l, r, i)).unwrap();
                    }
                }
                out.push('\n');
            }
        }
    }
    out.push_str("$EndElements\n");
    for step in 0..4 {
        let load = f64::from(step + 1) / 4.0;
        for (name, components) in [("Von Mises stress (MPa)", 1), ("Displacement (mm)", 3)] {
            writeln!(out, "$NodeData\n1\n\"{name}\"\n1\n{load}\n3\n{step}\n{components}\n{}", points.len()).unwrap();
            for i in 0..points.len() {
                if components == 1 {
                    writeln!(out, "{} {:.5}", i + 1, stress[i] * load * 80.0).unwrap();
                } else {
                    let [x, y, z] = pull[i].map(|v| v * load);
                    writeln!(out, "{} {x:.7} {y:.7} {z}", i + 1).unwrap();
                }
            }
            out.push_str("$EndNodeData\n");
        }
    }
    out
}

/// n x n x n hexahedra in the binary VTK format.
fn large(n: usize) -> Vec<u8> {
    let side = n + 1;
    let mut out = format!("# vtk DataFile Version 3.0\nlarge\nBINARY\nDATASET UNSTRUCTURED_GRID\nPOINTS {} float\n", side.pow(3)).into_bytes();
    let mut values = vec![];
    for k in 0..side {
        for j in 0..side {
            for i in 0..side {
                let p = [i, j, k].map(|v| v as f32 / n as f32);
                p.iter().for_each(|v| out.extend(v.to_be_bytes()));
                values.extend(((p[0] * 9.0).sin() * (p[1] * 7.0).cos() + p[2]).to_be_bytes());
            }
        }
    }
    out.extend(format!("\nCELLS {} {}\n", n.pow(3), 9 * n.pow(3)).bytes());
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                out.extend(8i32.to_be_bytes());
                let at = |i: usize, j: usize, k: usize| ((k * side + j) * side + i) as i32;
                for k in [k, k + 1] {
                    [at(i, j, k), at(i + 1, j, k), at(i + 1, j + 1, k), at(i, j + 1, k)].iter().for_each(|v| out.extend(v.to_be_bytes()));
                }
            }
        }
    }
    out.extend(format!("\nCELL_TYPES {}\n", n.pow(3)).bytes());
    (0..n.pow(3)).for_each(|_| out.extend(12i32.to_be_bytes()));
    out.extend(format!("\nPOINT_DATA {}\nSCALARS wave float 1\nLOOKUP_TABLE default\n", side.pow(3)).bytes());
    out.extend(values);
    out
}

fn main() -> std::io::Result<()> {
    let mut arguments = std::env::args_os().skip(1);
    let folder = PathBuf::from(arguments.next().expect("usage: make-samples <directory> [large]"));
    std::fs::create_dir_all(&folder)?;
    let write = |name: &str, data: &[u8]| std::fs::write(folder.join(name), data);
    if arguments.next().is_some() {
        return write("large.vtk", &large(100));
    }
    write("plate.msh", plate().as_bytes())?;
    write("block.vtk", &fixtures::vtk_unstructured(true, true))?;
    write("block.vtu", &fixtures::vtu(fixtures::PACKED))?;
    write("block.vts", &fixtures::xml_structured(fixtures::RAW, "StructuredGrid"))?;
    write("block.msh", &fixtures::gmsh("4.1", true, false))?;
    write("block.inp", fixtures::abaqus().as_bytes())?;
    write("damaged.vtu", &fixtures::vtu(fixtures::ASCII)[..400])?;
    write("other.msh", b"This is another kind of file.\n")?;
    write("other.inp", b"[TITLE]\nA network of water pipes\n")
}
