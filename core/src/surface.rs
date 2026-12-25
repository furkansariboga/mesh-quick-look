//! Turns a mesh into what is drawn: the outside of the volume elements, the
//! surface elements, lines and points, with smooth normals and element edges.

use crate::element::Element;
use crate::field;
use crate::mesh::Mesh;
use crate::model::{Face, Model, Result, NONE, TOO_LARGE};

/// Faces that meet at less than 35 degrees are shaded as one surface.
const CREASE_COSINE: f32 = 0.819;
const MAX_VALENCE: usize = 128;
/// How often the surface may cover the whole picture. The graphics chip has to
/// draw every layer, and a small file can ask for millions of them.
const MAX_LAYERS: f64 = 1000.0;
/// Cutting up a polygon with many corners takes too long.
const MAX_CLIPPED: usize = 400;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| f64::from(a[k]) - f64::from(b[k]))
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// The direction, and the length.
fn normalize(n: [f64; 3]) -> ([f32; 3], f64) {
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length > 0.0 && length.is_finite() {
        (n.map(|c| (c / length) as f32), length)
    } else {
        ([0.0; 3], 0.0)
    }
}
/// The direction of a ring of points, weighted with its area.
fn ring_normal(ring: &[[f32; 3]]) -> [f64; 3] {
    let mut n = [0.0; 3];
    for i in 1..ring.len().saturating_sub(1) {
        let (u, v) = (sub(ring[i], ring[0]), sub(ring[i + 1], ring[0]));
        n[0] += u[1] * v[2] - u[2] * v[1];
        n[1] += u[2] * v[0] - u[0] * v[2];
        n[2] += u[0] * v[1] - u[1] * v[0];
    }
    n
}

/// Splits a ring into triangles, in the plane that it faces most.
fn cut(points: &[[f32; 3]], normal: [f64; 3], mut emit: impl FnMut([usize; 3])) {
    let n = points.len();
    let axis = (0..3).max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs())).unwrap_or(2);
    let sign = if normal[axis] < 0.0 { -1.0 } else { 1.0 };
    let flat: Vec<[f64; 2]> = points.iter().map(|p| [f64::from(p[(axis + 1) % 3]), f64::from(p[(axis + 2) % 3])]).collect();
    let area = |a: usize, b: usize, c: usize| {
        let [a, b, c] = [flat[a], flat[b], flat[c]];
        sign * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
    };
    if n == 4 && area(0, 1, 3) > 0.0 && area(1, 2, 3) > 0.0 && !(area(0, 1, 2) > 0.0 && area(0, 2, 3) > 0.0) {
        emit([0, 1, 3]);
        emit([1, 2, 3]);
        return;
    }
    let convex = (0..n).all(|i| area(i, (i + 1) % n, (i + 2) % n) >= 0.0);
    if n <= 4 || n > MAX_CLIPPED || convex {
        (1..n - 1).for_each(|i| emit([0, i, i + 1]));
        return;
    }
    let mut ring: Vec<usize> = (0..n).collect();
    let (mut at, mut failed) = (0, 0);
    while ring.len() > 3 {
        let m = ring.len();
        let [a, b, c] = [ring[(at + m - 1) % m], ring[at % m], ring[(at + 1) % m]];
        let blocked = |&p: &usize| p != a && p != b && p != c && area(a, b, p) >= 0.0 && area(b, c, p) >= 0.0 && area(c, a, p) >= 0.0;
        // Crosses itself: carry on regardless.
        if failed < m && (area(a, b, c) <= 0.0 || ring.iter().any(blocked)) {
            failed += 1;
            at = (at + 1) % m;
            continue;
        }
        emit([a, b, c]);
        ring.remove(at % m);
        failed = 0;
        at %= ring.len();
    }
    emit([ring[0], ring[1], ring[2]]);
}

