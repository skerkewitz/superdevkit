//! A sprite file (`*.sprite.json`, ADR-6HE1YR61) as a level's sheet (ADR-6HFKQTGA): what the converter takes
//! of it, its colours and the size of its sheet, with the Java's messages (`MapToC.spriteSheet`); and the sheet
//! itself, its shown layers flattened as the asset compiler flattens them (`superdevkit-game`'s `sprite.rs`),
//! for the studio's pictures. The asset compiler checks the rest of the file.

use std::path::Path;

use superdevkit_json::{self as json, V, get};

use crate::png::Image;

/// What a level takes of a sprite file: its colours and its layers' PNGs, bottom first, with whether each is shown.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub palette: Vec<[u8; 3]>,
    pub layers: Vec<(String, bool)>,
}

/// Whether a sheet's path names a sprite file rather than a PNG.
pub fn is_sprite(path: &str) -> bool {
    path.ends_with(".sprite.json")
}

/// Reads a sprite file's colours and layers; `shown` names it in the messages.
pub fn read(text: &str, shown: &Path) -> Result<Sprite, String> {
    let shown = shown.display();
    let doc = json::parse(text).map_err(|e| format!("{shown}: {e}"))?;
    let no_palette = || format!("{shown}: a sprite file has \"palette\", 1 to 16 colours as \"#rrggbb\"");
    let no_layers = || format!("{shown}: a sprite file has \"layers\", each with its \"png\"");
    let m = doc.object().ok_or_else(no_palette)?;
    let colours = get(m, "palette").and_then(|p| p.array()).ok_or_else(no_palette)?;
    if colours.is_empty() || colours.len() > 16 {
        return Err(no_palette());
    }
    let mut palette = Vec::new();
    for c in colours {
        match &c.v {
            V::Str(s) if s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit()) => {
                let rgb = u32::from_str_radix(&s[1..], 16).map_err(|_| no_palette())?;
                palette.push([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
            }
            _ => return Err(no_palette()),
        }
    }
    let all = get(m, "layers").and_then(|l| l.array()).filter(|l| !l.is_empty()).ok_or_else(no_layers)?;
    let mut layers = Vec::new();
    for l in all {
        let o = l.object().ok_or_else(no_layers)?;
        let V::Str(png) = &get(o, "png").ok_or_else(no_layers)?.v else {
            return Err(no_layers());
        };
        let shown = !matches!(get(o, "shown").map(|s| &s.v), Some(V::Bool(false)));
        layers.push((png.clone(), shown));
    }
    Ok(Sprite { palette, layers })
}

/// The sheet of a sprite file: its shown layers, an upper one's pixel over a lower one's where it is not colour 0,
/// in the file's colours, colour 0 transparent. `layer` reads a layer's PNG by its path in the file.
pub fn flatten(sprite: &Sprite, mut layer: impl FnMut(&str) -> Result<Image, String>) -> Result<Image, String> {
    let mut sheet: Option<Image> = None;
    for (i, (png, shown)) in sprite.layers.iter().enumerate() {
        // the first layer gives the size even when it is hidden
        if !shown && i > 0 {
            continue;
        }
        let img = layer(png)?;
        if !img.indexed() {
            return Err(format!("{png}: a layer of a sprite file is an indexed PNG"));
        }
        let out = sheet.get_or_insert_with(|| Image {
            width: img.width,
            height: img.height,
            indices: vec![0; img.width * img.height],
            rgba: vec![],
            palette: None,
        });
        if (img.width, img.height) != (out.width, out.height) {
            return Err(format!("{png}: the layers of a sprite file are of one size, {} x {}", out.width, out.height));
        }
        if *shown {
            for (o, &p) in out.indices.iter_mut().zip(&img.indices) {
                if p != 0 {
                    *o = p;
                }
            }
        }
    }
    let mut sheet = sheet.expect("a sprite file has a layer");
    let colours = sprite.palette.len();
    if let Some(&bad) = sheet.indices.iter().find(|&&p| p as usize >= colours) {
        return Err(format!("the sprite file's pixels use colour {bad}, and it has {colours}"));
    }
    sheet.palette = Some(sprite.palette.iter().enumerate().map(|(i, c)| [c[0], c[1], c[2], if i == 0 { 0 } else { 255 }]).collect());
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(pixels: &[u8]) -> Image {
        Image { width: 2, height: 1, indices: pixels.to_vec(), rgba: vec![], palette: Some(vec![[0, 0, 0, 255]; 4]) }
    }

    #[test]
    fn reads_and_flattens() {
        let text = r##"{"sprite":1,"size":8,"palette":["#000000","#ff0000","#00ff00"],
            "layers":[{"name":"a","png":"a.png"},{"name":"b","png":"b.png"},{"name":"c","png":"c.png","shown":false}]}"##;
        let s = read(text, Path::new("p/x.sprite.json")).unwrap();
        assert_eq!(s.palette, vec![[0, 0, 0], [255, 0, 0], [0, 255, 0]]);
        assert_eq!(s.layers, vec![("a.png".into(), true), ("b.png".into(), true), ("c.png".into(), false)]);
        let sheet = flatten(&s, |p| Ok(layer(if p == "a.png" { &[1, 1] } else if p == "b.png" { &[0, 2] } else { &[2, 2] }))).unwrap();
        assert_eq!(sheet.indices, vec![1, 2]);
        assert_eq!(sheet.palette.unwrap()[0], [0, 0, 0, 0]);
    }

    #[test]
    fn says_what_is_wrong() {
        let shown = Path::new("p/x.sprite.json");
        assert_eq!(read("{}", shown).unwrap_err(), r##"p/x.sprite.json: a sprite file has "palette", 1 to 16 colours as "#rrggbb""##);
        assert_eq!(read(r#"{"palette":["red"]}"#, shown).unwrap_err(), r##"p/x.sprite.json: a sprite file has "palette", 1 to 16 colours as "#rrggbb""##);
        assert_eq!(read(r##"{"palette":["#000000"],"layers":[]}"##, shown).unwrap_err(), r#"p/x.sprite.json: a sprite file has "layers", each with its "png""#);
        assert_eq!(read("{", shown).unwrap_err(), "p/x.sprite.json: line 1: a member name in quotes expected");
        let s = read(r##"{"palette":["#000000"],"layers":[{"png":"a.png"}]}"##, shown).unwrap();
        assert_eq!(flatten(&s, |_| Ok(layer(&[0, 3]))).unwrap_err(), "the sprite file's pixels use colour 3, and it has 1");
    }
}
