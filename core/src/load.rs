use crate::mesh::Mesh;
use crate::model::{Error, LoadOptions, Model, Result};
use crate::{abaqus, gmsh, surface, vtk, vtkxml};
use std::path::Path;

const MAX_FILE_SIZE: u64 = 1_500_000_000;

/// Loads any supported file.
pub fn load(path: &Path, options: &LoadOptions) -> Result<Model> {
    let failed = |e: std::io::Error| Error::Message(format!("The file can't be opened: {e}").into());
    let info = std::fs::metadata(path).map_err(failed)?;
    if !info.is_file() {
        return Err("This is not a file.".into());
    }
    if info.len() > MAX_FILE_SIZE {
        return Err("The file is too large to preview.".into());
    }
    load_bytes(std::fs::read(path).map_err(failed)?, path, options)
}

/// The content tells the format, and `path` helps where it doesn't. It is also
/// where the files that an Abaqus input file includes are looked for.
pub fn load_bytes(data: Vec<u8>, path: &Path, options: &LoadOptions) -> Result<Model> {
    options.check()?;
    let content = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data).trim_ascii_start();
    if content.is_empty() {
        return Err("The file is empty.".into());
    }
    let mut mesh = Mesh::new(options);
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if content.len() > 5 && content[..5].eq_ignore_ascii_case(b"# vtk") {
        vtk::read(content, &mut mesh)?;
    } else if content.starts_with(b"<") {
        vtkxml::read(content, &mut mesh)?;
    } else {
        match &extension[..] {
            "msh" => gmsh::read(content, &mut mesh)?,
            "inp" => abaqus::read(content, path, &mut mesh)?,
            "vtk" | "vtu" | "vtp" | "vts" | "vtr" | "vti" => return Err("This is not a VTK file, or it is damaged.".into()),
            _ => return Err("This file format is not supported.".into()),
        }
    }
    drop(data);
    surface::build(mesh)
}
