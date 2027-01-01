// Copyright 2027 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

use base64::engine::general_purpose::STANDARD;

use super::*;

/// One PNG chunk with its length and CRC.
fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(data.len()).unwrap().to_be_bytes().to_vec();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&png::crc32(&[&kind, data]).to_be_bytes());
    out
}

fn ihdr(width: u32, height: u32, depth: u8, color: u8, interlace: u8) -> Vec<u8> {
    let mut data = width.to_be_bytes().to_vec();
    data.extend_from_slice(&height.to_be_bytes());
    data.extend_from_slice(&[depth, color, 0, 0, interlace]);
    chunk(*b"IHDR", &data)
}

/// A PNG made of `chunks` after the signature.
fn png_of(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for chunk in chunks {
        out.extend_from_slice(chunk);
    }
    out
}

/// A `width`x`height` RGBA PNG with `extra` chunks before its pixels.
fn png(width: u32, height: u32, extra: &[Vec<u8>]) -> Vec<u8> {
    let mut chunks = vec![ihdr(width, height, 8, 6, 0)];
    chunks.extend_from_slice(extra);
    chunks.push(chunk(*b"IDAT", b"pixels"));
    chunks.push(chunk(*b"IEND", b""));
    png_of(&chunks)
}

fn png_error(bytes: &[u8]) -> String {
    check_icon(PNG_MIME_TYPE, bytes).unwrap_err().to_string()
}

const SIMPLE_ICON: &str = r##"<svg role="img" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><title>Anthropic</title><path fill="#191919" d="M17.3 3.5h-3.6L20.3 20.4H24Z"/></svg>"##;

fn svg(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24">{body}</svg>"#
    )
}

fn svg_error(text: &str) -> String {
    check_icon(SVG_MIME_TYPE, text.as_bytes())
        .unwrap_err()
        .to_string()
}

#[test]
fn crc32_is_the_png_one() {
    assert_eq!(png::crc32(&[b"1234", b"56789"]), 0xCBF4_3926);
    assert_eq!(png::crc32(&[]), 0);
}

#[test]
fn a_clean_png_passes() {
    let drawing = [
        chunk(*b"PLTE", b"abc"),
        chunk(*b"gAMA", &[0; 4]),
        chunk(*b"cHRM", &[0; 32]),
        chunk(*b"sRGB", &[0]),
        chunk(*b"pHYs", &[0; 9]),
        chunk(*b"bKGD", &[0; 6]),
        chunk(*b"sBIT", &[8; 4]),
    ];
    assert_eq!(
        check_icon("image/PNG", &png(96, 48, &drawing)),
        Ok(IconFormat::Png {
            width: 96,
            height: 48
        })
    );
    for (width, height) in [(16, 16), (1024, 1024)] {
        assert!(check_icon(PNG_MIME_TYPE, &png(width, height, &[])).is_ok());
    }
    for (depth, color) in [(1, 0), (16, 0), (8, 2), (4, 3), (16, 4), (16, 6)] {
        let bytes = png_of(&[
            ihdr(32, 32, depth, color, 1),
            chunk(*b"IDAT", b"x"),
            chunk(*b"IEND", b""),
        ]);
        assert!(check_icon(PNG_MIME_TYPE, &bytes).is_ok(), "{depth} {color}");
    }
    // tRNS and bKGD take the size the colour type gives them.
    for (color, extra) in [
        (0, [chunk(*b"tRNS", &[0; 2]), chunk(*b"bKGD", &[0; 2])]),
        (2, [chunk(*b"tRNS", &[0; 6]), chunk(*b"bKGD", &[0; 6])]),
        (3, [chunk(*b"PLTE", &[0; 6]), chunk(*b"tRNS", &[0; 2])]),
        (3, [chunk(*b"PLTE", &[0; 768]), chunk(*b"bKGD", &[0])]),
        (4, [chunk(*b"bKGD", &[0; 2]), chunk(*b"sBIT", &[8; 2])]),
    ] {
        assert!(
            check_icon(PNG_MIME_TYPE, &png_colored(color, &extra)).is_ok(),
            "{color}"
        );
    }
}

