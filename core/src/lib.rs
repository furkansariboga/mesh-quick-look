//! The part of Mesh Quick Look that reads untrusted files and does the math.
//! `unsafe` is allowed only in `ffi`, at the border to C.
#![deny(unsafe_code)]
#![allow(clippy::needless_range_loop)] // indices read better in math

mod abaqus;
mod array;
pub mod camera;
mod element;
#[allow(unsafe_code)]
mod ffi;
mod field;
mod gmsh;
mod load;
mod mesh;
mod model;
pub mod raster;
mod scan;
mod structured;
mod surface;
mod vtk;
mod vtkxml;
mod xml;

pub use field::{Entry, Field, Location, Step};
pub use load::{load, load_bytes};
pub use model::{Error, LoadOptions, Model, Result, MESH_ONLY, TEXTURE_HEIGHT, TEXTURE_WIDTH};