/// The nodes of a face without repeated ones, which collapsed elements have.
struct Reader<'m, 'o> {
    mesh: &'m Mesh<'o>,
    corners: Vec<u32>,
    middles: Vec<u32>,
    /// The last face had all its nodes, but some of them are the same.
    collapsed: bool,
}
impl Reader<'_, '_> {
    fn usable(&self, node: u32) -> bool {
        self.mesh.points.get(node as usize).is_some_and(|p| p.iter().all(|c| c.is_finite()))
    }
    /// False: the face can't be drawn. `collapsed` tells if that is no damage.
    fn read(&mut self, element: u32, face: u32) -> bool {
        self.collapsed = false;
        let e = element as usize;
        if !self.mesh.elements[e].face(self.mesh.nodes_of(e), face, &mut self.corners, &mut self.middles) {
            return false;
        }
        if !self.corners.iter().all(|&c| self.usable(c)) {
            return false;
        }
        if !self.middles.iter().all(|&c| self.usable(c)) {
            self.middles.clear(); // draw it with straight edges
        }
        let n = self.corners.len();
        if (0..n).any(|i| self.corners[i] == self.corners[(i + 1) % n]) {
            self.middles.clear();
            self.corners.dedup();
            while self.corners.len() > 1 && self.corners.first() == self.corners.last() {
                self.corners.pop();
            }
        }
        self.collapsed = self.corners.len() < 3;
        !self.collapsed
    }
    /// The same for every face with the same corners.
    fn key(&self, sorted: &mut Vec<u32>) -> [u32; 4] {
        sorted.clear();
        sorted.extend(&self.corners);
        sorted.sort_unstable();
        let mut key = [NONE; 4];
        for (k, c) in key.iter_mut().zip(sorted.iter()) {
            *k = *c;
        }
        if sorted.len() > 4 {
            key[3] = sorted[3..].iter().fold(sorted.len() as u32, |h, &c| (h ^ c).wrapping_mul(0x0100_0193).rotate_left(7)) | 1 << 31;
        }
        key
    }
    fn lowest(&self) -> u32 {
        self.corners.iter().copied().min().unwrap_or(0)
    }
}

/// True for two elements with the same nodes, in any order.
fn same_corners(mesh: &Mesh, a: u32, b: u32) -> bool {
    let (a, b) = (mesh.nodes_of(a as usize), mesh.nodes_of(b as usize));
    let sum = |n: &[u32]| n.iter().fold(0u64, |s, &n| s + u64::from(n));
    // Neighbors nearly always differ here already.
    if a.len() != b.len() || sum(a) != sum(b) {
        return false;
    }
    let sorted = |n: &[u32]| {
        let mut n = n.to_vec();
        n.sort_unstable();
        n
    };
    sorted(a) == sorted(b)
}

/// Turns the number of items in each bucket into the place where the bucket starts.
fn starts(counts: &mut [u32]) {
    let mut sum = 0u32;
    for c in counts.iter_mut() {
        (*c, sum) = (sum, sum + *c);
    }
}

