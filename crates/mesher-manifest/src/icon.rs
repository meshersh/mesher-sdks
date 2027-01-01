// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! What an icon may hold before a host draws it: a PNG or an SVG, at most
//! [`ICON_MAX_BYTES`], with nothing in it but the picture.
//!
//! A PNG is walked chunk by chunk: every CRC must match, the image must be
//! [`ICON_MIN_SIDE`] to [`ICON_MAX_SIDE`] pixels a side, and only the chunks
//! that draw it are allowed, each once and at the size its fields take (no
//! text, EXIF, ICC profiles or animation; the pixels last, and nothing
//! after `IEND`). An SVG must be plain XML (no DTD, entities or CDATA)
//! made of shapes, paths, gradients, groups and text, with every reference
//! (`href`, `url()`) pointing at an `#id` inside the icon: no scripts, event
//! handlers, `<style>`, `class`, `<foreignObject>`, images or external
//! links. Its `style` sets only presentation properties, its values call
//! only CSS functions that load nothing, and with what each `<use>` and
//! `url(#id)` draws again it draws a bounded number of elements. It reads
//! the same to an HTML parser as to an XML one, so a host may also draw
//! it inline.

use std::fmt;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

/// The most bytes an icon may have, decoded.
pub const ICON_MAX_BYTES: usize = 64 * 1024;

/// The fewest pixels a side of a PNG icon may have.
pub const ICON_MIN_SIDE: u32 = 16;

/// The most pixels a side of a PNG icon may have.
pub const ICON_MAX_SIDE: u32 = 1024;

/// The MIME type of a PNG icon.
pub const PNG_MIME_TYPE: &str = "image/png";

/// The MIME type of an SVG icon.
pub const SVG_MIME_TYPE: &str = "image/svg+xml";

/// The most XML nodes an SVG icon may have.
const SVG_MAX_NODES: u32 = 4096;

/// What [`check_icon`] found an icon to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFormat {
    /// A PNG of this many pixels.
    Png {
        /// Its width.
        width: u32,
        /// Its height.
        height: u32,
    },
    /// An SVG.
    Svg,
}

impl IconFormat {
    /// Its MIME type.
    #[must_use]
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png { .. } => PNG_MIME_TYPE,
            Self::Svg => SVG_MIME_TYPE,
        }
    }
}

/// Why an icon was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidIcon(String);

