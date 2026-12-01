//! The assembly map as a PDF: a picture of the pieces, a top-view grid of each level with
//! every piece numbered, and the order to glue them in. Written by hand (one font, lines,
//! one JPEG), so it needs no PDF library.

use crate::piecemap::Layout;

/// US Letter, in points.
const W: f64 = 612.0;
const H: f64 = 792.0;
const MARGIN: f64 = 48.0;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// RGB, 8 bits each
    pub rgb: Vec<u8>,
}

/// Text safe to put in a PDF string (WinAnsi, with the specials escaped).
fn esc(s: &str) -> String {
    let mut o = String::new();
    for ch in s.chars() {
        match ch {
            '(' | ')' | '\\' => {
                o.push('\\');
                o.push(ch);
            }
            '—' | '–' => o.push('-'),
            '’' | '‘' => o.push('\''),
            '“' | '”' => o.push('"'),
            '×' => o.push('x'),
            c if c.is_ascii() => o.push(c),
            _ => o.push('?'),
        }
    }
    o
}

/// Rough width of Helvetica text, for centring and wrapping.
fn text_w(s: &str, size: f64) -> f64 {
    s.chars()
        .map(|c| match c {
            'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | ' ' => 0.28,
            'f' | 't' | 'r' | '(' | ')' | '-' | 'I' => 0.36,
            'm' | 'w' | 'M' | 'W' => 0.85,
            c if c.is_ascii_digit() => 0.556,
            c if c.is_uppercase() => 0.68,
            _ => 0.53,
        })
        .sum::<f64>()
        * size
}

