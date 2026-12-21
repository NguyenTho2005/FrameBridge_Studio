use crate::video_editor::types::ClipEffect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
}

pub const EFFECT_CATALOG: &[EffectSpec] = &[
    EffectSpec { id: "gaussianBlur", name: "Gaussian Blur", category: "blur" },
    EffectSpec { id: "motionBlur", name: "Motion Blur", category: "blur" },
    EffectSpec { id: "radialBlur", name: "Radial Blur", category: "blur" },
    EffectSpec { id: "lensBlur", name: "Lens Blur", category: "blur" },
    EffectSpec { id: "vhs", name: "VHS", category: "retro" },
    EffectSpec { id: "filmGrain", name: "Film Grain", category: "retro" },
    EffectSpec { id: "crt", name: "CRT", category: "retro" },
    EffectSpec { id: "vintage", name: "Vintage", category: "retro" },
    EffectSpec { id: "distortion", name: "Distortion", category: "distortion" },
    EffectSpec { id: "wave", name: "Wave", category: "distortion" },
    EffectSpec { id: "ripple", name: "Ripple", category: "distortion" },
    EffectSpec { id: "fisheye", name: "Fisheye", category: "distortion" },
    EffectSpec { id: "rgbSplit", name: "RGB Split", category: "glitch" },
    EffectSpec { id: "pixelSort", name: "Pixel Sort", category: "glitch" },
    EffectSpec { id: "glitch", name: "Digital Glitch", category: "glitch" },
    EffectSpec { id: "glow", name: "Glow", category: "light" },
    EffectSpec { id: "bloom", name: "Bloom", category: "light" },
    EffectSpec { id: "neon", name: "Neon", category: "light" },
    EffectSpec { id: "lensFlare", name: "Lens Flare", category: "light" },
    EffectSpec { id: "cameraShake", name: "Camera Shake", category: "motion" },
    EffectSpec { id: "zoomShake", name: "Zoom Shake", category: "motion" },
    EffectSpec { id: "vignette", name: "Vignette", category: "cinematic" },
    EffectSpec { id: "letterbox", name: "Letterbox", category: "cinematic" },
    EffectSpec { id: "depthOfField", name: "Depth of Field", category: "cinematic" },
    EffectSpec { id: "pixelate", name: "Pixelate", category: "stylized" },
    EffectSpec { id: "mosaic", name: "Mosaic", category: "stylized" },
    EffectSpec { id: "comic", name: "Comic", category: "stylized" },
    EffectSpec { id: "halftone", name: "Halftone", category: "stylized" },
    EffectSpec { id: "snow", name: "Snow", category: "particles" },
    EffectSpec { id: "rain", name: "Rain", category: "particles" },
    EffectSpec { id: "dust", name: "Dust", category: "particles" },
    EffectSpec { id: "sparks", name: "Sparks", category: "particles" },
    EffectSpec { id: "fire", name: "Procedural Fire", category: "particles" },
];