/// A 32x32 PNG of colour type `color` with `extra` chunks before its pixels.
fn png_colored(color: u8, extra: &[Vec<u8>]) -> Vec<u8> {
    let mut chunks = vec![ihdr(32, 32, 8, color, 0)];
    chunks.extend_from_slice(extra);
    chunks.extend([chunk(*b"IDAT", b"pixels"), chunk_end()]);
    png_of(&chunks)
}

#[test]
fn a_png_drawing_chunk_carries_no_data() {
    let malformed = |name: &str| format!("the PNG {name} chunk is malformed");
    let payload = [0x41; 1000];
    for kind in [
        b"gAMA", b"cHRM", b"sRGB", b"pHYs", b"bKGD", b"sBIT", b"tRNS", b"PLTE",
    ] {
        let name = String::from_utf8_lossy(kind);
        let padded = png_colored(3, &[chunk(*b"PLTE", &[0; 6]), chunk(*kind, &payload)]);
        let expected = if kind == b"PLTE" {
            "a PNG may hold one PLTE chunk".to_owned()
        } else {
            malformed(&name)
        };
        assert_eq!(png_error(&padded), expected, "{name}");
    }
    for (color, extra, name) in [
        (
            3,
            vec![chunk(*b"PLTE", &[0; 6]), chunk(*b"tRNS", &[0; 3])],
            "tRNS",
        ),
        (
            3,
            vec![chunk(*b"tRNS", &[0; 1]), chunk(*b"PLTE", &[0; 6])],
            "tRNS",
        ),
        (6, vec![chunk(*b"tRNS", &[0; 6])], "tRNS"),
        (4, vec![chunk(*b"tRNS", &[0; 2])], "tRNS"),
        (0, vec![chunk(*b"tRNS", &[0; 6])], "tRNS"),
        (2, vec![chunk(*b"tRNS", &[0; 2])], "tRNS"),
        (0, vec![chunk(*b"PLTE", &[0; 3])], "PLTE"),
        (4, vec![chunk(*b"PLTE", &[0; 3])], "PLTE"),
        (3, vec![chunk(*b"PLTE", b"")], "PLTE"),
        (3, vec![chunk(*b"PLTE", &[0; 771])], "PLTE"),
        (3, vec![chunk(*b"PLTE", &[0; 4])], "PLTE"),
        (
            3,
            vec![chunk(*b"PLTE", &[0; 3]), chunk(*b"bKGD", &[0; 2])],
            "bKGD",
        ),
        (0, vec![chunk(*b"bKGD", &[0; 1])], "bKGD"),
        (2, vec![chunk(*b"bKGD", &[0; 2])], "bKGD"),
        (6, vec![chunk(*b"sBIT", b"")], "sBIT"),
        (6, vec![chunk(*b"sBIT", &[0; 5])], "sBIT"),
        (6, vec![chunk(*b"sRGB", b"")], "sRGB"),
        (6, vec![chunk(*b"gAMA", &[0; 3])], "gAMA"),
        (6, vec![chunk(*b"pHYs", &[0; 8])], "pHYs"),
        (6, vec![chunk(*b"cHRM", &[0; 31])], "cHRM"),
    ] {
        assert_eq!(
            png_error(&png_colored(color, &extra)),
            malformed(name),
            "{color} {name}"
        );
    }
    let twice = png_colored(6, &[chunk(*b"gAMA", &[0; 4]), chunk(*b"gAMA", &[0; 4])]);
    assert_eq!(png_error(&twice), "a PNG may hold one gAMA chunk");
}

#[test]
fn a_png_keeps_its_pixels_last() {
    let pixels_then = |kind: &[u8; 4], data: &[u8]| {
        png_of(&[
            ihdr(32, 32, 8, 6, 0),
            chunk(*b"IDAT", b"x"),
            chunk(*kind, data),
            chunk(*b"IDAT", b"y"),
            chunk_end(),
        ])
    };
    for (kind, data) in [(b"gAMA", &[0; 4][..]), (b"PLTE", &[0; 3][..])] {
        let name = String::from_utf8_lossy(kind);
        assert_eq!(
            png_error(&pixels_then(kind, data)),
            format!(
                "a PNG's IDAT chunks must come together, last before IEND, not followed by {name}"
            )
        );
    }
    let split = png_of(&[
        ihdr(32, 32, 8, 6, 0),
        chunk(*b"IDAT", b"x"),
        chunk(*b"IDAT", b""),
        chunk(*b"IDAT", b"y"),
        chunk_end(),
    ]);
    assert!(check_icon(PNG_MIME_TYPE, &split).is_ok());
    let empty = png_of(&[ihdr(32, 32, 8, 6, 0), chunk(*b"IDAT", b""), chunk_end()]);
    assert_eq!(png_error(&empty), "a PNG needs an IDAT chunk with pixels");
    let full_end = png_of(&[
        ihdr(32, 32, 8, 6, 0),
        chunk(*b"IDAT", b"x"),
        chunk(*b"IEND", b"hi"),
    ]);
    assert_eq!(
        png_error(&full_end),
        "a PNG may hold nothing in or after IEND"
    );
    let two_headers = png_of(&[
        ihdr(32, 32, 8, 6, 0),
        ihdr(32, 32, 8, 6, 0),
        chunk(*b"IDAT", b"x"),
        chunk_end(),
    ]);
    assert_eq!(png_error(&two_headers), "a PNG may hold one IHDR chunk");
}

