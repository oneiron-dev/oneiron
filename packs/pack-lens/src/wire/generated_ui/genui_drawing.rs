//! A closed SVG import language. Neither an XML document nor CSS reaches the
//! renderer. IDs are local to the drawing; references must resolve there.
use crate::wire::bounds::LensLimits;
use crate::wire::validate::validate_lens_token;
use crate::{Error, Result, keys};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    pub label: String,
    pub nodes: Vec<DrawingNode>,
    #[serde(default)]
    pub motion: Vec<Motion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingNode {
    pub parent: Option<usize>,
    pub id: Option<String>,
    pub shape: Shape,
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub stroke_width: Option<f64>,
    pub dash_offset: Option<f64>,
    pub opacity: Option<f64>,
    #[serde(default)]
    pub transform: Vec<Transform>,
    pub clip: Option<String>,
    pub filter: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Shape {
    Svg {
        size: Option<[f64; 2]>,
        view_box: Option<[f64; 4]>,
    },
    Group,
    Defs,
    ClipPath,
    Path(String),
    Rect([f64; 4]),
    Circle([f64; 3]),
    Ellipse([f64; 4]),
    Line([f64; 4]),
    Polyline(Vec<f64>),
    Polygon(Vec<f64>),
    Text {
        at: [f64; 2],
        text: String,
    },
    LinearGradient([f64; 4]),
    RadialGradient([f64; 3]),
    Stop {
        offset: f64,
        color: Paint,
    },
    Filter,
    Blur(f64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Paint {
    None,
    Token(String),
    Srgb([u8; 3]),
    Local(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Transform {
    Matrix([f64; 6]),
    Translate(f64, f64),
    Scale(f64, f64),
    Rotate(f64, f64, f64),
    SkewX(f64),
    SkewY(f64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub node: usize,
    pub seconds: f64,
    pub frames: Keyframes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Keyframes {
    Transform(Vec<Vec<Transform>>),
    Opacity(Vec<f64>),
    DashOffset(Vec<f64>),
    Fill(Vec<Paint>),
    Stroke(Vec<Paint>),
    Path(Vec<String>),
}

fn reject(what: impl std::fmt::Display) -> Error {
    Error::InvalidConfig(format!(
        "unsupported SVG: {what}; use an authorized labeled island or poster"
    ))
}

fn token(name: &str) -> Result<()> {
    validate_lens_token("local name", name).map_err(|_| reject(format!("invalid name {name}")))
}

fn reference(text: &str) -> Result<String> {
    let local = text
        .strip_prefix("url(#")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(|| reject(format!("external url() {text}")))?;
    token(local)?;
    Ok(local.to_owned())
}

fn paint(text: &str) -> Result<Paint> {
    if text == "none" {
        return Ok(Paint::None);
    }
    if let Some(name) = text.strip_prefix("token:") {
        token(name)?;
        return Ok(Paint::Token(name.into()));
    }
    if text.starts_with("url(") {
        return reference(text).map(Paint::Local);
    }
    if let Some(rgb) = text.strip_prefix('#')
        && matches!(rgb.len(), 3 | 6)
        && rgb.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let n = rgb.len() / 3;
        let bytes = std::array::from_fn(|i| {
            u8::from_str_radix(&rgb[i * n..i * n + n], 16).unwrap() * if n == 1 { 17 } else { 1 }
        });
        return Ok(Paint::Srgb(bytes));
    }
    Err(reject(format!("paint {text}")))
}

fn number(s: &str) -> Result<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| reject(format!("invalid number {s}")))
}
fn numbers(s: &str) -> Result<Vec<f64>> {
    if s.trim().starts_with(',')
        || s.trim().ends_with(',')
        || s.split(',').any(|p| p.trim().is_empty())
    {
        return Err(reject("number list"));
    }
    s.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|s| !s.is_empty())
        .map(number)
        .collect()
}

fn transforms(mut text: &str) -> Result<Vec<Transform>> {
    let mut out = Vec::new();
    while !text.trim().is_empty() {
        let (name, tail) = text
            .trim()
            .split_once('(')
            .ok_or_else(|| reject("invalid transform"))?;
        let (args, rest) = tail
            .split_once(')')
            .ok_or_else(|| reject("invalid transform"))?;
        let args = numbers(args).map_err(|_| reject("invalid transform"))?;
        out.push(match (name.trim(), args.as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => Transform::Matrix([*a, *b, *c, *d, *e, *f]),
            ("translate", [x]) => Transform::Translate(*x, 0.),
            ("translate", [x, y]) => Transform::Translate(*x, *y),
            ("scale", [x]) => Transform::Scale(*x, *x),
            ("scale", [x, y]) => Transform::Scale(*x, *y),
            ("rotate", [a]) => Transform::Rotate(*a, 0., 0.),
            ("rotate", [a, x, y]) => Transform::Rotate(*a, *x, *y),
            ("skewX", [a]) => Transform::SkewX(*a),
            ("skewY", [a]) => Transform::SkewY(*a),
            _ => return Err(reject(format!("invalid transform {name}"))),
        });
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) && !rest.starts_with(',') {
            return Err(reject("missing transform separator"));
        }
        text = rest.trim_start();
        if let Some(tail) = text.strip_prefix(',') {
            if tail.trim().is_empty() {
                return Err(reject("trailing transform separator"));
            }
            text = tail;
        }
    }
    if out.is_empty() {
        return Err(reject("empty transform"));
    }
    Ok(out)
}

/// Validate the path command grammar, retaining relative vs absolute and
/// implicit repetitions for morph compatibility.
fn path_signature(mut data: &str) -> Result<Vec<(char, usize)>> {
    let mut signature = Vec::new();
    data = data.trim();
    if !data.starts_with(['M', 'm']) {
        return Err(reject("path must start with moveto"));
    }
    while let Some(command) = data.chars().next() {
        let arity = match command.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'S' | 'Q' => 4,
            'C' => 6,
            'A' => 7,
            'Z' => 0,
            _ => return Err(reject("path command")),
        };
        data = &data[1..];
        let end = data
            .find(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
            .unwrap_or(data.len());
        let chunk = data[..end].trim();
        let values = if chunk.is_empty() {
            Vec::new()
        } else {
            numbers(chunk)?
        };
        if (arity == 0 && !values.is_empty())
            || (arity != 0 && (values.is_empty() || values.len() % arity != 0))
        {
            return Err(reject("path command arity"));
        }
        if arity == 7
            && values.chunks_exact(7).any(|a| {
                a[0] < 0. || a[1] < 0. || ![0., 1.].contains(&a[3]) || ![0., 1.].contains(&a[4])
            })
        {
            return Err(reject("invalid arc"));
        }
        signature.push((command, values.len()));
        data = &data[end..];
    }
    Ok(signature)
}

/// Small, fail-closed XML subset: quoted attributes, no entities, DTDs,
/// processing instructions, scripting, stylesheets or foreign namespaces.
struct Attrs<'a>(BTreeMap<&'a str, &'a str>);
impl<'a> Attrs<'a> {
    fn parse(mut input: &'a str) -> Result<Self> {
        let mut fields = BTreeMap::new();
        while !input.trim().is_empty() {
            let (key, rest) = input
                .trim_start()
                .split_once('=')
                .ok_or_else(|| reject(input))?;
            let key = key.trim_end();
            if key.to_ascii_lowercase().starts_with("on")
                || matches!(key, "href" | "xlink:href" | "style")
            {
                return Err(reject(format!("attribute {key}")));
            }
            let rest = rest.trim_start();
            let quote = rest
                .chars()
                .next()
                .filter(|c| matches!(c, '\'' | '"'))
                .ok_or_else(|| reject(key))?;
            let (value, tail) = rest[1..].split_once(quote).ok_or_else(|| reject(key))?;
            if (!tail.is_empty() && !tail.starts_with(char::is_whitespace))
                || value.contains(['&', '<'])
                || fields.insert(key, value).is_some()
            {
                return Err(reject(key));
            }
            input = tail;
        }
        Ok(Self(fields))
    }
    fn take(&mut self, key: &str) -> Option<&'a str> {
        self.0.remove(key)
    }
    fn need(&mut self, key: &str) -> Result<&'a str> {
        self.take(key)
            .ok_or_else(|| reject(format!("missing {key}")))
    }
    fn num(&mut self, key: &str) -> Result<f64> {
        number(self.need(key)?)
    }
    fn optional(&mut self, key: &str) -> Result<Option<f64>> {
        self.take(key).map(number).transpose()
    }
    fn length(&mut self, key: &str, default: f64) -> Result<f64> {
        match self.take(key) {
            Some(s) if s.ends_with('%') => Ok(number(&s[..s.len() - 1])? / 100.),
            Some(s) => number(s),
            None => Ok(default),
        }
    }
    fn position(&mut self) -> Result<[f64; 2]> {
        Ok([
            self.optional("x")?.unwrap_or_default(),
            self.optional("y")?.unwrap_or_default(),
        ])
    }
    fn line(&mut self, x2: f64) -> Result<[f64; 4]> {
        Ok([
            self.length("x1", 0.)?,
            self.length("y1", 0.)?,
            self.length("x2", x2)?,
            self.length("y2", 0.)?,
        ])
    }
    fn shape(&mut self, tag: &str) -> Result<Shape> {
        Ok(match tag {
            "svg" => {
                if self
                    .take("xmlns")
                    .is_some_and(|ns| ns != "http://www.w3.org/2000/svg")
                {
                    return Err(reject("foreign namespace"));
                }
                if self
                    .take("xmlns:xlink")
                    .is_some_and(|ns| ns != "http://www.w3.org/1999/xlink")
                {
                    return Err(reject("foreign xlink namespace"));
                }
                let size = self
                    .optional("width")?
                    .map(|w| self.num("height").map(|h| [w, h]))
                    .transpose()?;
                let view_box = self
                    .take("viewBox")
                    .map(|s| numbers(s)?.try_into().map_err(|_| reject("viewBox")))
                    .transpose()?;
                Shape::Svg { size, view_box }
            }
            "g" => Shape::Group,
            "defs" => Shape::Defs,
            "clipPath" => Shape::ClipPath,
            "path" => Shape::Path(self.need("d")?.into()),
            "rect" => {
                let [x, y] = self.position()?;
                Shape::Rect([x, y, self.num("width")?, self.num("height")?])
            }
            "line" => Shape::Line([
                self.optional("x1")?.unwrap_or_default(),
                self.optional("y1")?.unwrap_or_default(),
                self.optional("x2")?.unwrap_or_default(),
                self.optional("y2")?.unwrap_or_default(),
            ]),
            "circle" => Shape::Circle([
                self.optional("cx")?.unwrap_or_default(),
                self.optional("cy")?.unwrap_or_default(),
                self.num("r")?,
            ]),
            "ellipse" => Shape::Ellipse([
                self.optional("cx")?.unwrap_or_default(),
                self.optional("cy")?.unwrap_or_default(),
                self.num("rx")?,
                self.num("ry")?,
            ]),
            "polyline" => Shape::Polyline(numbers(self.need("points")?)?),
            "polygon" => Shape::Polygon(numbers(self.need("points")?)?),
            "text" => Shape::Text {
                at: self.position()?,
                text: String::new(),
            },
            "linearGradient" => Shape::LinearGradient(self.line(1.)?),
            "radialGradient" => Shape::RadialGradient([
                self.length("cx", 0.5)?,
                self.length("cy", 0.5)?,
                self.length("r", 0.5)?,
            ]),
            "stop" => Shape::Stop {
                offset: self.length("offset", 0.)?,
                color: paint(self.need("stop-color")?)?,
            },
            "filter" => Shape::Filter,
            "feGaussianBlur" => Shape::Blur(self.num("stdDeviation")?),
            _ => return Err(reject(format!("element {tag}"))),
        })
    }
    fn node(&mut self, tag: &str, parent: Option<usize>) -> Result<DrawingNode> {
        Ok(DrawingNode {
            parent,
            id: self.take("id").map(String::from),
            shape: self.shape(tag)?,
            fill: self.take("fill").map(paint).transpose()?,
            stroke: self.take("stroke").map(paint).transpose()?,
            stroke_width: self.optional("stroke-width")?,
            dash_offset: self.optional("stroke-dashoffset")?,
            opacity: self.optional("opacity")?,
            transform: self
                .take("transform")
                .map(transforms)
                .transpose()?
                .unwrap_or_default(),
            clip: self.take("clip-path").map(reference).transpose()?,
            filter: self.take("filter").map(reference).transpose()?,
        })
    }
    fn animation(&mut self, node: usize, tag: &str) -> Result<Motion> {
        let property = self.need("attributeName")?;
        let dur = self.need("dur")?;
        let seconds = if let Some(ms) = dur.strip_suffix("ms") {
            number(ms)? / 1000.
        } else {
            number(dur.strip_suffix('s').unwrap_or(dur))?
        };
        let values = match self.take("values") {
            Some(s) => s.split(';').map(str::trim).collect(),
            None => vec![self.need("from")?, self.need("to")?],
        };
        if tag == "animateTransform" && property != "transform" {
            return Err(reject("animateTransform property"));
        }
        let frames = match property {
            "transform" => {
                let kind = if tag == "animateTransform" {
                    Some(self.need("type")?)
                } else {
                    None
                };
                Keyframes::Transform(
                    values
                        .iter()
                        .map(|s| match kind {
                            None => transforms(s),
                            Some(k) => transforms(&format!("{k}({s})")),
                        })
                        .collect::<Result<_>>()?,
                )
            }
            "opacity" => Keyframes::Opacity(values.into_iter().map(number).collect::<Result<_>>()?),
            "stroke-dashoffset" => {
                Keyframes::DashOffset(values.into_iter().map(number).collect::<Result<_>>()?)
            }
            "fill" => Keyframes::Fill(values.into_iter().map(paint).collect::<Result<_>>()?),
            "stroke" => Keyframes::Stroke(values.into_iter().map(paint).collect::<Result<_>>()?),
            "d" => Keyframes::Path(values.into_iter().map(String::from).collect()),
            _ => return Err(reject(format!("animation of {property}"))),
        };
        Ok(Motion {
            node,
            seconds,
            frames,
        })
    }
}