fn wrap(s: &str, size: f64, width: f64) -> Vec<String> {
    let mut lines = vec![];
    let mut cur = String::new();
    for word in s.split(' ') {
        let t = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if text_w(&t, size) > width && !cur.is_empty() {
            lines.push(cur);
            cur = word.to_string();
        } else {
            cur = t;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

struct Page {
    ops: String,
    has_image: bool,
}

impl Page {
    fn new() -> Page {
        Page { ops: String::new(), has_image: false }
    }
    fn text(&mut self, x: f64, y: f64, size: f64, bold: bool, s: &str) {
        self.ops += &format!("BT /{} {size:.1} Tf {x:.2} {y:.2} Td ({}) Tj ET\n", if bold { "F2" } else { "F1" }, esc(s));
    }
    fn text_c(&mut self, cx: f64, y: f64, size: f64, bold: bool, s: &str) {
        let w = text_w(s, size) * if bold { 1.06 } else { 1.0 };
        self.text(cx - w / 2.0, y, size, bold, s);
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<[f64; 3]>, stroke: Option<[f64; 3]>) {
        if let Some(c) = fill {
            self.ops += &format!("{:.3} {:.3} {:.3} rg ", c[0], c[1], c[2]);
        }
        if let Some(c) = stroke {
            self.ops += &format!("{:.3} {:.3} {:.3} RG 1 w ", c[0], c[1], c[2]);
        }
        let op = match (fill.is_some(), stroke.is_some()) {
            (true, true) => "B",
            (true, false) => "f",
            _ => "S",
        };
        self.ops += &format!("{x:.2} {y:.2} {w:.2} {h:.2} re {op} 0 0 0 rg 0 0 0 RG\n");
    }
    fn image(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.has_image = true;
        self.ops += &format!("q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im1 Do Q\n");
    }
}

/// Build the PDF.
pub fn build(name: &str, layout: &Layout, size_mm: [f64; 3], picture: Option<&Picture>, version: &str, date: &str) -> Vec<u8> {
    let mut pages: Vec<Page> = vec![Page::new()];
    let mut y = H - MARGIN;
    let pw = W - 2.0 * MARGIN;
    {
        let p = pages.last_mut().unwrap();
        p.text(MARGIN, y - 20.0, 20.0, true, &format!("Assembly map - {name}"));
        y -= 38.0;
        let [nx, ny, nz] = layout.dims;
        p.text(
            MARGIN,
            y,
            10.0,
            false,
            &format!("{} pieces ({nx} x {ny} x {nz}) - finished size {:.0} x {:.0} x {:.0} mm ({:.1} x {:.1} x {:.1} in) - RoboForge {version}, {date}", layout.total(), size_mm[0], size_mm[1], size_mm[2], size_mm[0] / 25.4, size_mm[1] / 25.4, size_mm[2] / 25.4),
        );
        y -= 14.0;
    }
    // the picture of the pieces
    if let Some(pic) = picture {
        let ar = pic.height as f64 / pic.width.max(1) as f64;
        let w = pw;
        let h = (w * ar).min(300.0);
        let w = h / ar;
        y -= h + 6.0;
        let p = pages.last_mut().unwrap();
        p.image(MARGIN + (pw - w) / 2.0, y, w, h);
        p.rect(MARGIN + (pw - w) / 2.0, y, w, h, None, Some([0.8, 0.8, 0.8]));
        y -= 10.0;
    }
    // one grid per level, side by side, wrapping onto new rows
    let [nx, ny, nz] = layout.dims;
    {
        let p = pages.last_mut().unwrap();
        y -= 16.0;
        p.text(MARGIN, y, 13.0, true, "Where each piece goes (seen from above, front at the bottom)");
        y -= 10.0;
    }
    let cell = (150.0 / nx.max(ny) as f64).clamp(14.0, 40.0);
    let gw = cell * nx as f64;
    let gh = cell * ny as f64;
    let slot = gw.max(110.0) + 20.0;
    let per_row = ((pw + 20.0) / slot).floor().max(1.0) as usize;
    for k in 0..nz {
        let col = k % per_row;
        if col == 0 {
            if y - (gh + 40.0) < MARGIN {
                pages.push(Page::new());
                y = H - MARGIN;
            }
            y -= gh + 36.0;
        }
        let x0 = MARGIN + col as f64 * slot;
        let p = pages.last_mut().unwrap();
        let title = if nz == 1 {
            "All pieces".to_string()
        } else if k == 0 {
            format!("Level 1 of {nz} (bottom)")
        } else if k + 1 == nz {
            format!("Level {} of {nz} (top)", k + 1)
        } else {
            format!("Level {} of {nz}", k + 1)
        };
        p.text(x0, y + gh + 8.0, 10.0, true, &title);
        for j in 0..ny {
            for i in 0..nx {
                let cx = x0 + i as f64 * cell;
                let cy = y + j as f64 * cell;
                match layout.at([i, j, k]) {
                    Some(n) => {
                        p.rect(cx, cy, cell, cell, Some([0.93, 0.95, 1.0]), Some([0.2, 0.3, 0.5]));
                        let fs = (cell * 0.42).min(16.0);
                        p.text_c(cx + cell / 2.0, cy + cell / 2.0 - fs * 0.35, fs, true, &n.to_string());
                    }
                    None => p.rect(cx, cy, cell, cell, None, Some([0.85, 0.85, 0.85])),
                }
            }
        }
        p.text_c(x0 + gw / 2.0, y - 12.0, 8.0, false, "front");
    }
    y -= 26.0;
    // the glue order
    let steps = layout.steps();
    let add_line = |pages: &mut Vec<Page>, y: &mut f64, text: &str, size: f64, bold: bool, indent: f64| {
        if *y - size * 1.4 < MARGIN {
            pages.push(Page::new());
            *y = H - MARGIN;
        }
        *y -= size * 1.4;
        pages.last_mut().unwrap().text(MARGIN + indent, *y, size, bold, text);
    };
    add_line(&mut pages, &mut y, "Glue order", 13.0, true, 0.0);
    y -= 2.0;
    for (i, s) in steps.iter().enumerate() {
        let lines = wrap(s, 10.5, pw - 26.0);
        for (k, l) in lines.iter().enumerate() {
            if k == 0 {
                add_line(&mut pages, &mut y, &format!("{}.", i + 1), 10.5, true, 0.0);
                y += 10.5 * 1.4;
            }
            add_line(&mut pages, &mut y, l, 10.5, false, 22.0);
        }
    }
    y -= 8.0;
    let note = "Each piece also carries this map, pressed into one of its cut faces, and every joining face is numbered with both pieces: 3-7 means this is piece 3 and that face joins piece 7. Dry-fit each piece before gluing.";
    for l in wrap(note, 9.5, pw) {
        add_line(&mut pages, &mut y, &l, 9.5, false, 0.0);
    }
    write_pdf(&pages, picture)
}

fn write_pdf(pages: &[Page], picture: Option<&Picture>) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets: Vec<usize> = vec![];
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| -> usize {
        offsets.push(out.len());
        let n = offsets.len();
        out.extend(format!("{n} 0 obj\n").as_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
        n
    };
    // 1 catalog, 2 pages, 3 font, 4 bold font, 5 image (if any), then page + content pairs
    let npages = pages.len();
    let img_id = if picture.is_some() { Some(5) } else { None };
    let first_page = if picture.is_some() { 6 } else { 5 };
    let kids: Vec<String> = (0..npages).map(|i| format!("{} 0 R", first_page + i * 2)).collect();
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, &mut offsets, format!("<< /Type /Pages /Kids [{}] /Count {npages} >>", kids.join(" ")).as_bytes());
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
    if let Some(pic) = picture {
        let mut jpg = vec![];
        {
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 88);
            let _ = enc.encode(&pic.rgb, pic.width, pic.height, image::ExtendedColorType::Rgb8);
        }
        let mut body = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", pic.width, pic.height, jpg.len()).into_bytes();
        body.extend(&jpg);
        body.extend(b"\nendstream");
        obj(&mut out, &mut offsets, &body);
    }
    for p in pages {
        let page_id = offsets.len() + 1;
        let res = match (p.has_image, img_id) {
            (true, Some(id)) => format!("<< /Font << /F1 3 0 R /F2 4 0 R >> /XObject << /Im1 {id} 0 R >> >>"),
            _ => "<< /Font << /F1 3 0 R /F2 4 0 R >> >>".to_string(),
        };
        obj(&mut out, &mut offsets, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Resources {res} /Contents {} 0 R >>", page_id + 1).as_bytes());
        let mut body = format!("<< /Length {} >>\nstream\n", p.ops.len()).into_bytes();
        body.extend(p.ops.as_bytes());
        body.extend(b"\nendstream");
        obj(&mut out, &mut offsets, &body);
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_pdf() {
        let mut cells = vec![];
        let mut n = 1;
        for k in 0..3 {
            for j in 0..2 {
                for i in 0..2 {
                    cells.push((n, [i, j, k]));
                    n += 1;
                }
            }
        }
        let l = Layout { dims: [2, 2, 3], cells };
        let pic = Picture { width: 4, height: 3, rgb: vec![200; 36] };
        let pdf = build("Giant avocado", &l, [257.0, 99.0, 400.0], Some(&pic), "1.30.0", "2026-11-30");
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("Assembly map - Giant avocado"));
        assert!(s.contains("Glue piece 12"));
        assert!(s.contains("/DCTDecode"));
        assert!(s.trim_end().ends_with("%%EOF"));
        // the xref offsets point at the objects
        let xref_at: usize = s[s.rfind("startxref").unwrap() + 10..].lines().next().unwrap().trim().parse().unwrap();
        assert!(pdf[xref_at..].starts_with(b"xref"));
        if std::env::var("PDFOUT").is_ok() {
            std::fs::write("/tmp/vid/asm.pdf", &pdf).unwrap();
        }
    }
}