#[test]
fn a_png_with_hidden_data_is_refused() {
    for kind in [
        b"tEXt", b"zTXt", b"iTXt", b"eXIf", b"iCCP", b"acTL", b"fcTL", b"zzZZ",
    ] {
        let message = png_error(&png(32, 32, &[chunk(*kind, b"hello")]));
        let name = String::from_utf8_lossy(kind);
        assert!(message.contains(&format!("a {name} chunk")), "{message}");
    }
    let mut polyglot = png(32, 32, &[]);
    polyglot.extend_from_slice(b"<script>alert(1)</script>");
    assert_eq!(
        png_error(&polyglot),
        "a PNG may hold nothing in or after IEND"
    );
}

#[test]
fn a_broken_png_is_refused() {
    assert_eq!(png_error(b"GIF89a"), "not a PNG: its signature is wrong");
    let idat_first = png_of(&[chunk(*b"IDAT", b""), chunk(*b"IEND", b"")]);
    assert_eq!(
        png_error(&idat_first),
        "a PNG must start with its IHDR chunk"
    );
    let no_pixels = png_of(&[ihdr(32, 32, 8, 6, 0), chunk(*b"IEND", b"")]);
    assert_eq!(
        png_error(&no_pixels),
        "a PNG needs an IDAT chunk with pixels"
    );
    let no_end = png_of(&[ihdr(32, 32, 8, 6, 0), chunk(*b"IDAT", b"")]);
    assert_eq!(png_error(&no_end), "a PNG chunk is cut short");
    let mut cut = png(32, 32, &[]);
    cut.truncate(cut.len() - 2);
    assert_eq!(png_error(&cut), "a PNG chunk is cut short");
    let mut huge = png_of(&[ihdr(32, 32, 8, 6, 0)]);
    huge.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, b'I', b'D', b'A', b'T']);
    assert_eq!(png_error(&huge), "a PNG chunk is cut short");
    let mut bad_crc = png(32, 32, &[]);
    let at = bad_crc.len() - 13;
    bad_crc[at] ^= 1;
    assert_eq!(png_error(&bad_crc), "the PNG chunk IDAT has a wrong CRC");
}

#[test]
fn a_png_header_is_checked() {
    let malformed = "the PNG IHDR chunk is malformed";
    let header = |chunk: Vec<u8>| png_error(&png_of(&[chunk, chunk_end()]));
    assert_eq!(header(chunk(*b"IHDR", &[0; 12])), malformed);
    for (depth, color, interlace) in [(3, 0, 0), (4, 2, 0), (16, 3, 0), (8, 5, 0), (8, 6, 2)] {
        assert_eq!(header(ihdr(32, 32, depth, color, interlace)), malformed);
    }
    let mut compressed = ihdr(32, 32, 8, 6, 0)[8..21].to_vec();
    compressed[10] = 1;
    assert_eq!(header(chunk(*b"IHDR", &compressed)), malformed);
    for (width, height) in [(15, 32), (32, 1025), (0, 0)] {
        assert_eq!(
            header(ihdr(width, height, 8, 6, 0)),
            format!("a PNG icon must be 16 to 1024 pixels a side, not {width}x{height}")
        );
    }
}

fn chunk_end() -> Vec<u8> {
    chunk(*b"IEND", b"")
}