fn budget(key: core_pack_api::base::register::Name, max: usize, actual: usize) -> Result<()> {
    crate::wire::bounds::within(key, max, actual).map_err(|why| reject(why.why))
}

/// Import one labeled drawing. Node IDs and references are never looked up
/// outside this value, including when two drawings use the same gradient name.
pub fn lower_svg_to_drawing(mut svg: &str, label: &str, limits: &LensLimits) -> Result<Drawing> {
    let mut drawing = Drawing {
        label: label.to_owned(),
        nodes: Vec::new(),
        motion: Vec::new(),
    };
    let mut open: Vec<(&str, usize)> = Vec::new();
    while !svg.trim().is_empty() {
        let (text, tail) = svg
            .split_once('<')
            .ok_or_else(|| reject("unclosed element"))?;
        let (element, rest) = tail.split_once('>').ok_or_else(|| reject("unclosed tag"))?;
        svg = rest;
        let parent = open.last().map(|t| t.1);
        if let Some(Shape::Text { text: content, .. }) = parent.map(|i| &mut drawing.nodes[i].shape)
        {
            if text.contains('&') {
                return Err(reject("entity in text"));
            }
            content.push_str(text);
        } else if !text.trim().is_empty() {
            return Err(reject("text outside text element"));
        }
        if let Some(end) = element.strip_prefix('/') {
            if open.pop().map(|t| t.0) != Some(end.trim()) {
                return Err(reject(format!("unmatched {end}")));
            }
            continue;
        }
        let tag = element.strip_suffix('/').unwrap_or(element);
        let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let mut attrs = Attrs::parse(attrs)?;
        budget(
            keys::DRAWING_NODES_MAX,
            limits.drawing_nodes_max,
            drawing.nodes.len() + drawing.motion.len() + 1,
        )?;
        if matches!(name, "animate" | "animateTransform") {
            let node = parent.ok_or_else(|| reject("animation without target"))?;
            drawing.motion.push(attrs.animation(node, name)?);
            if !element.ends_with('/') {
                svg = svg
                    .trim_start()
                    .strip_prefix(&format!("</{name}>"))
                    .ok_or_else(|| reject("nonempty animation"))?;
            }
        } else {
            let index = drawing.nodes.len();
            drawing.nodes.push(attrs.node(name, parent)?);
            if !element.ends_with('/') {
                open.push((name, index));
            }
        }
        if let Some(key) = attrs.0.keys().next() {
            return Err(reject(format!("attribute {key}")));
        }
    }
    if !open.is_empty() {
        return Err(reject("unclosed SVG"));
    }
    drawing.validate(limits)?;
    Ok(drawing)
}

