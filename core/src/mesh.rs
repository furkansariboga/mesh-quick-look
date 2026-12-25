//! What the readers fill in: points, elements, groups and results.

use crate::element::Element;
use crate::field::Fields;
use crate::model::{LoadOptions, Result, NONE, TOO_LARGE};
use crate::scan;
use std::collections::HashMap;

pub struct Mesh<'o> {
    pub options: &'o LoadOptions<'o>,
    /// Keeps the precision of floats far from zero.
    pub origin: Option<[f64; 3]>,
    pub points: Vec<[f32; 3]>,
    pub elements: Vec<Element>,
    /// Where the nodes of each element end in `nodes`.
    ends: Vec<u32>,
    pub nodes: Vec<u32>,
    /// The group of each element, or `NONE`.
    pub groups: Vec<u32>,
    pub group_names: Vec<String>,
    group_numbers: HashMap<String, u32>,
    pub fields: Fields,
    pub format: String,
    pub notes: Vec<String>,
    /// What the file has, when that is not what was stored.
    pub total_points: Option<u64>,
    pub total_cells: Option<u64>,
    /// Line elements at the border of a surface say nothing new.
    pub hide_border_lines: bool,
}

const MAX_NOTES: usize = 4;
/// Nobody can tell more of them apart, and their names take memory.
const MAX_GROUPS: usize = 100_000;

impl<'o> Mesh<'o> {
    pub fn new(options: &'o LoadOptions<'o>) -> Self {
        Mesh {
            options,
            origin: None,
            points: vec![],
            elements: vec![],
            ends: vec![],
            nodes: vec![],
            groups: vec![],
            group_names: vec![],
            group_numbers: HashMap::new(),
            fields: Fields::new(options),
            format: String::new(),
            notes: vec![],
            total_points: None,
            total_cells: None,
            hide_border_lines: false,
        }
    }

    pub fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.notes.len() < MAX_NOTES && !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }

    /// Suggests an origin. The first point can be far from all others, when it is
    /// only a mark, and then floats would be too coarse for these.
    pub fn center_on(&mut self, p: [f64; 3]) {
        if p.iter().all(|c| c.is_finite()) {
            self.origin.get_or_insert(p);
        }
    }

    pub fn add_point(&mut self, p: [f64; 3]) -> Result<u32> {
        let n = self.points.len();
        if n >= self.options.max_items {
            return Err(TOO_LARGE.into());
        }
        if n & 0xF_FFFF == 0 {
            self.options.check()?;
        }
        let origin = match self.origin {
            Some(o) => o,
            None if p.iter().all(|c| c.is_finite()) => *self.origin.insert(p),
            None => [0.0; 3],
        };
        self.points.push([0, 1, 2].map(|k| (p[k] - origin[k]) as f32));
        Ok(n as u32)
    }

    pub fn group(&mut self, name: &str) -> u32 {
        if let Some(&g) = self.group_numbers.get(name) {
            return g;
        }
        if self.group_names.len() >= MAX_GROUPS {
            return NONE;
        }
        let g = self.group_names.len() as u32;
        self.group_names.push(scan::label(name.as_bytes()));
        self.group_numbers.insert(name.to_owned(), g);
        g
    }

    /// Nodes may be added to the file later, so they are not checked here.
    pub fn add_element(&mut self, element: Element, nodes: &[u32], group: u32) -> Result<()> {
        let n = self.elements.len();
        if n >= self.options.max_items || self.nodes.len() + nodes.len() > self.options.max_items.saturating_mul(10).min(NONE as usize - 1) {
            return Err(TOO_LARGE.into());
        }
        if n & 0xF_FFFF == 0 {
            self.options.check()?;
        }
        let complete = match element.nodes() {
            Some(expected) => nodes.len() >= expected,
            None => true,
        };
        if complete {
            self.elements.push(element);
            self.nodes.extend_from_slice(&nodes[..element.nodes().unwrap_or(nodes.len())]);
        } else {
            self.elements.push(Element::Unknown);
        }
        self.ends.push(self.nodes.len() as u32);
        self.groups.push(group);
        Ok(())
    }

    pub fn nodes_of(&self, element: usize) -> &[u32] {
        let start = if element == 0 { 0 } else { self.ends[element - 1] };
        &self.nodes[start as usize..self.ends[element] as usize]
    }
}