#[test]
fn a_plain_svg_passes() {
    assert_eq!(
        check_icon("image/svg+xml; charset=utf-8", SIMPLE_ICON.as_bytes()),
        Ok(IconFormat::Svg)
    );
    let rich = svg(concat!(
        r#"<!-- a comment --><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">"#,
        r##"<stop offset="0" stop-color="#fff"/></linearGradient>"##,
        r#"<clipPath id="c"><rect width="24" height="24" rx="4"/></clipPath>"#,
        r#"<symbol id="s"><circle cx="12" cy="12" r="4"/></symbol></defs>"#,
        r#"<g clip-path="url(#c)" style="fill: url('#g'); opacity: .5">"#,
        r##"<use href="#s"/><use xlink:href="#s" x="2"/><text x="1" y="20">Ab<tspan>c</tspan></text>"##,
        r#"<polygon points="0,0 1,1 2,0"/><desc>An icon</desc></g>"#,
    ));
    assert_eq!(
        check_icon(SVG_MIME_TYPE, rich.as_bytes()),
        Ok(IconFormat::Svg)
    );
}

#[test]
fn an_svg_that_runs_or_loads_anything_is_refused() {
    let cases = [
        (svg("<script>alert(1)</script>"), "may not use <script>"),
        (
            svg(r#"<foreignObject><div xmlns="http://www.w3.org/1999/xhtml"/></foreignObject>"#),
            "may not use <foreignObject>",
        ),
        (svg("<style>path{fill:red}</style>"), "may not use <style>"),
        (svg(r##"<image href="#a"/>"##), "may not use <image>"),
        (svg(r##"<a href="#a"/>"##), "may not use <a>"),
        (
            svg(r#"<animate attributeName="x"/>"#),
            "may not use <animate>",
        ),
        (
            svg(r#"<path onclick="alert(1)" d="M0 0"/>"#),
            "the attribute onclick (on <path>)",
        ),
        (
            svg(r#"<use href="https://evil.example/x.svg#a"/>"#),
            "href must point to an #id inside it",
        ),
        (
            svg(r#"<use xlink:href="javascript:alert(1)"/>"#),
            "href must point",
        ),
        (svg(r##"<use href="#"/>"##), "href must point"),
        (svg(r##"<use href="#a b"/>"##), "href must point"),
        (
            svg(r#"<path fill="url(https://evil.example/f)" d="M0 0"/>"#),
            "fill may use url() only for an #id inside it",
        ),
        (
            svg(r#"<g style="fill: URL( 'http://x' )"/>"#),
            "style may use url() only",
        ),
        (
            svg(r#"<g style="@import 'x.css'"/>"#),
            r#"style may not contain "@import""#,
        ),
        (
            svg(r#"<g style="x: expression (alert(1))"/>"#),
            "expression(",
        ),
        (
            svg(r#"<g style="fill: u\72l(x)"/>"#),
            r#"may not contain "\\""#,
        ),
        (
            svg(r#"<g fill="java&#10;script:x"/>"#),
            r#"fill may not contain "javascript:""#,
        ),
        (svg(r#"<g stroke="data:text/html,x"/>"#), r#""data:""#),
        (
            svg(r#"<path xmlns:inkscape="urn:i" inkscape:label="x" d="M0 0"/>"#),
            "the attribute label",
        ),
        (
            svg(r#"<sodipodi:namedview xmlns:sodipodi="urn:s"/>"#),
            "may not use <namedview>",
        ),
        (svg(r#"<g xml:space="preserve"/>"#), "the attribute space"),
        (svg("<g>hello</g>"), "text only in <text>"),
        (svg("<?php echo 1 ?>"), "processing instructions"),
        (
            r#"<html xmlns="http://www.w3.org/2000/svg"/>"#.to_owned(),
            "root must be <svg",
        ),
        ("<svg/>".to_owned(), "root must be <svg"),
        (
            r#"<!DOCTYPE svg [<!ENTITY x "y">]><svg xmlns="http://www.w3.org/2000/svg">&x;</svg>"#
                .to_owned(),
            "not a plain XML SVG",
        ),
        ("<svg".to_owned(), "not a plain XML SVG"),
        (svg(&"<g/>".repeat(5000)), "not a plain XML SVG"),
    ];
    for (text, expected) in cases {
        let message = svg_error(&text);
        assert!(message.contains(expected), "{text}: {message}");
    }
    let latin1 = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><title>\xe9</title></svg>";
    assert_eq!(
        check_icon(SVG_MIME_TYPE, latin1).unwrap_err().to_string(),
        "an SVG icon must be UTF-8"
    );
}

#[test]
fn the_allowlists_are_sorted_for_binary_search() {
    assert!(svg::ELEMENTS.is_sorted());
    assert!(svg::ATTRIBUTES.is_sorted());
}

#[test]
fn only_png_and_svg_of_a_bounded_size_pass() {
    assert_eq!(
        check_icon("image/jpeg", b"x").unwrap_err().to_string(),
        r#"an icon must be image/png or image/svg+xml, not "image/jpeg""#
    );
    let big = vec![b' '; ICON_MAX_BYTES + 1];
    assert_eq!(
        check_icon(SVG_MIME_TYPE, &big).unwrap_err().to_string(),
        "an icon may have at most 64 KiB"
    );
}

#[test]
fn formats_name_their_mime_type() {
    assert_eq!(IconFormat::Svg.mime_type(), "image/svg+xml");
    let png = IconFormat::Png {
        width: 1,
        height: 1,
    };
    assert_eq!(png.mime_type(), "image/png");
    let err: Box<dyn std::error::Error> = Box::new(InvalidIcon::new("x"));
    assert_eq!(err.to_string(), "x");
}

#[test]
fn mime_essence_drops_parameters_and_case() {
    assert_eq!(
        mime_essence(" Image/SVG+XML ; charset=utf-8"),
        "image/svg+xml"
    );
    assert_eq!(mime_essence(""), "");
}

#[test]
fn data_uris_decode() {
    let png = png(32, 32, &[]);
    let base64 = format!("data:image/png;base64,{}", STANDARD.encode(&png));
    assert_eq!(
        decode_data_uri(&base64),
        Ok(DataUri {
            mime_type: "image/png".into(),
            bytes: png.clone()
        })
    );
    let spaced = format!(
        "DATA:Image/PNG;charset=x;BASE64,{}",
        STANDARD.encode(&png).replace('A', "A\n")
    );
    assert_eq!(decode_data_uri(&spaced).unwrap().bytes, png);
    let unpadded = decode_data_uri("data:image/svg+xml;base64,PHN2Zy8").unwrap();
    assert_eq!(unpadded.bytes, b"<svg/");
    let percent = decode_data_uri("data:image/svg+xml,%3Csvg%2F%3E").unwrap();
    assert_eq!(percent.bytes, b"<svg/>");
    assert_eq!(decode_data_uri("data:,").unwrap().mime_type, "");
}

#[test]
fn bad_data_uris_are_refused() {
    let error = |src: &str| decode_data_uri(src).unwrap_err().to_string();
    assert_eq!(error("https://example.com/i.png"), "not a data: URI");
    assert_eq!(error("dat"), "not a data: URI");
    assert_eq!(
        error("data:image/png;base64"),
        "a data: URI needs a comma before its data"
    );
    assert!(error("data:image/png;base64,***").starts_with("its base64 does not decode"));
    let long = format!("data:image/svg+xml,{}", "a".repeat(ICON_MAX_BYTES * 3 + 1));
    assert_eq!(error(&long), "an icon may have at most 64 KiB");
    let decoded = format!(
        "data:image/svg+xml,{}",
        "%20".repeat(ICON_MAX_BYTES / 3 + 1)
    );
    assert!(decode_data_uri(&decoded).is_ok());
    let over = format!("data:image/svg+xml,{}", "a".repeat(ICON_MAX_BYTES + 1));
    assert_eq!(error(&over), "an icon may have at most 64 KiB");
}

#[test]
fn data_icons_are_decoded_and_checked() {
    let src = format!("data:image/svg+xml;base64,{}", STANDARD.encode(SIMPLE_ICON));
    assert_eq!(
        check_data_icon(&src, Some("image/svg+xml")).unwrap(),
        (
            IconFormat::Svg,
            DataUri {
                mime_type: SVG_MIME_TYPE.into(),
                bytes: SIMPLE_ICON.as_bytes().to_vec()
            }
        )
    );
    assert!(check_data_icon(&src, None).is_ok());
    assert_eq!(
        check_data_icon(&src, Some("image/png"))
            .unwrap_err()
            .to_string(),
        r#"mimeType "image/png" is not the data: URI's "image/svg+xml""#
    );
    assert!(
        check_data_icon("data:image/svg+xml,<svg/>", None)
            .unwrap_err()
            .to_string()
            .contains("root must be")
    );
    assert_eq!(
        check_data_icon("x", None).unwrap_err().to_string(),
        "not a data: URI"
    );
}

/// `<use>` ten times over `levels` levels: 10^`levels` paths drawn.
fn use_bomb(levels: u32) -> String {
    use std::fmt::Write as _;
    let mut body = String::from(r#"<defs><path id="a0" d="M0 0h1"/>"#);
    for level in 1..=levels {
        write!(body, r#"<g id="a{level}">"#).unwrap();
        for _ in 0..10 {
            write!(body, r##"<use href="#a{}"/>"##, level - 1).unwrap();
        }
        body.push_str("</g>");
    }
    write!(body, r##"</defs><use href="#a{levels}"/>"##).unwrap();
    svg(&body)
}

#[test]
fn an_svg_draws_a_bounded_number_of_elements() {
    use std::fmt::Write as _;
    let limit = "may draw at most 65536 elements";
    assert!(check_icon(SVG_MIME_TYPE, use_bomb(3).as_bytes()).is_ok());
    assert!(svg_error(&use_bomb(5)).contains(limit));
    assert!(svg_error(&use_bomb(11)).contains(limit));
    // The same through masks and gradients: url(#id) draws what it names.
    let mut masks = String::from(r#"<defs><rect id="r0" width="1" height="1"/>"#);
    for level in 1..=6 {
        write!(masks, r#"<mask id="m{level}">"#).unwrap();
        for _ in 0..10 {
            write!(masks, r##"<use href="#r{}"/>"##, level - 1).unwrap();
        }
        write!(
            masks,
            r#"</mask><rect id="r{level}" style="mask: url( '#m{level}' )" width="1" height="1"/>"#
        )
        .unwrap();
    }
    masks.push_str(r##"</defs><use href="#r6"/>"##);
    assert!(svg_error(&svg(&masks)).contains(limit));
    // A shared gradient and clip path cost what they draw, once per use.
    let shared = svg(&format!(
        r#"<defs><linearGradient id="g"><stop offset="0"/></linearGradient><clipPath id="c"><rect width="1" height="1"/></clipPath></defs>{}"#,
        r#"<path fill="url(#g)" clip-path="url(&quot;#c&quot;)" d="M0 0"/>"#.repeat(500)
    ));
    assert_eq!(
        check_icon(SVG_MIME_TYPE, shared.as_bytes()),
        Ok(IconFormat::Svg)
    );
    // An id that names nothing draws nothing.
    assert!(check_icon(SVG_MIME_TYPE, svg(r##"<use href="#none"/>"##).as_bytes()).is_ok());
}

#[test]
fn an_svg_reference_never_leads_back_to_itself() {
    let cycle = "references may not lead back to themselves";
    for body in [
        r##"<g id="a"><use href="#a"/></g>"##,
        r##"<use id="a" xlink:href="#a"/>"##,
        r##"<defs><g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g></defs>"##,
        r##"<linearGradient id="a" href="#a"/>"##,
        r#"<mask id="m"><rect mask="url(#m)" width="1" height="1"/></mask>"#,
    ] {
        assert!(svg_error(&svg(body)).contains(cycle), "{body}");
    }
    // The first element with an id is the one a reference names.
    let twice = svg(r##"<path id="a" d="M0 0"/><g id="a"><use href="#a"/></g>"##);
    assert!(check_icon(SVG_MIME_TYPE, twice.as_bytes()).is_ok());
}

#[test]
fn an_svg_calls_only_css_functions_that_load_nothing() {
    for (body, function) in [
        (
            r#"<g style="mask: image-set('https://evil.example/p.png' 1x)"/>"#,
            "image-set",
        ),
        (
            r#"<g style="mask: -webkit-image-set('https://evil.example/p.png' 1x)"/>"#,
            "-webkit-image-set",
        ),
        (
            r#"<g style="mask: image('https://evil.example/p.png')"/>"#,
            "image",
        ),
        (
            r#"<g style="mask: cross-fade('https://evil.example/p.png' 50%)"/>"#,
            "cross-fade",
        ),
        (r#"<g mask="src('https://evil.example/p.png')"/>"#, "src"),
        (r#"<g fill="var(--x)"/>"#, "var"),
        (
            r#"<g style="opacity: expression (alert(1))"/>"#,
            "expression",
        ),
        (r#"<g fill="(x)"/>"#, ""),
    ] {
        let message = svg_error(&svg(body));
        assert!(
            message.contains(&format!("may not call {function}()")),
            "{body}: {message}"
        );
    }
    let colours = svg(concat!(
        r#"<g fill="RGB(1 2 3)" stroke="hsla(1, 2%, 3%, .5)" style="stroke-width: calc(1 + 1)" "#,
        r#"transform="translate(1 2) rotate(3) scale(2) skewX(1) skewY(1) matrix(1 0 0 1 0 0)">"#,
        r#"<path fill="rgba(0,0,0,.1)" stroke="hsl(1 2% 3%)" d="M0 0"/></g>"#,
    ));
    assert_eq!(
        check_icon(SVG_MIME_TYPE, colours.as_bytes()),
        Ok(IconFormat::Svg)
    );
    assert!(svg::FUNCTIONS.is_sorted());
}

#[test]
fn an_svg_style_sets_only_presentation_properties() {
    for (style, property) in [
        ("position: fixed; inset: 0; z-index: 9999", "position"),
        ("fill: red; cursor: pointer", "cursor"),
        ("mask-image: none", "mask-image"),
        ("fill red", ""),
    ] {
        let message = svg_error(&svg(&format!(r#"<g style="{style}"/>"#)));
        assert!(
            message.contains(&format!("style may not set {property:?}")),
            "{style}: {message}"
        );
    }
    let plain = svg(r#"<g style=" fill : #000 ; Stroke-Width: 2; ;opacity:.5"/>"#);
    assert_eq!(
        check_icon(SVG_MIME_TYPE, plain.as_bytes()),
        Ok(IconFormat::Svg)
    );
}

#[test]
fn an_svg_reads_the_same_as_html() {
    for (body, expected) in [
        (
            "<title><![CDATA[x><img src=x onerror=alert(1)>]]></title>",
            "may not hold CDATA",
        ),
        ("<text><![CDATA[a]]></text>", "may not hold CDATA"),
        (
            "<!--><img src=x onerror=alert(1)>-->",
            r#"comments may not hold ">""#,
        ),
        ("<!--->x-->", r#"comments may not hold ">""#),
        (r#"<g class="fixed inset-0"/>"#, "the attribute class"),
    ] {
        let message = svg_error(&svg(body));
        assert!(message.contains(expected), "{body}: {message}");
    }
    let comment = svg("<!-- Generator: an editor, version 1 - export -->");
    assert_eq!(
        check_icon(SVG_MIME_TYPE, comment.as_bytes()),
        Ok(IconFormat::Svg)
    );
}

#[test]
fn an_svg_aria_label_is_only_words() {
    let label = svg(r#"<g aria-label="Upload data: files (javascript: too)"/>"#);
    assert_eq!(
        check_icon(SVG_MIME_TYPE, label.as_bytes()),
        Ok(IconFormat::Svg)
    );
}

#[test]
fn a_data_uri_reads_as_a_browser_reads_it() {
    assert_eq!(
        decode_data_uri("data:image/svg+xml,<svg fill='#000'/>")
            .unwrap_err()
            .to_string(),
        "a data: URI's data may not hold a raw # (write it %23)"
    );
    let encoded = decode_data_uri("data:image/svg+xml,<svg fill='%23000'/>").unwrap();
    assert_eq!(encoded.bytes, b"<svg fill='#000'/>");
    // base64 only as the last parameter.
    let not_last = decode_data_uri("data:image/svg+xml;base64;charset=x,PHN2Zy8+").unwrap();
    assert_eq!(not_last.bytes, b"PHN2Zy8+");
    assert_eq!(not_last.mime_type, "image/svg+xml");
    let last = decode_data_uri("data:image/svg+xml;charset=x; Base64 ,PHN2Zy8+").unwrap();
    assert_eq!(last.bytes, b"<svg/>");
    assert_eq!(last.mime_type, "image/svg+xml");
    assert_eq!(
        decode_data_uri("data:base64,PHN2Zy8+").unwrap().bytes,
        b"PHN2Zy8+"
    );
}