impl Drawing {
    pub fn reduced_motion(&self) -> Self {
        Self {
            label: self.label.clone(),
            nodes: self.nodes.clone(),
            motion: Vec::new(),
        }
    }

    /// The same checks run on direct catalog data, including a patched drawing.
    pub fn validate(&self, limits: &LensLimits) -> Result<()> {
        if self.label.trim().is_empty() || self.nodes.is_empty() {
            return Err(reject("missing label or geometry"));
        }
        budget(
            keys::DRAWING_NODES_MAX,
            limits.drawing_nodes_max,
            self.nodes.len() + self.motion.len(),
        )?;
        let mut ids = BTreeMap::new();
        let mut clips = BTreeSet::<&String>::new();
        let mut filter_refs = BTreeSet::<&String>::new();
        let mut in_resource = Vec::with_capacity(self.nodes.len());
        let mut filters = 0;
        let mut bytes = 0usize;
        let mut path = |d: &str| {
            bytes = bytes.saturating_add(d.len());
            budget(
                keys::DRAWING_PATH_BYTES_MAX,
                limits.drawing_path_bytes_max,
                bytes,
            )?;
            path_signature(d)
        };
        let mut colors = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            if (index == 0) != matches!(node.shape, Shape::Svg { .. })
                || (index == 0) != node.parent.is_none()
                || node.parent.is_some_and(|p| p >= index)
            {
                return Err(reject("invalid SVG root or parent"));
            }
            let parent = node.parent.map(|p| &self.nodes[p].shape);
            let compatible = match parent {
                None => true,
                Some(Shape::LinearGradient(_) | Shape::RadialGradient(_)) => {
                    matches!(node.shape, Shape::Stop { .. })
                }
                Some(Shape::Filter) => matches!(node.shape, Shape::Blur(_)),
                Some(Shape::Svg { .. } | Shape::Defs | Shape::Group | Shape::ClipPath) => {
                    !matches!(node.shape, Shape::Stop { .. } | Shape::Blur(_))
                }
                _ => false,
            };
            if !compatible {
                return Err(reject("child incompatible with parent shape"));
            }
            let resource = matches!(node.shape, Shape::ClipPath | Shape::Filter)
                || node.parent.is_some_and(|p| in_resource[p]);
            if resource && (node.clip.is_some() || node.filter.is_some()) {
                return Err(reject("nested clip or filter reference"));
            }
            in_resource.push(resource);
            if let Some(id) = &node.id {
                token(id)?;
                if ids.insert(id, &node.shape).is_some() {
                    return Err(reject(format!("id collision {id}")));
                }
            }
            colors.extend(node.fill.iter().chain(&node.stroke));
            clips.extend(&node.clip);
            filter_refs.extend(&node.filter);
            if node.opacity.is_some_and(|v| !(0.0..=1.0).contains(&v))
                || node.stroke_width.is_some_and(|v| v < 0.)
            {
                return Err(reject("opacity or stroke width"));
            }
            match &node.shape {
                Shape::Svg { size, view_box }
                    if size.is_some_and(|[w, h]| w <= 0. || h <= 0.)
                        || view_box.is_some_and(|[_, _, w, h]| w <= 0. || h <= 0.) =>
                {
                    return Err(reject("invalid viewport"));
                }
                Shape::Rect([_, _, w, h]) | Shape::Ellipse([_, _, w, h]) if *w < 0. || *h < 0. => {
                    return Err(reject("negative extent"));
                }
                Shape::Circle([_, _, r]) | Shape::RadialGradient([_, _, r]) | Shape::Blur(r)
                    if *r < 0. =>
                {
                    return Err(reject("negative radius"));
                }
                Shape::Path(d) => {
                    path(d)?;
                }
                Shape::Polygon(p) if p.len() < 6 => return Err(reject("polygon points")),
                Shape::Polyline(p) | Shape::Polygon(p) if p.len() < 4 || p.len() % 2 != 0 => {
                    return Err(reject("points"));
                }
                Shape::Filter | Shape::Blur(_) => filters += 1,
                Shape::Stop { offset, color } => {
                    if !(0.0..=1.0).contains(offset) {
                        return Err(reject("stop offset"));
                    }
                    if matches!(color, Paint::Local(_)) {
                        return Err(reject("gradient stop requires a color"));
                    }
                    colors.push(color);
                }
                _ => {}
            }
        }
        budget(
            keys::DRAWING_FILTERS_MAX,
            limits.drawing_filters_max,
            filters,
        )?;
        for motion in &self.motion {
            let node = self
                .nodes
                .get(motion.node)
                .ok_or_else(|| reject("animation target"))?;
            let count = match &motion.frames {
                Keyframes::Opacity(v) if v.iter().all(|x| (0.0..=1.0).contains(x)) => v.len(),
                Keyframes::DashOffset(v) => v.len(),
                Keyframes::Transform(v) if v.iter().all(|v| !v.is_empty()) => v.len(),
                Keyframes::Fill(v) | Keyframes::Stroke(v) => {
                    colors.extend(v);
                    v.len()
                }
                Keyframes::Path(v) => {
                    let Shape::Path(base) = &node.shape else {
                        return Err(reject("morph requires a path"));
                    };
                    let structure = path_signature(base)?;
                    for d in v {
                        if path(d)? != structure {
                            return Err(reject("unequal path structure"));
                        }
                    }
                    v.len()
                }
                _ => return Err(reject("invalid keyframes")),
            };
            if !motion.seconds.is_finite() || motion.seconds <= 0. || count < 2 {
                return Err(reject("animation duration or keyframe count"));
            }
        }
        for color in colors {
            match color {
                Paint::Local(id)
                    if !matches!(
                        ids.get(id),
                        Some(Shape::LinearGradient(_) | Shape::RadialGradient(_))
                    ) =>
                {
                    return Err(reject(format!("unresolved local gradient {id}")));
                }
                Paint::Token(name) => token(name)?,
                _ => {}
            }
        }
        if clips
            .iter()
            .any(|id| !matches!(ids.get(*id), Some(Shape::ClipPath)))
        {
            return Err(reject("unresolved local clipPath"));
        }
        if filter_refs
            .iter()
            .any(|id| !matches!(ids.get(*id), Some(Shape::Filter)))
        {
            return Err(reject("unresolved local filter"));
        }
        Ok(())
    }
}

