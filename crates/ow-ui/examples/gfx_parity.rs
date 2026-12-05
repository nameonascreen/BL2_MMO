//! BL2_MMO fork: parity harness for `ow_ui::gfx` against the Python converter's output (local data only).
//! Usage: gfx_parity <movie.gfx (already inflated with --raw)> <images dir of NAME.rgba> <int dir> <out.swf> [lib.swf=url]...
//! `NAME.rgba` is u32 width, u32 height, then RGBA bytes. Nothing it reads or writes is tracked.
use ow_ui::gfx::*;
use std::collections::BTreeMap;
struct Src { images: std::path::PathBuf, libs: BTreeMap<String, BTreeMap<String, Vec<u8>>> }
impl Sources for Src {
    fn image(&mut self, i: &ExternalImage) -> Option<Rgba> {
        let b = std::fs::read(self.images.join(format!("{}.rgba", i.stem()))).ok()?;
        let w = u32::from_le_bytes(b[0..4].try_into().ok()?);
        let h = u32::from_le_bytes(b[4..8].try_into().ok()?);
        Some(Rgba { width: w, height: h, pixels: b[8..].to_vec() })
    }
    fn library_fonts(&mut self, url: &str) -> Option<BTreeMap<String, Vec<u8>>> { self.libs.get(url).cloned() }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let raw = std::fs::read(&a[1]).unwrap();
    let version = raw[3];
    let body = raw[8..].to_vec();
    let mut files = Vec::new();
    for e in std::fs::read_dir(&a[3]).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()).map(str::to_lowercase).as_deref() == Some("int") {
            files.push((p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
        }
    }
    let table = load_localization(&files);
    let mut libs = BTreeMap::new();
    for spec in &a[5..] {
        let (path, url) = spec.split_once('=').unwrap();
        let swf = std::fs::read(path).unwrap();
        let b = &swf[8..];
        let tags = read_tags(b, header_end(b).unwrap(), b.len()).unwrap();
        libs.insert(url.to_string(), exported_fonts(&tags));
    }
    let mut src = Src { images: a[2].clone().into(), libs };
    let (swf, report) = convert(version, &body, &table, &mut src).unwrap();
    std::fs::write(&a[4], &swf).unwrap();
    println!("{} bytes, images {} found {}, sub {}, fonts {:?}, inlined {}, text {:?}, dropped {:?}", swf.len(), report.images.len(),
        report.images.iter().filter(|x| x.1).count(), report.sub_images, report.fonts, report.inlined_fonts.len(), report.text, report.dropped);
}