impl InvalidIcon {
    /// Why an icon was refused, for a check this module does not make,
    /// such as a host's decoding of its pixels.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for InvalidIcon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InvalidIcon {}

/// A decoded `data:` URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataUri {
    /// Its MIME type, lowercase, without parameters.
    pub mime_type: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The MIME type `value` names, lowercase, without parameters:
/// `image/svg+xml` for `Image/SVG+XML; charset=utf-8`.
#[must_use]
pub fn mime_essence(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// Decodes a `data:` URI, base64 or percent-encoded.
///
/// # Errors
///
/// When `src` is not a `data:` URI, its data holds a raw `#`, its base64
/// does not decode, or it holds more than [`ICON_MAX_BYTES`].
pub fn decode_data_uri(src: &str) -> Result<DataUri, InvalidIcon> {
    let rest = src
        .get(..5)
        .filter(|scheme| scheme.eq_ignore_ascii_case("data:"))
        .map(|_| &src[5..])
        .ok_or_else(|| InvalidIcon::new("not a data: URI"))?;
    let (meta, body) = rest
        .split_once(',')
        .ok_or_else(|| InvalidIcon::new("a data: URI needs a comma before its data"))?;
    // Percent-encoding at most triples a byte, and base64 adds a third.
    if body.len() > ICON_MAX_BYTES * 3 {
        return Err(too_big());
    }
    // A browser reads a raw `#` as the start of a fragment and draws only
    // what comes before it.
    if body.contains('#') {
        return Err(InvalidIcon::new(
            "a data: URI's data may not hold a raw # (write it %23)",
        ));
    }
    // As browsers read it: base64 only when it is the last parameter.
    let (media_type, base64) = match meta.rsplit_once(';') {
        Some((media_type, last)) if last.trim().eq_ignore_ascii_case("base64") => {
            (media_type, true)
        }
        _ => (meta, false),
    };
    let mime_type = mime_essence(media_type);
    let decoded: Vec<u8> = percent_encoding::percent_decode_str(body).collect();
    let bytes = if base64 {
        let text: Vec<u8> = decoded
            .into_iter()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        BASE64
            .decode(text)
            .map_err(|err| InvalidIcon::new(format!("its base64 does not decode: {err}")))?
    } else {
        decoded
    };
    if bytes.len() > ICON_MAX_BYTES {
        return Err(too_big());
    }
    Ok(DataUri { mime_type, bytes })
}

/// Standard base64, with or without padding, as `data:` URIs carry it.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

fn too_big() -> InvalidIcon {
    InvalidIcon::new(format!(
        "an icon may have at most {} KiB",
        ICON_MAX_BYTES / 1024
    ))
}

/// Checks that `bytes` are a safe icon of MIME type `mime_type`: a PNG or
/// an SVG, under the rules in this module's documentation.
///
/// # Errors
///
/// Says what is wrong with the icon.
pub fn check_icon(mime_type: &str, bytes: &[u8]) -> Result<IconFormat, InvalidIcon> {
    if bytes.len() > ICON_MAX_BYTES {
        return Err(too_big());
    }
    match mime_essence(mime_type).as_str() {
        PNG_MIME_TYPE => png::check(bytes),
        SVG_MIME_TYPE => svg::check(bytes).map(|()| IconFormat::Svg),
        other => Err(InvalidIcon::new(format!(
            "an icon must be {PNG_MIME_TYPE} or {SVG_MIME_TYPE}, not {other:?}"
        ))),
    }
}

/// Decodes the `data:` URI `src` and checks it with [`check_icon`]. When
/// the icon also declares a `mimeType`, it must be the URI's.
///
/// # Errors
///
/// Says what is wrong with the icon.
pub fn check_data_icon(
    src: &str,
    declared: Option<&str>,
) -> Result<(IconFormat, DataUri), InvalidIcon> {
    let uri = decode_data_uri(src)?;
    if let Some(declared) = declared.map(mime_essence)
        && declared != uri.mime_type
    {
        return Err(InvalidIcon::new(format!(
            "mimeType {declared:?} is not the data: URI's {:?}",
            uri.mime_type
        )));
    }
    Ok((check_icon(&uri.mime_type, &uri.bytes)?, uri))
}

mod png {
    use super::{ICON_MAX_SIDE, ICON_MIN_SIDE, IconFormat, InvalidIcon};

    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

    pub(super) fn check(bytes: &[u8]) -> Result<IconFormat, InvalidIcon> {
        let rest = bytes
            .strip_prefix(&SIGNATURE)
            .ok_or_else(|| InvalidIcon::new("not a PNG: its signature is wrong"))?;
        let (kind, data, mut rest) = chunk(rest)?;
        if kind != *b"IHDR" {
            return Err(InvalidIcon::new("a PNG must start with its IHDR chunk"));
        }
        let (width, height, color) = header(data)?;
        // The chunks seen before the pixels, each at most once.
        let mut seen = vec![kind];
        // Whether an IDAT chunk was seen, and whether one held any bytes.
        let (mut in_pixels, mut pixels) = (false, false);
        let mut palette = 0;
        loop {
            let (kind, data, next) = chunk(rest)?;
            rest = next;
            let name = String::from_utf8_lossy(&kind);
            match &kind {
                b"IDAT" => {
                    in_pixels = true;
                    pixels |= !data.is_empty();
                }
                b"IEND" if !rest.is_empty() || !data.is_empty() => {
                    return Err(InvalidIcon::new("a PNG may hold nothing in or after IEND"));
                }
                b"IEND" if !pixels => {
                    return Err(InvalidIcon::new("a PNG needs an IDAT chunk with pixels"));
                }
                b"IEND" => return Ok(IconFormat::Png { width, height }),
                // Every other chunk an icon may hold comes before the pixels.
                _ if in_pixels => {
                    return Err(InvalidIcon::new(format!(
                        "a PNG's IDAT chunks must come together, last before IEND, not \
                         followed by {name}"
                    )));
                }
                _ if seen.contains(&kind) => {
                    return Err(InvalidIcon::new(format!("a PNG may hold one {name} chunk")));
                }
                kind => match drawing_chunk(*kind, data.len(), color, palette) {
                    Some(true) => {}
                    Some(false) => {
                        return Err(InvalidIcon::new(format!(
                            "the PNG {name} chunk is malformed"
                        )));
                    }
                    None => {
                        return Err(InvalidIcon::new(format!(
                            "a PNG icon may not hold a {name} chunk (strip it, e.g. oxipng \
                             --strip all)"
                        )));
                    }
                },
            }
            if kind == *b"PLTE" {
                palette = data.len() / 3;
            }
            seen.push(kind);
        }
    }

    /// Whether a chunk of type `kind`, `len` bytes long, is the right size
    /// for an image of colour type `color` with `palette` colours; `None`
    /// when it is not one of the chunks that only say how to draw the
    /// pixels. Each holds a few fixed-size fields, so none can carry data.
    fn drawing_chunk(kind: [u8; 4], len: usize, color: u8, palette: usize) -> Option<bool> {
        Some(match &kind {
            b"PLTE" => {
                matches!(color, 2 | 3 | 6) && len.is_multiple_of(3) && (3..=768).contains(&len)
            }
            b"tRNS" => match color {
                0 => len == 2,
                2 => len == 6,
                3 => (1..=palette).contains(&len),
                _ => false,
            },
            b"bKGD" => {
                len == match color {
                    3 => 1,
                    0 | 4 => 2,
                    _ => 6,
                }
            }
            b"sBIT" => (1..=4).contains(&len),
            b"sRGB" => len == 1,
            b"gAMA" => len == 4,
            b"pHYs" => len == 9,
            b"cHRM" => len == 32,
            _ => return None,
        })
    }

    /// A chunk's type, its data and what follows it.
    type Chunk<'a> = ([u8; 4], &'a [u8], &'a [u8]);

    /// The chunk at the start of `bytes`.
    fn chunk(bytes: &[u8]) -> Result<Chunk<'_>, InvalidIcon> {
        let truncated = || InvalidIcon::new("a PNG chunk is cut short");
        let (head, rest) = bytes.split_first_chunk::<8>().ok_or_else(truncated)?;
        let (len, kind) = head.split_at(4);
        // Too long for this machine is too long for the bytes it has.
        let len = usize::try_from(u32::from_be_bytes(len.try_into().expect("4 bytes")))
            .unwrap_or(usize::MAX);
        if rest.len() < len.saturating_add(4) {
            return Err(truncated());
        }
        let (data, rest) = rest.split_at(len);
        let (crc, rest) = rest.split_at(4);
        let kind: [u8; 4] = kind.try_into().expect("4 bytes");
        if crc32(&[&kind, data]) != u32::from_be_bytes(crc.try_into().expect("4 bytes")) {
            return Err(InvalidIcon::new(format!(
                "the PNG chunk {} has a wrong CRC",
                String::from_utf8_lossy(&kind)
            )));
        }
        Ok((kind, data, rest))
    }

    /// The width, height and colour type an `IHDR` chunk gives, once its
    /// fields check.
    fn header(data: &[u8]) -> Result<(u32, u32, u8), InvalidIcon> {
        let &[
            w0,
            w1,
            w2,
            w3,
            h0,
            h1,
            h2,
            h3,
            depth,
            color,
            0,
            0,
            interlace,
        ] = data
        else {
            return Err(InvalidIcon::new("the PNG IHDR chunk is malformed"));
        };
        let (width, height) = (
            u32::from_be_bytes([w0, w1, w2, w3]),
            u32::from_be_bytes([h0, h1, h2, h3]),
        );
        let depth_ok = match color {
            0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
            3 => matches!(depth, 1 | 2 | 4 | 8),
            2 | 4 | 6 => matches!(depth, 8 | 16),
            _ => false,
        };
        if !depth_ok || interlace > 1 {
            return Err(InvalidIcon::new("the PNG IHDR chunk is malformed"));
        }
        let sides = ICON_MIN_SIDE..=ICON_MAX_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(InvalidIcon::new(format!(
                "a PNG icon must be {ICON_MIN_SIDE} to {ICON_MAX_SIDE} pixels a side, \
                 not {width}x{height}"
            )));
        }
        Ok((width, height, color))
    }

