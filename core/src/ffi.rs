//! The border to C: the interface in `include/mesh_core.h`. All `unsafe` code of the crate is here.
//!
//! Every function trusts its caller to follow the header: pointers are either
//! null or valid, and handles are not used after they were freed.

use crate::camera::{Camera, StandardView};
use crate::model::{self, Error, LoadOptions, Model};
use crate::{load, raster};
use std::ffi::{c_char, c_int, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::{Duration, Instant};

/// Finder waits, and shows the plain icon if there is no picture.
const MAX_THUMBNAIL_TIME: Duration = Duration::from_secs(6);

/// Runs `f`. A panic must not unwind into C.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}
fn text(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_default()
}

type Cancelled = Option<extern "C" fn(*mut c_void) -> bool>;

/// `MQLModel`
pub struct ModelHandle {
    model: Model,
    format: CString,
    notes: CString,
    labels: Vec<CString>,
    groups: Vec<(CString, [u8; 3])>,
}
impl ModelHandle {
    fn new(model: Model) -> Self {
        ModelHandle {
            format: text(&model.format),
            notes: text(&model.notes.join("\n")),
            labels: model.entries.iter().map(|e| text(&e.label)).collect(),
            groups: model.visible_groups().into_iter().map(|(g, color)| (text(&model.group_names[g]), color)).collect(),
            model,
        }
    }
}

#[repr(C)]
pub struct ModelView {
    positions: *const f32,
    normals: *const f32,
    vertex_count: usize,
    lists: [*const u32; 5],
    counts: [usize; 5],
    edge_length: f64,
    center: [f64; 3],
    size: [f64; 3],
    node_count: u64,
    element_count: u64,
    entry_count: usize,
    default_entry: usize,
    group_count: usize,
    format: *const c_char,
    notes: *const c_char,
}

#[no_mangle]
pub unsafe extern "C" fn mql_model_load(
    path: *const c_char,
    cancelled: Cancelled,
    context: *mut c_void,
    out: *mut *mut ModelHandle,
    error: *mut c_char,
    error_size: usize,
) -> c_int {
    // SAFETY: the caller passes a C string and a place for the result.
    let path = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
    unsafe { *out = std::ptr::null_mut() };
    let is_cancelled = || cancelled.is_some_and(|f| f(context));
    let options = LoadOptions { cancelled: &is_cancelled, ..LoadOptions::default() };
    let result = guard(Err("The file is damaged.".into()), || load(path, &options).map(ModelHandle::new));
    match result {
        Ok(handle) => {
            unsafe { *out = Box::into_raw(Box::new(handle)) };
            0
        }
        Err(e) => {
            if !error.is_null() && error_size > 0 {
                let message = e.to_string();
                let mut n = message.len().min(error_size - 1);
                while !message.is_char_boundary(n) {
                    n -= 1;
                }
                // SAFETY: n + 1 <= error_size.
                unsafe {
                    std::ptr::copy_nonoverlapping(message.as_ptr().cast(), error, n);
                    *error.add(n) = 0;
                }
            }
            if e == Error::Cancelled {
                2
            } else {
                1
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn mql_model_view(model: *const ModelHandle, view: *mut ModelView) {
    let handle = unsafe { &*model };
    let m = &handle.model;
    let lists = [&m.triangles, &m.edges, &m.features, &m.lines, &m.points];
    let result = ModelView {
        positions: m.positions.as_ptr().cast(),
        normals: m.normals.as_ptr().cast(),
        vertex_count: m.positions.len(),
        lists: lists.map(|l| l.as_ptr()),
        counts: lists.map(Vec::len),
        edge_length: m.edge_length.into(),
        center: m.center,
        size: m.size,
        node_count: m.point_count,
        element_count: m.cell_count,
        entry_count: m.entries.len(),
        default_entry: m.default_entry,
        group_count: handle.groups.len(),
        format: handle.format.as_ptr(),
        notes: handle.notes.as_ptr(),
    };
    unsafe { view.write(result) };
}

#[no_mangle]
pub unsafe extern "C" fn mql_model_free(model: *mut ModelHandle) {
    if !model.is_null() {
        drop(unsafe { Box::from_raw(model) });
    }
}

#[repr(C)]
pub struct EntryView {
    label: *const c_char,
    step_count: usize,
    default_step: usize,
}
#[no_mangle]
pub unsafe extern "C" fn mql_model_entry(model: *const ModelHandle, entry: usize, out: *mut EntryView) -> bool {
    let handle = unsafe { &*model };
    let Some(e) = handle.model.entries.get(entry) else { return false };
    let step_count = e.field.map_or(0, |f| handle.model.fields[f].steps.len());
    unsafe { out.write(EntryView { label: handle.labels[entry].as_ptr(), step_count, default_step: handle.model.last_step(entry) }) };
    true
}

#[repr(C)]
pub struct StepView {
    has_time: bool,
    has_range: bool,
    time: f64,
    range: [f32; 2],
}
#[no_mangle]
pub unsafe extern "C" fn mql_model_step(model: *const ModelHandle, entry: usize, step: usize, out: *mut StepView) -> bool {
    let m = unsafe { &(*model).model };
    let Some(s) = m.entries.get(entry).and_then(|e| m.fields.get(e.field?)?.steps.get(step)) else { return false };
    let range = m.range(entry, step);
    let view = StepView { has_time: s.time.is_some(), has_range: range.is_some(), time: s.time.unwrap_or(0.0), range: range.unwrap_or_default() };
    unsafe { out.write(view) };
    true
}

#[repr(C)]
pub struct GroupView {
    name: *const c_char,
    rgb: [u8; 3],
}
#[no_mangle]
pub unsafe extern "C" fn mql_model_group(model: *const ModelHandle, group: usize, out: *mut GroupView) -> bool {
    let handle = unsafe { &*model };
    let Some((name, rgb)) = handle.groups.get(group) else { return false };
    unsafe { out.write(GroupView { name: name.as_ptr(), rgb: *rgb }) };
    true
}

#[no_mangle]
pub unsafe extern "C" fn mql_model_coordinates(model: *const ModelHandle, entry: usize, step: usize, out: *mut f32, count: usize) -> bool {
    let m = unsafe { &(*model).model };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    guard(false, || {
        let result = m.coordinates(entry, step);
        if result.len() * 2 != out.len() {
            return false;
        }
        out.copy_from_slice(result.as_flattened());
        true
    })
}

#[no_mangle]
pub unsafe extern "C" fn mql_texture(pixels: *mut u8) {
    let texture = model::texture();
    // SAFETY: the header gives the size of the array.
    unsafe { std::ptr::copy_nonoverlapping(texture.as_ptr(), pixels, texture.len()) };
}

#[no_mangle]
pub unsafe extern "C" fn mql_model_thumbnail(model: *const ModelHandle, width: u32, height: u32, pixels: *mut u8, size: usize) -> bool {
    let model = unsafe { &(*model).model };
    let out = unsafe { std::slice::from_raw_parts_mut(pixels, size) };
    guard(false, || {
        let deadline = Instant::now().checked_add(MAX_THUMBNAIL_TIME);
        let Some(image) = raster::render_until(model, width, height, deadline) else { return false };
        if image.len() != out.len() {
            return false;
        }
        out.copy_from_slice(&image);
        true
    })
}

/// `MQLCamera`
pub struct CameraHandle {
    camera: Camera,
    pivot: [f64; 3],
}

#[no_mangle]
pub extern "C" fn mql_camera_new() -> *mut CameraHandle {
    Box::into_raw(Box::new(CameraHandle { camera: Camera::default(), pivot: [0.0; 3] }))
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_free(camera: *mut CameraHandle) {
    if !camera.is_null() {
        drop(unsafe { Box::from_raw(camera) });
    }
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_set_model(camera: *mut CameraHandle, model: *const ModelHandle) {
    let (c, m) = unsafe { (&mut *camera, &(*model).model) };
    c.camera.set_model(m.size, m.y_up);
    c.pivot = [0.0; 3];
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_set_viewport(camera: *mut CameraHandle, width: f64, height: f64) {
    unsafe { &mut *camera }.camera.set_viewport(width, height);
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_set_standard_view(camera: *mut CameraHandle, view: c_int) {
    let view = match view {
        1 => StandardView::Front,
        2 => StandardView::Back,
        3 => StandardView::Left,
        4 => StandardView::Right,
        5 => StandardView::Top,
        6 => StandardView::Bottom,
        _ => StandardView::Iso,
    };
    unsafe { &mut *camera }.camera.set_standard_view(view);
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_fit(camera: *mut CameraHandle) {
    unsafe { &mut *camera }.camera.fit();
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_begin_rotation(camera: *mut CameraHandle, model: *const ModelHandle, x: f64, y: f64) {
    let (c, m) = unsafe { (&mut *camera, &(*model).model) };
    c.pivot = guard([0.0; 3], || c.camera.pivot(m, x, y));
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_rotate(camera: *mut CameraHandle, dx: f64, dy: f64) {
    let c = unsafe { &mut *camera };
    c.camera.rotate(dx, dy, c.pivot);
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_roll(camera: *mut CameraHandle, radians: f64) {
    unsafe { &mut *camera }.camera.roll(radians);
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_pan(camera: *mut CameraHandle, dx: f64, dy: f64) {
    unsafe { &mut *camera }.camera.pan(dx, dy);
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_zoom(camera: *mut CameraHandle, factor: f64, x: f64, y: f64) {
    unsafe { &mut *camera }.camera.zoom(factor, x, y);
}

#[repr(C)]
pub struct CameraState {
    quaternion: [f64; 4],
    eye: [f64; 3],
    half_height: f64,
    near: f64,
    far: f64,
    radius: f64,
    magnification: f64,
}
#[no_mangle]
pub unsafe extern "C" fn mql_camera_state(camera: *const CameraHandle, state: *mut CameraState) {
    let c = &unsafe { &*camera }.camera;
    let result = CameraState {
        quaternion: c.quaternion(),
        eye: c.eye(),
        half_height: c.half_height(),
        near: c.near(),
        far: c.far(),
        radius: c.radius(),
        magnification: c.magnification(),
    };
    unsafe { state.write(result) };
}