pub fn build_effect_filters(effects: &[ClipEffect]) -> Vec<String> {
    let mut filters = Vec::new();
    for fx in effects {
        if !fx.enabled || fx.intensity <= 0.001 {
            continue;
        }
        let k = fx.intensity.clamp(0.0, 1.0);
        match fx.effect_id.as_str() {
            "gaussianBlur" => {
                let sigma = (fx.params.get("radius").copied().unwrap_or(10.0) * k).clamp(0.5, 40.0);
                filters.push(format!("gblur=sigma={sigma:.2}"));
            }
            "motionBlur" => {
                let frames = (1.0 + 4.0 * k).round() as u32;
                let w = vec!["1"; frames.max(2) as usize].join(" ");
                filters.push(format!("tmix=frames={}:weights='{w}'", frames.max(2)));
            }
            "radialBlur" => {
                let sigma = (8.0 * k).clamp(0.5, 24.0);
                filters.push(format!("gblur=sigma={sigma:.2}:steps=2"));
            }
            "vhs" => {
                let shift = (6.0 * k).round() as i32;
                filters.push(format!("rgbashift=rh={shift}:bh=-{shift},noise=alls={}:allf=t+u", (18.0 * k).round() as i32));
                filters.push("eq=saturation=0.88:contrast=1.08".into());
            }
            "filmGrain" => {
                let strength = (fx.params.get("amount").copied().unwrap_or(28.0) * k).clamp(1.0, 60.0);
                filters.push(format!("noise=alls={strength:.1}:allf=t+u"));
            }
            "crt" => {
                filters.push(format!("rgbashift=rh={}:bh=-{},drawgrid=width=iw:height=4:thickness=1:color=black@{:.2}", (2.0 * k).round() as i32, (2.0 * k).round() as i32, (0.35 * k).clamp(0.05, 0.7)));
            }
            "vintage" => {
                filters.push(format!(
                    "colorchannelmixer=.393:.769:.189:0:.349:.686:.168:0:.272:.534:.131,eq=contrast={:.2}:saturation={:.2}",
                    1.0 + 0.12 * k,
                    1.0 - 0.25 * k
                ));
            }
            "distortion" => {
                let c = (0.35 * k).clamp(0.01, 0.8);
                filters.push(format!("lenscorrection=cx=0.5:cy=0.5:k1={c:.3}:k2=-{:.3}", c * 0.5));
            }
            "wave" => {
                let amp = (6.0 * k).max(1.0);
                filters.push(format!("geq=lum='lum(X+{amp:.1}*sin(Y/14+T*4),Y)':cb='cb(X+{amp:.1}*sin(Y/14+T*4),Y)':cr='cr(X+{amp:.1}*sin(Y/14+T*4),Y)'"));
            }
            "fisheye" => {
                let k1 = (0.65 * k).clamp(0.05, 1.0);
                filters.push(format!("lenscorrection=cx=0.5:cy=0.5:k1=-{k1:.3}:k2=0.05"));
            }
            "rgbSplit" => {
                let px = (fx.params.get("offset").copied().unwrap_or(10.0) * k).round() as i32;
                if px > 0 {
                    filters.push(format!("rgbashift=rh={px}:bh=-{px}:gv={}", px / 3));
                }
            }
            "glitch" => {
                let px = (12.0 * k).round() as i32;
                filters.push(format!("rgbashift=rh={px}:bh=-{px},noise=alls={}:allf=t", (20.0 * k).round() as i32));
            }
            "glow" | "bloom" => {
                let luma = (0.12 * k).clamp(0.01, 0.3);
                filters.push(format!("eq=brightness={luma:.3}:contrast={:.3}:saturation={:.3}", 1.0 + 0.08 * k, 1.0 + 0.15 * k));
                filters.push(format!("unsharp=5:5:{:.2}:5:5:0.0", -0.6 * k));
            }
            "cameraShake" | "zoomShake" => {
                let amp = (8.0 * k).round().max(2.0);
                filters.push(format!("crop=iw-{}:ih-{}:'({}/2)+sin(t*18)*({}/2)':'({}/2)+cos(t*23)*({}/2)',scale=iw:ih", (amp * 2.0) as i32, (amp * 2.0) as i32, amp as i32, amp as i32, amp as i32, amp as i32));
            }
            "vignette" => {
                let angle = (0.35 + 0.65 * k).clamp(0.1, 1.4);
                filters.push(format!("vignette=angle={angle:.2}"));
            }
            "letterbox" => {
                let bar = (0.12 * k).clamp(0.02, 0.22);
                filters.push(format!("drawbox=x=0:y=0:w=iw:h=ih*{bar:.3}:color=black:t=fill,drawbox=x=0:y=ih*(1-{bar:.3}):w=iw:h=ih*{bar:.3}:color=black:t=fill"));
            }
            "pixelate" | "mosaic" => {
                let div = (2.0 + 18.0 * k).round() as u32;
                filters.push(format!("scale=max(2\\,iw/{div}):max(2\\,ih/{div}):flags=neighbor,scale=iw*{div}/max(1\\,1):ih*{div}/max(1\\,1):flags=neighbor"));
            }
            "comic" => {
                filters.push(format!("eq=contrast={:.2}:saturation={:.2},unsharp=5:5:1.5:5:5:0.0", 1.0 + 0.45 * k, 1.0 + 0.35 * k));
            }
            "halftone" => {
                let strength = (0.55 * k).clamp(0.1, 0.85);
                filters.push(format!("format=gray,drawgrid=width=6:height=6:thickness=1:color=black@{strength:.2},format=yuv420p"));
            }
            "lensBlur" | "depthOfField" => {
                let sigma = (6.0 * k).clamp(0.5, 22.0);
                filters.push(format!("boxblur=luma_radius={:.0}:luma_power=2", sigma));
            }
            "ripple" => {
                let amp = (5.0 * k).max(1.0);
                filters.push(format!("geq=lum='lum(X+{amp:.1}*sin(hypot(X-W/2,Y-H/2)/12-T*5),Y)':cb='cb(X,Y)':cr='cr(X,Y)'"));
            }
            "pixelSort" => {
                let px = (10.0 * k).round().max(2.0) as i32;
                filters.push(format!("rgbashift=rh={px}:gv=-{},eq=contrast={:.2}", px / 2, 1.0 + 0.25 * k));
            }
            "neon" => {
                filters.push(format!("edgedetect=low=0.1:high=0.3,eq=saturation={:.2}:brightness={:.2}", 1.6 + 0.8 * k, 0.08 * k));
            }
            "lensFlare" => {
                let a = (0.28 * k).clamp(0.05, 0.6);
                filters.push(format!("drawbox=x=iw*0.18:y=ih*0.18:w=iw*0.24:h=ih*0.12:color=white@{a:.2}:t=fill,eq=brightness={:.2}", 0.08 * k));
            }
            "snow" | "dust" => {
                filters.push(format!("noise=c0s={}:c0f=u+t", (12.0 * k).round().max(2.0) as i32));
            }
            "rain" => {
                let strength = (14.0 * k).round().max(2.0) as i32;
                filters.push(format!("noise=c0s={strength}:c0f=t,colorbalance=bs={:.2}", 0.12 * k));
            }
            "sparks" => {
                filters.push(format!("noise=c0s={}:c0f=t,colorbalance=rs={:.2}:gs={:.2}", (16.0 * k).round().max(3.0) as i32, 0.18 * k, 0.08 * k));
            }
            "fire" => {
                filters.push(format!("colorbalance=rs={:.2}:gs={:.2}:bs=-{:.2},noise=alls={}:allf=t", 0.35 * k, 0.12 * k, 0.2 * k, (10.0 * k).round().max(2.0) as i32));
            }
            "particles" => {
                filters.push(format!("noise=c0s={}:c0f=u", (10.0 * k).round().max(2.0) as i32));
            }
            _ => {}
        }
    }
    filters
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn builds_filters_for_all_33_effects() {
        assert_eq!(EFFECT_CATALOG.len(), 33);
        for spec in EFFECT_CATALOG {
            let fx = ClipEffect {
                id: spec.id.into(),
                effect_id: spec.id.into(),
                enabled: true,
                intensity: 0.7,
                params: BTreeMap::new(),
            };
            let built = build_effect_filters(&[fx]);
            assert!(!built.is_empty(), "missing filter for {}", spec.id);
        }
    }
}