    const CRC_TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut n = 0;
        while n < 256 {
            #[allow(clippy::cast_possible_truncation)]
            let mut c = n as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[n] = c;
            n += 1;
        }
        table
    };

    /// The CRC-32 PNG uses, over `parts` in order.
    pub(super) fn crc32(parts: &[&[u8]]) -> u32 {
        !parts.iter().flat_map(|part| part.iter()).fold(!0, |c, &b| {
            CRC_TABLE[usize::from(c.to_le_bytes()[0] ^ b)] ^ (c >> 8)
        })
    }
}

mod svg {
    use roxmltree::{Document, Node, NodeType, ParsingOptions};

    use std::collections::{HashMap, HashSet};

    use super::{InvalidIcon, SVG_MAX_NODES};

    /// The most elements an icon may draw, counting what each `<use>` and
    /// `url(#id)` draws again: past it, a few nested `<use>` would draw
    /// billions of shapes.
    const SVG_MAX_DRAWN: u64 = 16 * SVG_MAX_NODES as u64;

    /// The CSS functions a value may call, sorted, lowercase. Not
    /// `image-set()`, `image()`, `cross-fade()` or `src()`: each loads an
    /// image from a plain string.
    pub(super) const FUNCTIONS: [&str; 12] = [
        "calc",
        "hsl",
        "hsla",
        "matrix",
        "rgb",
        "rgba",
        "rotate",
        "scale",
        "skewx",
        "skewy",
        "translate",
        "url",
    ];