// The stock schema and the native checks use the same wire limits.
pub(super) const DIAGRAM_GROUPS_MAX: usize = 24;
pub(super) const DIAGRAM_NODES_MAX: usize = 64;
pub(super) const DIAGRAM_EDGES_MAX: usize = 128;
pub(super) const DIAGRAM_LABEL_MAX: usize = 160;
pub(super) const DIAGRAM_DETAIL_MAX: usize = 1024;

fn diagram_label(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= DIAGRAM_LABEL_MAX)
}

fn diagram_ids(items: &[Value]) -> Option<BTreeSet<&str>> {
    let mut ids = BTreeSet::new();
    for item in items {
        if !ids.insert(item["id"].as_str()?) {
            return None;
        }
    }
    Some(ids)
}

fn diagram_reference(value: &Value, ids: &BTreeSet<&str>) -> bool {
    value.as_str().is_some_and(|id| ids.contains(id))
}

fn valid_diagram_node(node: &Value, groups: &BTreeSet<&str>) -> bool {
    node.get("groupId")
        .is_none_or(|id| diagram_reference(id, groups))
        && diagram_label(&node["label"])
        && ["sublabel", "badge", "metric"]
            .into_iter()
            .all(|key| node.get(key).is_none_or(diagram_label))
        && node.get("detail").is_none_or(|detail| {
            detail
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.chars().count() <= DIAGRAM_DETAIL_MAX)
        })
}

