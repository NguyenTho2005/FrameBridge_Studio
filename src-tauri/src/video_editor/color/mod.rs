use crate::video_editor::security::escape_ffmpeg_filter_path;
use crate::video_editor::types::ClipColorGrade;
use std::path::Path;

pub fn build_color_filters(c: &ClipColorGrade) -> Vec<String> {
    if !c.enabled {
        return Vec::new();
    }
    let mut filters = Vec::new();

    // Exposure / brightness / contrast / saturation
    let brightness = (c.brightness + c.exposure * 0.25).clamp(-1.0, 1.0);
    let contrast = (1.0 + c.contrast).clamp(0.1, 3.0);
    let saturation = c.saturation.clamp(0.0, 3.0);
    let gamma = (1.0 + c.highlights * 0.15 - c.shadows * 0.15).clamp(0.3, 2.5);
    if brightness.abs() > 0.005
        || (contrast - 1.0).abs() > 0.005
        || (saturation - 1.0).abs() > 0.005
        || (gamma - 1.0).abs() > 0.005
    {
        filters.push(format!(
            "eq=brightness={brightness:.3}:contrast={contrast:.3}:saturation={saturation:.3}:gamma={gamma:.3}"
        ));
    }

    // White balance: temperature (warm/cool) + tint (green/magenta) + lift/gamma/gain wheels
    let rs = (c.temperature * 0.25 + c.lift.r * 0.4).clamp(-1.0, 1.0);
    let gs = (-c.tint * 0.2 + c.lift.g * 0.4).clamp(-1.0, 1.0);
    let bs = (-c.temperature * 0.25 + c.lift.b * 0.4).clamp(-1.0, 1.0);
    let rm = (c.temperature * 0.18 + c.gamma.r * 0.4).clamp(-1.0, 1.0);
    let gm = (-c.tint * 0.15 + c.gamma.g * 0.4).clamp(-1.0, 1.0);
    let bm = (-c.temperature * 0.18 + c.gamma.b * 0.4).clamp(-1.0, 1.0);
    let rh = (c.temperature * 0.15 + c.gain.r * 0.4 + c.whites * 0.2).clamp(-1.0, 1.0);
    let gh = (-c.tint * 0.1 + c.gain.g * 0.4 + c.whites * 0.2).clamp(-1.0, 1.0);
    let bh = (-c.temperature * 0.15 + c.gain.b * 0.4 + c.whites * 0.2).clamp(-1.0, 1.0);
    if [rs, gs, bs, rm, gm, bm, rh, gh, bh].iter().any(|v| v.abs() > 0.005) {
        filters.push(format!(
            "colorbalance=rs={rs:.3}:gs={gs:.3}:bs={bs:.3}:rm={rm:.3}:gm={gm:.3}:bm={bm:.3}:rh={rh:.3}:gh={gh:.3}:bh={bh:.3}"
        ));
    }

    // Blacks / Whites curves
    if c.blacks.abs() > 0.01 || c.whites.abs() > 0.01 || c.curves.master.len() > 2 {
        let mut pts = Vec::new();
        if c.curves.master.len() > 2 {
            for (x, y) in &c.curves.master {
                pts.push(format!("{:.3}/{:.3}", x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
            }
        } else {
            let b_y = (c.blacks * 0.12).clamp(0.0, 0.4);
            let b_x = (-c.blacks * 0.12).clamp(0.0, 0.4);
            let w_y = (1.0 + c.whites * 0.12).clamp(0.6, 1.0);
            let w_x = (1.0 - c.whites * 0.12).clamp(0.6, 1.0);
            pts.push(format!("{b_x:.3}/{b_y:.3}"));
            pts.push("0.500/0.500".into());
            pts.push(format!("{w_x:.3}/{w_y:.3}"));
        }
        filters.push(format!("curves=master='{}'", pts.join(" ")));
    }

    // Hue shift
    if c.hue_shift_deg.abs() > 0.5 {
        filters.push(format!("hue=h={:.1}", c.hue_shift_deg));
    }

    // Sharpen
    if c.sharpen > 0.01 {
        let amt = (c.sharpen * 1.5).clamp(0.1, 3.0);
        filters.push(format!("unsharp=5:5:{amt:.2}:5:5:0.0"));
    }

    // Vignette
    if c.vignette > 0.01 {
        let angle = (0.3 + c.vignette * 0.9).clamp(0.15, 1.35);
        filters.push(format!("vignette=angle={angle:.2}"));
    }

    // 3D LUT (.cube)
    if let Some(ref lut) = c.lut_path {
        let p = Path::new(lut);
        if p.is_file() && c.lut_intensity > 0.01 {
            let escaped = escape_ffmpeg_filter_path(p);
            filters.push(format!("lut3d=file='{escaped}':interp=tetrahedral"));
        }
    }

    filters
}

/// Validates a `.cube` 3D LUT file and returns its declared title and LUT_3D_SIZE.
pub fn validate_cube_lut(path: &Path) -> Result<(Option<String>, u32), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("Cannot read LUT: {e}"))?;
    let mut title = None;
    let mut size = None;
    let mut data_rows = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("TITLE") {
            title = Some(rest.trim().trim_matches('"').to_string());
        } else if let Some(rest) = trimmed.strip_prefix("LUT_3D_SIZE") {
            let parsed = rest.trim().parse::<u32>().map_err(|_| "Invalid LUT_3D_SIZE")?;
            if !(2..=129).contains(&parsed) {
                return Err(format!("Unsupported LUT_3D_SIZE: {parsed}"));
            }
            size = Some(parsed);
        } else if trimmed
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit() || ch == '-' || ch == '.')
        {
            let cols = trimmed.split_whitespace().count();
            if cols == 3 {
                data_rows += 1;
            }
        }
    }
    let sz = size.ok_or_else(|| "Missing LUT_3D_SIZE in .cube file".to_string())?;
    let expected = (sz as usize) * (sz as usize) * (sz as usize);
    if data_rows < expected {
        return Err(format!("Incomplete .cube LUT: expected {expected} rows, got {data_rows}"));
    }
    Ok((title, sz))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_empty_filters_for_neutral_grade_and_validates_cube_lut() {
        let neutral = ClipColorGrade::default();
        assert!(build_color_filters(&neutral).is_empty());

        let mut graded = neutral;
        graded.exposure = 0.5;
        graded.temperature = 0.4;
        graded.sharpen = 0.8;
        graded.vignette = 0.3;
        let filters = build_color_filters(&graded);
        assert!(filters.iter().any(|f| f.starts_with("eq=")));
        assert!(filters.iter().any(|f| f.starts_with("colorbalance=")));
        assert!(filters.iter().any(|f| f.starts_with("unsharp=")));
        assert!(filters.iter().any(|f| f.starts_with("vignette=")));

        let tmp = std::env::temp_dir().join(format!("fb_lut_{}.cube", uuid::Uuid::new_v4()));
        let mut cube = String::from("TITLE \"Identity\"\nLUT_3D_SIZE 2\n");
        for b in [0, 1] {
            for g in [0, 1] {
                for r in [0, 1] {
                    cube.push_str(&format!("{r}.0 {g}.0 {b}.0\n"));
                }
            }
        }
        std::fs::write(&tmp, cube).unwrap();
        let (title, sz) = validate_cube_lut(&tmp).unwrap();
        assert_eq!(title.as_deref(), Some("Identity"));
        assert_eq!(sz, 2);
        let _ = std::fs::remove_file(&tmp);
    }
}