    const SVG_NS: &str = "http://www.w3.org/2000/svg";
    const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

    /// The elements an icon may use, sorted.
    pub(super) const ELEMENTS: [&str; 21] = [
        "circle",
        "clipPath",
        "defs",
        "desc",
        "ellipse",
        "g",
        "line",
        "linearGradient",
        "mask",
        "path",
        "polygon",
        "polyline",
        "radialGradient",
        "rect",
        "stop",
        "svg",
        "symbol",
        "text",
        "title",
        "tspan",
        "use",
    ];

    /// The elements that may hold text.
    const TEXT_ELEMENTS: [&str; 4] = ["desc", "text", "title", "tspan"];

    /// The attributes (without a namespace) an icon may use, sorted. A
    /// `style` attribute may set those of them that are CSS properties.
    /// Not `class`: with no `<style>` it draws nothing, and an icon drawn
    /// inline in a page would take on that page's classes (`fixed
    /// inset-0`).
    pub(super) const ATTRIBUTES: [&str; 72] = [
        "aria-hidden",
        "aria-label",
        "baseProfile",
        "clip-path",
        "clip-rule",
        "clipPathUnits",
        "color",
        "cx",
        "cy",
        "d",
        "display",
        "dominant-baseline",
        "dx",
        "dy",
        "fill",
        "fill-opacity",
        "fill-rule",
        "focusable",
        "font-family",
        "font-size",
        "font-style",
        "font-weight",
        "fr",
        "fx",
        "fy",
        "gradientTransform",
        "gradientUnits",
        "height",
        "href",
        "id",
        "letter-spacing",
        "mask",
        "maskContentUnits",
        "maskUnits",
        "offset",
        "opacity",
        "overflow",
        "paint-order",
        "pathLength",
        "points",
        "preserveAspectRatio",
        "r",
        "role",
        "rx",
        "ry",
        "shape-rendering",
        "spreadMethod",
        "stop-color",
        "stop-opacity",
        "stroke",
        "stroke-dasharray",
        "stroke-dashoffset",
        "stroke-linecap",
        "stroke-linejoin",
        "stroke-miterlimit",
        "stroke-opacity",
        "stroke-width",
        "style",
        "text-anchor",
        "text-rendering",
        "transform",
        "vector-effect",
        "version",
        "viewBox",
        "visibility",
        "width",
        "x",
        "x1",
        "x2",
        "y",
        "y1",
        "y2",
    ];

