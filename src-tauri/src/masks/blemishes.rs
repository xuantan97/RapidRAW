use image::{DynamicImage, imageops};
use rayon::prelude::*;
use serde::Serialize;

use crate::masks::face::{
    DetectedFace, FacePart, NOSE, blurred, bounds, face_parts_mask, face_region,
};
use crate::render::source::{Affine, apply};

const WORK_FACE: f32 = 700.0;
const AREA: f32 = 0.62;
/// Spot sizes to look for, as fractions of the face size.
const SCALES: [f32; 3] = [0.0045, 0.0065, 0.009];
const BACKDROP: f32 = 0.029;
const SURROUND: f32 = 2.2;
const REDNESS: f32 = 0.6;
const MIN_CONTRAST: f32 = 2.0;
const FULL_CONTRAST: f32 = 6.0;
const MIN_ROUNDNESS: f32 = 0.42;
const MIN_SKIN: f32 = 0.7;
const SKIN_SOFTNESS: f32 = 0.012;
const SEPARATION: f32 = 0.02;
const HEAL_REACH: f32 = 2.4;
const HEAL_FEATHER: f32 = 0.35;
const NOSTRILS: [usize; 6] = [98, 97, 2, 326, 327, 94];
const NOSTRIL_REACH: f32 = 0.055;
const MOUTH_CORNERS: [usize; 2] = [61, 291];
const MOUTH_REACH: f32 = 0.05;
const EYES: [usize; 12] = [33, 160, 158, 133, 153, 144, 362, 385, 387, 263, 373, 380];
const EYE_REACH: f32 = 0.065;
const WIDE_SPOT: f32 = 0.008;
const MOLE_DROP: f32 = 0.22;
const MOLE_REDNESS: f32 = 0.3;
/// Skin this many times rougher than usual is hair, glasses or a hard edge.
const ROUGH: f32 = 3.6;
const DETAIL: f32 = 0.006;
const MAX_SPOTS: usize = 80;
const SOURCE_ANGLES: usize = 16;
const SOURCE_DISTANCES: [f32; 4] = [2.3, 3.2, 4.5, 6.0];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Blemish {
    x: f64,
    y: f64,
    source_x: f64,
    source_y: f64,
    size: f32,
    feather: f32,
    score: f32,
    is_mole: bool,
}

struct Spot {
    x: usize,
    y: usize,
    sigma: f32,
    contrast: f32,
    is_mole: bool,
}

struct Plane {
    w: usize,
    h: usize,
}

impl Plane {
    fn at(&self, values: &[f32], x: f32, y: f32) -> f32 {
        if x < 0.0 || y < 0.0 || x >= self.w as f32 || y >= self.h as f32 {
            return 0.0;
        }
        values[y as usize * self.w + x as usize]
    }