pub fn build(mut mesh: Mesh) -> Result<Model> {
    let options = mesh.options;
    options.check()?;
    let mut model = Model::default();
    let mut reader = Reader { mesh: &mesh, corners: vec![], middles: vec![], collapsed: false };

    // All faces, sorted by their lowest node: a face that two volume elements
    // share is inside, and nobody can see it.
    let mut first = vec![0u32; mesh.points.len() + 1];
    let mut total = 0usize;
    let mut broken = 0u64;
    for (e, element) in mesh.elements.iter().enumerate() {
        if e & 0xF_FFFF == 0 {
            options.check()?;
        }
        let mut bad = false;
        element.each_face(mesh.nodes_of(e), |f| {
            if reader.read(e as u32, f) {
                first[reader.lowest() as usize] += 1;
                total += 1;
            } else {
                // Meshers put the corners of a brick together to get a wedge.
                bad |= !reader.collapsed;
            }
        });
        broken += u64::from(bad);
    }
    if total >= NONE as usize {
        return Err(TOO_LARGE.into());
    }
    starts(&mut first);
    let mut sorted = vec![[0u32; 2]; total];
    {
        let mut next = first.clone();
        for (e, element) in mesh.elements.iter().enumerate() {
            if e & 0xF_FFFF == 0 {
                options.check()?;
            }
            element.each_face(mesh.nodes_of(e), |f| {
                if reader.read(e as u32, f) {
                    let place = &mut next[reader.lowest() as usize];
                    sorted[*place as usize] = [e as u32, f];
                    *place += 1;
                }
            });
        }
    }
    let mut visible: Vec<[u32; 3]> = Vec::new(); // element, face, other element
    let mut bucket: Vec<([u32; 4], bool, [u32; 2])> = Vec::new();
    let mut scratch = Vec::new();
    for n in 0..mesh.points.len() {
        if n & 0xF_FFFF == 0 {
            options.check()?;
        }
        bucket.clear();
        for &[e, f] in &sorted[first[n] as usize..first[n + 1] as usize] {
            reader.read(e, f);
            // Volumes come first.
            bucket.push((reader.key(&mut scratch), mesh.elements[e as usize].dimension() != 3, [e, f]));
        }
        bucket.sort_unstable();
        for same in bucket.chunk_by(|a, b| a.0 == b.0) {
            let mut volumes = same.iter().take_while(|s| !s.1).count();
            // Elements on top of each other, for two materials in one place, have no inside between them.
            if volumes > 1 && same[1..volumes].iter().all(|s| same_corners(&mesh, same[0].2[0], s.2[0])) {
                volumes = 1;
            }
            if volumes < 2 {
                let [e, f] = same[0].2;
                let other = if volumes == 1 { same.get(1).map_or(NONE, |s| s.2[0]) } else { NONE };
                visible.push([e, f, other]);
            }
        }
        if visible.len() > options.max_faces {
            return Err(TOO_LARGE.into());
        }
    }
    drop((sorted, first, bucket));
    visible.sort_unstable(); // as in the file

    // Vertices, triangles and the direction of each face.
    let mut normals: Vec<([f32; 3], f64)> = Vec::with_capacity(visible.len());
    let mut ring: Vec<u32> = Vec::new();
    let mut places: Vec<[f32; 3]> = Vec::new();
    let mut area = 0f64;
    for (i, &[e, f, other]) in visible.iter().enumerate() {
        if i & 0xFFFF == 0 {
            options.check()?;
        }
        reader.read(e, f);
        if reader.corners.len() > 16 {
            options.check()?;
        }
        let start = model.positions.len() as u32;
        let (corners, middles) = (&reader.corners, &reader.middles);
        ring.clear();
        for (k, &c) in corners.iter().enumerate() {
            ring.push(c);
            ring.extend(middles.get(k));
        }
        places.clear();
        places.extend(ring.iter().map(|&n| mesh.points[n as usize]));
        let normal = ring_normal(&places);
        normals.push(normalize(normal));
        area += normals[i].1 / 2.0;
        model.faces.push(Face { first_vertex: start, cell: e, other });
        model.positions.extend(&places);
        model.nodes.extend(&ring);
        let triangles = &mut model.triangles;
        if middles.is_empty() {
            cut(&places, normal, |t| triangles.extend(t.map(|i| start + i as u32)));
        } else {
            // The corners are even, the nodes between them odd.
            let n = ring.len();
            for c in (0..n).step_by(2) {
                triangles.extend([(c + n - 1) % n, c, c + 1].map(|i| start + i as u32));
            }
            let inner: Vec<usize> = (1..n).step_by(2).collect();
            for k in 1..inner.len() - 1 {
                triangles.extend([inner[0], inner[k], inner[k + 1]].map(|i| start + i as u32));
            }
        }
        if model.positions.len() > options.max_faces.saturating_mul(12) {
            return Err(TOO_LARGE.into());
        }
    }
    drop(visible);
    let extent = [0, 1, 2].map(|k| {
        let (lo, hi) = model.positions.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
        f64::from(hi) - f64::from(lo)
    });
    if !model.positions.is_empty() && area > MAX_LAYERS * extent.iter().map(|e| e * e).sum::<f64>() {
        return Err("Too many surfaces of this mesh cover each other to preview it.".into());
    }
    let surface_vertices = model.positions.len();

    // The vertices at each node.
    let mut first = vec![0u32; mesh.points.len() + 1];
    for &n in &model.nodes {
        first[n as usize] += 1;
    }
    starts(&mut first);
    let mut at_node = vec![0u32; surface_vertices];
    let mut face_of = vec![0u32; surface_vertices];
    {
        let mut next = first.clone();
        for f in 0..model.faces.len() {
            let end = model.faces.get(f + 1).map_or(surface_vertices, |g| g.first_vertex as usize);
            for v in model.faces[f].first_vertex as usize..end {
                face_of[v] = f as u32;
                let place = &mut next[model.nodes[v] as usize];
                at_node[*place as usize] = v as u32;
                *place += 1;
            }
        }
    }
    let neighbors = |v: u32| {
        let f = face_of[v as usize] as usize;
        let start = model.faces[f].first_vertex;
        let end = model.faces.get(f + 1).map_or(surface_vertices as u32, |g| g.first_vertex);
        [if v == start { end - 1 } else { v - 1 }, if v + 1 == end { start } else { v + 1 }]
    };
    let is_on_surface = |a: u32, b: u32| {
        let list = |n: u32| first.get(n as usize).zip(first.get(n as usize + 1)).map_or(&[][..], |(&s, &e)| &at_node[s as usize..e as usize]);
        // The shorter one: all faces of a fan meet at one node.
        let (here, there, other) = if list(a).len() <= list(b).len() { (list(a), a, b) } else { (list(b), b, a) };
        debug_assert!(here.iter().all(|&v| model.nodes[v as usize] == there));
        here.iter().any(|&v| neighbors(v).iter().any(|&w| model.nodes[w as usize] == other))
    };

    let mut smooth = vec![[0f32; 3]; surface_vertices];
    let mut around: Vec<(u32, u32, u32, u32)> = Vec::new(); // other node, its vertex, own vertex, face
    let (mut edges, mut features) = (Vec::new(), Vec::new());
    let mut length = 0f64;
    for n in 0..mesh.points.len() {
        if n & 0xFFFFF == 0 {
            options.check()?;
        }
        let here = &at_node[first[n] as usize..first[n + 1] as usize];
        around.clear();
        for &v in here {
            let f = face_of[v as usize];
            let own = normals[f as usize].0;
            let mut sum = own.map(f64::from);
            if here.len() <= MAX_VALENCE {
                sum = [0.0; 3];
                for &w in here {
                    let (o, weight) = normals[face_of[w as usize] as usize];
                    let c = dot(own, o);
                    if c.abs() >= CREASE_COSINE {
                        // Shells may have their elements either way round.
                        let s = weight * f64::from(c.signum());
                        (0..3).for_each(|k| sum[k] += f64::from(o[k]) * s);
                    }
                }
            }
            let result = normalize(sum);
            smooth[v as usize] = if result.1 > 0.0 { result.0 } else if own != [0.0; 3] { own } else { [0.0, 0.0, 1.0] };
            for w in neighbors(v) {
                let other = model.nodes[w as usize];
                if other as usize > n {
                    around.push((other, w, v, f));
                }
            }
        }
        around.sort_unstable();
        for same in around.chunk_by(|a, b| a.0 == b.0) {
            let (_, w, v, f) = same[0];
            edges.extend([v, w]);
            let d = sub(model.positions[v as usize], model.positions[w as usize]);
            length += normalize(d).1;
            let own = normals[f as usize].0;
            // Not two faces, or a sharp bend.
            if same.len() != 2 || dot(own, normals[same[1].3 as usize].0).abs() < CREASE_COSINE {
                features.extend([v, w]);
            }
        }
    }
    model.edge_length = if edges.is_empty() { 0.0 } else { (length / (edges.len() / 2) as f64) as f32 };

    // Lines and points.
    let has_surface = !model.faces.is_empty();
    let mut extra: Vec<(u32, u32)> = Vec::new(); // node, element
    let mut lines = Vec::new();
    let mut hidden = std::collections::HashSet::new();
    if mesh.hide_border_lines && has_surface {
        for (e, element) in mesh.elements.iter().enumerate() {
            if e & 0xFFF == 0 {
                options.check()?;
            }
            let nodes = mesh.nodes_of(e);
            // Curved ones of a high order lie on faces that are drawn with straight edges.
            let is_border = || nodes.windows(2).all(|p| is_on_surface(p[0], p[1])) || (nodes.len() > 1 && is_on_surface(nodes[0], nodes[nodes.len() - 1]));
            if *element == Element::Line && is_border() {
                hidden.insert(e);
            }
        }
    }
    for (e, element) in mesh.elements.iter().enumerate() {
        let nodes = mesh.nodes_of(e);
        match element {
            Element::Line => {
                let usable = nodes.len() > 1 && nodes.iter().all(|&n| reader.usable(n));
                broken += u64::from(!usable);
                if usable && !hidden.contains(&e) {
                    let start = surface_vertices + extra.len();
                    model.faces.push(Face { first_vertex: start as u32, cell: e as u32, other: NONE });
                    extra.extend(nodes.iter().map(|&n| (n, e as u32)));
                    lines.extend((0..nodes.len() - 1).flat_map(|i| [(start + i) as u32, (start + i + 1) as u32]));
                }
            }
            Element::Unknown => broken += 1,
            _ => {}
        }
        if extra.len() > options.max_faces.saturating_mul(4) {
            return Err(TOO_LARGE.into());
        }
    }
    let mut points = Vec::new();
    // Points on a mesh are marks for the solver. Alone, they are the content.
    let only_points = !has_surface && lines.is_empty();
    if only_points || !mesh.hide_border_lines {
        for (e, element) in mesh.elements.iter().enumerate() {
            if matches!(element, Element::Point | Element::Points) {
                for &n in mesh.nodes_of(e).iter().filter(|&&n| reader.usable(n)) {
                    let v = (surface_vertices + extra.len()) as u32;
                    model.faces.push(Face { first_vertex: v, cell: e as u32, other: NONE });
                    points.push(v);
                    extra.push((n, e as u32));
                }
                if extra.len() > options.max_faces.saturating_mul(4) {
                    return Err(TOO_LARGE.into());
                }
            }
        }
    }
    let no_elements = mesh.elements.is_empty();
    if no_elements && !mesh.points.is_empty() {
        for n in (0..mesh.points.len() as u32).filter(|&n| reader.usable(n)).take(options.max_faces) {
            let v = extra.len() as u32;
            model.faces.push(Face { first_vertex: v, cell: NONE, other: NONE });
            points.push(v);
            extra.push((n, NONE));
        }
    }
    for (n, _) in extra {
        model.nodes.push(n);
        model.positions.push(mesh.points[n as usize]);
        smooth.push([0.0, 0.0, 1.0]);
    }
    (model.normals, model.edges, model.features, model.lines, model.points) = (smooth, edges, features, lines, points);
    if model.positions.is_empty() {
        return Err("The file has no elements that can be shown.".into());
    }
    if no_elements {
        mesh.note("The file has points, but no elements.");
    }
    if broken > 0 {
        mesh.note(format!("{broken} elements are damaged, or of a kind that is not supported."));
    }

    // Groups: with one volume, the names of its surfaces say more.
    let mut volumes = std::collections::HashSet::new();
    let mut surfaces = false;
    for f in &model.faces {
        let group = |cell: u32| mesh.groups.get(cell as usize).copied().unwrap_or(NONE);
        if f.other != NONE && group(f.other) != NONE {
            surfaces = true;
        }
        volumes.insert(group(f.cell));
        if volumes.len() > 1 && surfaces {
            break;
        }
    }
    model.surface_groups = surfaces && volumes.len() < 2;
    model.point_count = mesh.total_points.unwrap_or(mesh.points.len() as u64);
    model.cell_count = mesh.total_cells.unwrap_or(mesh.elements.len() as u64);
    model.recenter(mesh.origin.unwrap_or_default());
    if mesh.groups.iter().any(|&g| g != NONE) {
        model.groups = mesh.groups;
        model.group_names = mesh.group_names;
    }
    let (fields, skipped) = mesh.fields.finish(options)?;
    model.fields = fields;
    (model.entries, model.default_entry) = field::entries(&model.fields, !model.groups.is_empty());
    model.format = mesh.format;
    model.notes = mesh.notes;
    if skipped > 0 {
        model.notes.push("Some results are damaged or too large, and are left out.".into());
    }
    Ok(model)
}