    pub(super) fn check(bytes: &[u8]) -> Result<(), InvalidIcon> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| InvalidIcon::new("an SVG icon must be UTF-8"))?;
        let options = ParsingOptions {
            allow_dtd: false,
            nodes_limit: SVG_MAX_NODES,
            ..ParsingOptions::default()
        };
        // A host may put the icon's text into a page as HTML, whose parser
        // reads CDATA in <title> and some comments otherwise than XML does
        // (`<title><![CDATA[><img onerror=…>]]>`, `<!--><img onerror=…>-->`).
        if text.contains("<![CDATA[") {
            return Err(InvalidIcon::new("an SVG icon may not hold CDATA sections"));
        }
        let doc = Document::parse_with_options(text, options)
            .map_err(|err| InvalidIcon::new(format!("not a plain XML SVG: {err}")))?;
        let root = doc.root_element();
        if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(SVG_NS) {
            return Err(InvalidIcon::new(format!(
                "an SVG icon's root must be <svg xmlns=\"{SVG_NS}\">"
            )));
        }
        doc.root().descendants().try_for_each(node)?;
        drawn(&doc)
    }

    fn node(node: Node<'_, '_>) -> Result<(), InvalidIcon> {
        match node.node_type() {
            NodeType::Comment if node.text().unwrap_or_default().contains('>') => Err(
                InvalidIcon::new("an SVG icon's comments may not hold \">\""),
            ),
            NodeType::Root | NodeType::Comment => Ok(()),
            NodeType::PI => Err(InvalidIcon::new(
                "an SVG icon may not hold processing instructions",
            )),
            NodeType::Text => {
                let in_text = node
                    .parent_element()
                    .is_some_and(|parent| TEXT_ELEMENTS.contains(&parent.tag_name().name()));
                if in_text || node.text().unwrap_or_default().trim().is_empty() {
                    Ok(())
                } else {
                    Err(InvalidIcon::new(
                        "an SVG icon may hold text only in <text>, <tspan>, <title> or <desc>",
                    ))
                }
            }
            NodeType::Element => element(node),
        }
    }

    fn element(node: Node<'_, '_>) -> Result<(), InvalidIcon> {
        let tag = node.tag_name();
        if tag.namespace() != Some(SVG_NS) || ELEMENTS.binary_search(&tag.name()).is_err() {
            return Err(InvalidIcon::new(format!(
                "an SVG icon may not use <{}>",
                tag.name()
            )));
        }
        for attribute in node.attributes() {
            let name = attribute.name();
            let allowed = match attribute.namespace() {
                None => ATTRIBUTES.binary_search(&name).is_ok(),
                Some(XLINK_NS) => name == "href",
                Some(_) => false,
            };
            if !allowed {
                return Err(InvalidIcon::new(format!(
                    "an SVG icon may not use the attribute {name} (on <{}>)",
                    tag.name()
                )));
            }
            value(name, attribute.value())?;
        }
        Ok(())
    }

    /// Checks that an attribute value points nowhere outside the icon.
    fn value(name: &str, value: &str) -> Result<(), InvalidIcon> {
        if name == "href" {
            return if is_local(value.trim()) {
                Ok(())
            } else {
                Err(InvalidIcon::new(
                    "an SVG icon's href must point to an #id inside it",
                ))
            };
        }
        // Words for people, never read as CSS or a URL.
        if name == "aria-label" {
            return Ok(());
        }
        let squeezed: String = value
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        let banned = ["javascript:", "data:", "@import", "\\"]
            .into_iter()
            .find(|banned| squeezed.contains(banned));
        if let Some(banned) = banned {
            return Err(InvalidIcon::new(format!(
                "an SVG icon's {name} may not contain {banned:?}"
            )));
        }
        if name == "style" {
            let property = squeezed
                .split(';')
                .filter(|declaration| !declaration.is_empty())
                .map(|declaration| declaration.split_once(':').map_or("", |(name, _)| name))
                .find(|property| ATTRIBUTES.binary_search(property).is_err());
            if let Some(property) = property {
                return Err(InvalidIcon::new(format!(
                    "an SVG icon's style may not set {property:?}"
                )));
            }
        }
        for (at, _) in squeezed.match_indices('(') {
            let before = &squeezed[..at];
            let function = &before[before
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .map_or(0, |end| end + 1)..];
            if FUNCTIONS.binary_search(&function).is_err() {
                return Err(InvalidIcon::new(format!(
                    "an SVG icon's {name} may not call {function}()"
                )));
            }
            if function == "url"
                && !squeezed[at + 1..]
                    .trim_start_matches(['\'', '"'])
                    .starts_with('#')
            {
                return Err(InvalidIcon::new(format!(
                    "an SVG icon's {name} may use url() only for an #id inside it"
                )));
            }
        }
        Ok(())
    }

    /// The ids an element's attributes point at: `href="#id"` and
    /// `url(#id)`.
    fn references(node: Node<'_, '_>) -> Vec<String> {
        let mut ids = Vec::new();
        for attribute in node.attributes() {
            let value: String = attribute
                .value()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            if attribute.name() == "href" {
                ids.extend(value.strip_prefix('#').map(str::to_owned));
                continue;
            }
            let lower = value.to_ascii_lowercase();
            for (at, _) in lower.match_indices("url(") {
                let id = value[at + 4..]
                    .trim_start_matches(['\'', '"'])
                    .trim_start_matches('#');
                let end = id.find(['\'', '"', ')']).unwrap_or(id.len());
                ids.push(id[..end].to_owned());
            }
        }
        ids
    }

    /// What drawing `node` draws: its child elements and what it points at.
    fn next<'a, 'input>(
        node: Node<'a, 'input>,
        by_id: &HashMap<&str, Node<'a, 'input>>,
    ) -> Vec<Node<'a, 'input>> {
        let mut next: Vec<_> = node.children().filter(Node::is_element).collect();
        next.extend(
            references(node)
                .iter()
                .filter_map(|id| by_id.get(id.as_str()).copied()),
        );
        next
    }

    /// Checks that the icon draws at most [`SVG_MAX_DRAWN`] elements, each
    /// `<use>` and `url(#id)` drawing what it points at again, and that no
    /// reference leads back to itself.
    fn drawn(doc: &Document<'_>) -> Result<(), InvalidIcon> {
        let elements: Vec<Node<'_, '_>> = doc.descendants().filter(Node::is_element).collect();
        let mut by_id = HashMap::new();
        for element in &elements {
            if let Some(id) = element.attribute("id") {
                by_id.entry(id).or_insert(*element);
            }
        }
        let mut drawn: HashMap<_, u64> = HashMap::new();
        let mut open = HashSet::new();
        let mut stack = vec![(doc.root_element(), false)];
        while let Some((node, children_done)) = stack.pop() {
            if children_done {
                let total = next(node, &by_id).iter().fold(1, |total: u64, child| {
                    total.saturating_add(drawn[&child.id()])
                });
                if total > SVG_MAX_DRAWN {
                    return Err(InvalidIcon::new(format!(
                        "an SVG icon may draw at most {SVG_MAX_DRAWN} elements, counting \
                         what each <use> and url(#id) draws again"
                    )));
                }
                open.remove(&node.id());
                drawn.insert(node.id(), total);
            } else if !drawn.contains_key(&node.id()) {
                // Popped again before it is done: something it draws draws it.
                if !open.insert(node.id()) {
                    return Err(InvalidIcon::new(
                        "an SVG icon's references may not lead back to themselves",
                    ));
                }
                stack.push((node, true));
                stack.extend(next(node, &by_id).into_iter().map(|child| (child, false)));
            }
        }
        Ok(())
    }

    /// Whether `target` is `#id`.
    fn is_local(target: &str) -> bool {
        target.strip_prefix('#').is_some_and(|id| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        })
    }
}

#[cfg(test)]
#[path = "icon_tests.rs"]
mod tests;