    fn ring(&self, x: f32, y: f32, radius: f32) -> impl Iterator<Item = (f32, f32)> {
        (0..8).map(move |step| {
            let (sin, cos) = (step as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            (x + cos * radius, y + sin * radius)
        })
    }

    fn all_skin(&self, skin: &[f32], x: f32, y: f32, radius: f32) -> bool {
        self.at(skin, x, y) >= MIN_SKIN
            && self
                .ring(x, y, radius)
                .all(|(x, y)| self.at(skin, x, y) >= MIN_SKIN)
    }

    /// Blur that only mixes skin, so brows, lips and hair do not bleed into the skin next to them.
    fn skin_blur(&self, values: &[f32], skin: &[f32], sigma: f32) -> Vec<f32> {
        let weighted = values.iter().zip(skin).map(|(v, m)| v * m).collect();
        blurred(weighted, self.w, self.h, sigma)
            .into_iter()
            .zip(blurred(skin.to_vec(), self.w, self.h, sigma))
            .map(|(v, m)| v / m.max(1e-3))
            .collect()
    }

    fn roundness(&self, values: &[f32], x: usize, y: usize, step: usize) -> f32 {
        if x < step || y < step || x + step >= self.w || y + step >= self.h {
            return 0.0;
        }
        let v = |dx: isize, dy: isize| {
            let step = step as isize;
            values[(y as isize + dy * step) as usize * self.w + (x as isize + dx * step) as usize]
        };
        let xx = 2.0 * v(0, 0) - v(1, 0) - v(-1, 0);
        let yy = 2.0 * v(0, 0) - v(0, 1) - v(0, -1);
        let xy = (v(1, -1) + v(-1, 1) - v(1, 1) - v(-1, -1)) / 4.0;
        let middle = (xx + yy) / 2.0;
        let spread = (middle * middle - (xx * yy - xy * xy)).max(0.0).sqrt();
        if middle + spread <= 0.0 {
            return 0.0;
        }
        (middle - spread) / (middle + spread)
    }
}

/// How much fine detail surrounds each pixel, where 1 is typical for this face.
fn roughness(plane: &Plane, luma: &[f32], support: &[f32], size: f32) -> Vec<f32> {
    let smooth = blurred(luma.to_vec(), plane.w, plane.h, DETAIL * size);
    let detail = luma
        .iter()
        .zip(smooth)
        .map(|(l, s)| (l - s).abs())
        .collect();
    let detail = blurred(detail, plane.w, plane.h, DETAIL * size);
    let mut on_skin: Vec<f32> = detail
        .iter()
        .zip(support)
        .filter(|(_, skin)| **skin >= MIN_SKIN)
        .map(|(d, _)| *d)
        .collect();
    if on_skin.is_empty() {
        return detail;
    }
    let middle = on_skin.len() / 2;
    let typical = on_skin
        .select_nth_unstable_by(middle, |a, b| a.total_cmp(b))
        .1
        .max(0.2);
    detail.into_iter().map(|d| d / typical).collect()
}

fn distance(a: [f32; 2], x: f32, y: f32) -> f32 {
    (a[0] - x).hypot(a[1] - y)
}

/// A clean patch of skin near the spot that looks most like its surroundings.
fn heal_source(
    plane: &Plane,
    luma: &[f32],
    around: &[f32],
    skin: &[f32],
    rough: &[f32],
    spots: &[Spot],
    spot: &Spot,
) -> Option<(f32, f32)> {
    let (x, y) = (spot.x as f32, spot.y as f32);
    let radius = HEAL_REACH * spot.sigma;
    let own = around[spot.y * plane.w + spot.x];
    SOURCE_DISTANCES
        .iter()
        .flat_map(|reach| {
            (0..SOURCE_ANGLES).map(move |step| {
                let (sin, cos) =
                    (step as f32 / SOURCE_ANGLES as f32 * std::f32::consts::TAU).sin_cos();
                (x + cos * reach * radius, y + sin * reach * radius)
            })
        })
        .filter(|&(sx, sy)| {
            plane.all_skin(skin, sx, sy, radius)
                && plane.at(rough, sx, sy) < ROUGH
                && [0.5, 1.0].iter().all(|part| {
                    plane
                        .ring(sx, sy, radius * part)
                        .all(|(x, y)| plane.at(rough, x, y) < ROUGH)
                })
                && spots.iter().all(|other| {
                    distance([other.x as f32, other.y as f32], sx, sy)
                        > radius + HEAL_REACH * other.sigma * 0.8
                })
        })
        .map(|(sx, sy)| {
            let samples: Vec<f32> = [0.4, 0.8]
                .iter()
                .flat_map(|part| plane.ring(sx, sy, radius * part))
                .map(|(x, y)| plane.at(luma, x, y))
                .collect();
            let mean = samples.iter().sum::<f32>() / samples.len() as f32;
            let spread =
                samples.iter().map(|v| (v - mean).abs()).sum::<f32>() / samples.len() as f32;
            (spread + 0.3 * (mean - own).abs(), (sx, sy))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, at)| at)
}

pub fn find_blemishes(
    image: &DynamicImage,
    face: &DetectedFace,
    to_frame: &Affine,
) -> Vec<Blemish> {
    let region = face_region(face, image.width(), image.height());
    let (left, top) = (region.0, region.1);
    if region.2 <= left || region.3 <= top {
        return Vec::new();
    }
    let mask = face_parts_mask(image, face, &[FacePart::FaceSkin], region);
    let reach = AREA * face.size;
    let near = |center: f32, limit: u32| (center - reach).clamp(0.0, limit as f32) as u32;
    let far = |center: f32, limit: u32| (center + reach).clamp(0.0, limit as f32) as u32;
    let (x0, y0) = (
        near(face.center[0], image.width()).max(left),
        near(face.center[1], image.height()).max(top),
    );
    let (x1, y1) = (
        far(face.center[0], image.width()).min(region.2),
        far(face.center[1], image.height()).min(region.3),
    );
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let scale = (WORK_FACE / face.size).min(1.0);
    let w = (((x1 - x0) as f32 * scale) as u32).max(1);
    let h = (((y1 - y0) as f32 * scale) as u32).max(1);
    let rgb = image
        .crop_imm(x0, y0, x1 - x0, y1 - y0)
        .resize_exact(w, h, imageops::FilterType::Triangle)
        .to_rgb32f();
    let skin: Vec<f32> = imageops::resize(
        &imageops::crop_imm(&mask, x0 - left, y0 - top, x1 - x0, y1 - y0).to_image(),
        w,
        h,
        imageops::FilterType::Triangle,
    )
    .iter()
    .map(|v| *v as f32 / 255.0)
    .collect();
    let plane = Plane {
        w: w as usize,
        h: h as usize,
    };
    let size = face.size * scale;
    // The mask dips on dark spots themselves, so a spot is judged by the skin around it.
    let support = blurred(skin.clone(), plane.w, plane.h, SKIN_SOFTNESS * size);
    let luma: Vec<f32> = rgb
        .pixels()
        .map(|p| 255.0 * (0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]))
        .collect();
    let rough = roughness(&plane, &luma, &support, size);
    let red: Vec<f32> = rgb.pixels().map(|p| 255.0 * (p[0] - p[1])).collect();
    let tone: Vec<f32> = luma
        .iter()
        .zip(&red)
        .map(|(l, r)| l - REDNESS * r)
        .collect();

