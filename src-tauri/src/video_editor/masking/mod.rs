use crate::video_editor::types::{ChromaKeySettings, ClipMask, LumaKeySettings, MaskShape};

pub fn build_chroma_key_filter(key: &ChromaKeySettings) -> Option<String> {
    if !key.enabled {
        return None;
    }
    let hex = key.color_hex.trim().trim_start_matches('#');
    let color = if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("0x{hex}")
    } else {
        "0x00FF00".into()
    };
    let sim = key.tolerance.clamp(0.01, 0.9);
    let blend = key.softness.clamp(0.0, 0.6);
    let mut chain = format!("colorkey={color}:{sim:.3}:{blend:.3}");
    if key.spill_suppression > 0.01 {
        let mix = (key.spill_suppression * 0.8).clamp(0.05, 1.0);
        chain.push_str(&format!(",despill=type=green:mix={mix:.2}"));
    }
    Some(chain)
}

pub fn build_luma_key_filter(key: &LumaKeySettings) -> Option<String> {
    if !key.enabled {
        return None;
    }
    let threshold = key.threshold.clamp(0.0, 1.0);
    let tolerance = key.tolerance.clamp(0.01, 1.0);
    let softness = key.softness.clamp(0.0, 0.5);
    let mut f = format!("lumakey=threshold={threshold:.3}:tolerance={tolerance:.3}:softness={softness:.3}");
    if key.invert {
        f.push_str(",negate=components=alpha");
    }
    Some(f)
}

pub fn build_mask_filters(masks: &[ClipMask]) -> Vec<String> {
    let mut filters = Vec::new();
    for m in masks {
        if !m.enabled {
            continue;
        }
        let cx = m.x.clamp(0.0, 1.0);
        let cy = m.y.clamp(0.0, 1.0);
        let hw = (m.width.clamp(0.02, 2.0) * 0.5 + m.expansion * 0.1).max(0.01);
        let hh = (m.height.clamp(0.02, 2.0) * 0.5 + m.expansion * 0.1).max(0.01);
        let expr = match m.shape {
            MaskShape::Rectangle | MaskShape::Polygon | MaskShape::Bezier => {
                format!("if(lte(abs(X/W-{cx:.3}),{hw:.3})*lte(abs(Y/H-{cy:.3}),{hh:.3}),255,0)")
            }
            MaskShape::Circle => {
                format!(
                    "if(lte(pow((X/W-{cx:.3})/{hw:.3},2)+pow((Y/H-{cy:.3})/{hh:.3},2),1),255,0)"
                )
            }
            MaskShape::Linear => {
                format!("if(lte(X/W,{:.3}),255,0)", cx)
            }
        };
        let final_expr = if m.invert {
            format!("255-({expr})")
        } else {
            expr
        };
        filters.push(format!("format=yuva420p,geq=lum='lum(X,Y)':cb='cb(X,Y)':cr='cr(X,Y)':a='alpha(X,Y)*({final_expr})/255'"));
        if m.feather > 0.01 {
            let sigma = (m.feather * 20.0).clamp(0.5, 25.0);
            filters.push(format!("gblur=sigma={sigma:.1}:planes=8"));
        }
    }
    filters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_chroma_luma_and_shape_mask_filters() {
        let ck = ChromaKeySettings { enabled: true, color_hex: "#00ff00".into(), tolerance: 0.2, softness: 0.1, spill_suppression: 0.5 };
        assert!(build_chroma_key_filter(&ck).unwrap().contains("colorkey=0x00ff00"));
        assert!(build_chroma_key_filter(&ck).unwrap().contains("despill"));

        let lk = LumaKeySettings { enabled: true, threshold: 0.1, tolerance: 0.2, softness: 0.05, invert: true };
        assert!(build_luma_key_filter(&lk).unwrap().contains("lumakey="));

        let mask = ClipMask {
            id: "m1".into(),
            shape: MaskShape::Circle,
            enabled: true,
            x: 0.5, y: 0.5, width: 0.6, height: 0.6,
            rotation_deg: 0.0, feather: 0.2, expansion: 0.0, invert: false, points: vec![],
        };
        let out = build_mask_filters(&[mask]);
        assert_eq!(out.len(), 2);
        assert!(out[0].contains("geq="));
        assert!(out[1].contains("gblur="));
    }
}