fn valid_architecture_diagram(props: &Value) -> bool {
    let (Some(groups), Some(nodes), Some(edges)) = (
        props["groups"].as_array(),
        props["nodes"].as_array(),
        props["edges"].as_array(),
    ) else {
        return false;
    };
    if groups.len() > DIAGRAM_GROUPS_MAX
        || !(1..=DIAGRAM_NODES_MAX).contains(&nodes.len())
        || edges.len() > DIAGRAM_EDGES_MAX
    {
        return false;
    }
    let (Some(group_ids), Some(node_ids)) = (diagram_ids(groups), diagram_ids(nodes)) else {
        return false;
    };
    diagram_label(&props["title"])
        && props.get("subtitle").is_none_or(diagram_label)
        && groups.iter().all(|group| {
            diagram_label(&group["label"]) && group.get("subtitle").is_none_or(diagram_label)
        })
        && nodes
            .iter()
            .all(|node| valid_diagram_node(node, &group_ids))
        && edges.iter().all(|edge| {
            diagram_reference(&edge["from"], &node_ids)
                && diagram_reference(&edge["to"], &node_ids)
                && edge.get("label").is_none_or(diagram_label)
        })
}

pub(super) fn valid_native_data(name: &str, props: &Value, limits: &LensLimits) -> bool {
    if name == "Chart" {
        return true;
    }
    if name == "architecture_diagram" {
        return valid_architecture_diagram(props);
    }
    Drawing::deserialize(&props["drawing"]).is_ok_and(|drawing| {
        props["label"] == drawing.label
            && (name != "Motion" || !drawing.motion.is_empty())
            && drawing.validate(limits).is_ok()
    })
}