    let responses: Vec<(f32, Vec<f32>)> = SCALES
        .par_iter()
        .map(|part| {
            let sigma = (part * size).max(0.8);
            let inner = plane.skin_blur(&tone, &skin, sigma);
            let outer = plane.skin_blur(&tone, &skin, sigma * SURROUND);
            let response = outer.iter().zip(&inner).map(|(o, i)| o - i).collect();
            (sigma, response)
        })
        .collect();

    let point = |index: usize| {
        let [x, y] = face.landmarks[index];
        [(x - x0 as f32) * scale, (y - y0 as f32) * scale]
    };
    let nose = bounds(&NOSE.map(point));
    let on_feature = |x: f32, y: f32, sigma: f32| {
        let near = |points: &[usize], reach: f32| {
            points
                .iter()
                .any(|&index| distance(point(index), x, y) < reach * size)
        };
        let on_nose = x > nose.0[0] && x < nose.1[0] && y > nose.0[1] && y < nose.1[1];
        near(&NOSTRILS, NOSTRIL_REACH)
            || near(&MOUTH_CORNERS, MOUTH_REACH)
            || near(&EYES, EYE_REACH)
            || (on_nose && sigma > WIDE_SPOT * size)
    };

    let mut peaks: Vec<(f32, usize, usize, usize)> = Vec::new();
    for y in 1..plane.h.saturating_sub(1) {
        for x in 1..plane.w - 1 {
            let index = y * plane.w + x;
            if support[index] < MIN_SKIN {
                continue;
            }
            let (level, value) = responses
                .iter()
                .map(|(_, response)| response[index])
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or_default();
            let response = &responses[level].1;
            let is_peak = value >= MIN_CONTRAST
                && [-1isize, 0, 1].iter().all(|dy| {
                    let row = (index as isize + dy * plane.w as isize) as usize;
                    response[row - 1..=row + 1].iter().all(|v| *v <= value)
                });
            if is_peak {
                peaks.push((value, x, y, level));
            }
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));

    let surroundings = plane.skin_blur(&luma, &skin, BACKDROP * size);
    let mut spots: Vec<Spot> = Vec::new();
    for (contrast, x, y, level) in peaks {
        let (sigma, response) = (responses[level].0, &responses[level].1);
        let (fx, fy) = (x as f32, y as f32);
        let step = sigma.round().max(1.0) as usize;
        let roundness = plane.roundness(response, x, y, step);
        if roundness < MIN_ROUNDNESS
            || !plane.all_skin(&support, fx, fy, 2.0 * sigma)
            || on_feature(fx, fy, sigma)
            // One rough side is allowed: it is often just the next spot.
            || plane
                .ring(fx, fy, 2.0 * sigma + 3.0 * DETAIL * size)
                .filter(|&(x, y)| plane.at(&rough, x, y) >= ROUGH)
                .count()
                > 1
            || spots.iter().any(|spot| {
                distance([spot.x as f32, spot.y as f32], fx, fy)
                    < (SEPARATION * size).max(HEAL_REACH * spot.sigma)
            })
        {
            continue;
        }
        let index = y * plane.w + x;
        let drop = (surroundings[index] - luma[index]) / surroundings[index].max(1.0);
        let redder = (red[index]
            - plane
                .ring(fx, fy, 3.0 * sigma)
                .map(|(x, y)| plane.at(&red, x, y))
                .sum::<f32>()
                / 8.0)
            / (surroundings[index] - luma[index]).max(1.0);
        spots.push(Spot {
            x,
            y,
            sigma,
            contrast,
            is_mole: drop > MOLE_DROP && redder < MOLE_REDNESS,
        });
        if spots.len() == MAX_SPOTS {
            break;
        }
    }

    let to_image = |x: f32, y: f32| {
        apply(
            to_frame,
            (
                (x0 as f32 + (x + 0.5) / scale - 0.5) as f64,
                (y0 as f32 + (y + 0.5) / scale - 0.5) as f64,
            ),
        )
    };
    spots
        .iter()
        .filter_map(|spot| {
            let source = heal_source(&plane, &luma, &surroundings, &support, &rough, &spots, spot)?;
            let (x, y) = to_image(spot.x as f32, spot.y as f32);
            let (source_x, source_y) = to_image(source.0, source.1);
            Some(Blemish {
                x,
                y,
                source_x,
                source_y,
                size: 2.0 * HEAL_REACH * spot.sigma / scale,
                feather: HEAL_FEATHER,
                score: ((spot.contrast - MIN_CONTRAST) / (FULL_CONTRAST - MIN_CONTRAST)).min(1.0),
                is_mole: spot.is_mole,
            })
        })
        .collect()
}
