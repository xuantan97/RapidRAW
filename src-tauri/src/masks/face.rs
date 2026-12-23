use std::f32::consts::FRAC_PI_2;
use std::sync::Mutex;

use anyhow::Result;
use image::{DynamicImage, GenericImageView, GrayImage, ImageBuffer, Luma, RgbImage, imageops};
use ndarray::Array4;
use ort::session::Session;
use ort::value::Tensor;
use rayon::prelude::*;
use serde::Serialize;

use crate::ai::guided_filter::fast_color_guided_filter;

const LANDMARK_INPUT_SIZE: usize = 256;
const LANDMARK_COUNT: usize = 478;
const LANDMARK_MARGIN: f32 = 1.5;
const LANDMARK_PASSES: usize = 4;
const LANDMARK_CONVERGED_SCORE: f32 = 12.0;
const FACE_PRESENCE_THRESHOLD: f32 = 6.0;
const DUPLICATE_BOX_OVERLAP: f32 = 0.5;
const DUPLICATE_FACE_DISTANCE: f32 = 0.3;
const SEGMENTER_INPUT_SIZE: usize = 256;
const SEGMENTER_CLASSES: usize = 6;
const SEGMENTER_SPAN: f32 = 2.6;
const SEGMENTER_OFFSET: f32 = 0.2;
const SEGMENTER_OUTPUTS: [usize; 3] = [1, 3, 2];
const BODY_SPAN: f32 = 6.0;
const BODY_OFFSET: f32 = 2.0;
const BODY_WORK_SIZE: f32 = 1024.0;
const BODY_REFINE_DIVISOR: f32 = 8.0;
const BODY_REFINE_RADIUS: [f32; 2] = [2.0, 16.0];
const SEGMENT_LOW: f32 = 0.3;
const SEGMENT_HIGH: f32 = 0.7;
const CROP_MARGIN: f32 = 0.6;
const CROP_MARGIN_BOTTOM: f32 = 1.2;
const WORK_SIZE: f32 = 768.0;
const OVAL_EXPANSION: f32 = 1.12;
const OVAL_SOFTNESS: f32 = 0.03;
const CHEEK_SOFTNESS: f32 = 0.05;
const UNDER_EYE_SOFTNESS: f32 = 0.015;
const NECK_OFFSET: f32 = 0.7;
const NECK_RADIUS: [f32; 2] = [0.4, 0.3];
const BARE_LEG_REACH: f32 = 0.6;
const BARE_LEG_SHARE: [f32; 2] = [0.35, 0.55];
const LEGS_ABOVE: [f32; 2] = [1.5, 2.0];
const LEGS_BELOW: [f32; 2] = [5.4, 5.8];
const EDGE_FADE: f32 = 0.03;
const REFINE_DIVISOR: f32 = 60.0;
const REFINE_EPS: f32 = 0.001;
const SUPERSAMPLING: usize = 4;

const RIGHT_EYE_CORNER: usize = 33;
const LEFT_EYE_CORNER: usize = 263;
const LIPS_OUTER: [usize; 20] = [
    61, 185, 40, 39, 37, 0, 267, 269, 270, 409, 291, 375, 321, 405, 314, 17, 84, 181, 91, 146,
];
const LIPS_INNER: [usize; 20] = [
    78, 191, 80, 81, 82, 13, 312, 311, 310, 415, 308, 324, 318, 402, 317, 14, 87, 178, 88, 95,
];
const LEFT_EYE: [usize; 16] = [
    263, 249, 390, 373, 374, 380, 381, 382, 362, 398, 384, 385, 386, 387, 388, 466,
];
const RIGHT_EYE: [usize; 16] = [
    33, 7, 163, 144, 145, 153, 154, 155, 133, 173, 157, 158, 159, 160, 161, 246,
];
const LEFT_BROW: [usize; 10] = [276, 283, 282, 295, 285, 336, 296, 334, 293, 300];
const RIGHT_BROW: [usize; 10] = [46, 53, 52, 65, 55, 107, 66, 105, 63, 70];
pub(super) const NOSE: [usize; 26] = [
    168, 6, 197, 195, 5, 4, 1, 19, 94, 2, 98, 97, 326, 327, 294, 278, 344, 440, 275, 45, 220, 115,
    48, 64, 193, 417,
];
const FACE_OVAL: [usize; 36] = [
    10, 338, 297, 332, 284, 251, 389, 356, 454, 323, 361, 288, 397, 365, 379, 378, 400, 377, 152,
    148, 176, 149, 150, 136, 172, 58, 132, 93, 234, 127, 162, 21, 54, 103, 67, 109,
];
const RIGHT_CHEEK: [usize; 8] = [116, 117, 118, 101, 36, 205, 187, 123];
const LEFT_CHEEK: [usize; 8] = [345, 346, 347, 330, 266, 425, 411, 352];
const RIGHT_UNDER_EYE: [usize; 13] = [25, 110, 24, 23, 22, 26, 112, 121, 120, 119, 118, 228, 31];
const LEFT_UNDER_EYE: [usize; 13] = [
    255, 339, 254, 253, 252, 256, 341, 350, 349, 348, 347, 448, 261,
];
const LEFT_IRIS: [usize; 5] = [473, 474, 475, 476, 477];
const RIGHT_IRIS: [usize; 5] = [468, 469, 470, 471, 472];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FacePart {
    FaceSkin,
    BodySkin,
    Eyebrows,
    EyeWhites,
    Iris,
    Lips,
    Teeth,
    Nose,
    Hair,
    Cheeks,
    UnderEyes,
    Neck,
    Arms,
    Legs,
}

impl FacePart {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "faceSkin" => Some(FacePart::FaceSkin),
            "bodySkin" => Some(FacePart::BodySkin),
            "eyebrows" => Some(FacePart::Eyebrows),
            "eyeWhites" => Some(FacePart::EyeWhites),
            "iris" => Some(FacePart::Iris),
            "lips" => Some(FacePart::Lips),
            "teeth" => Some(FacePart::Teeth),
            "nose" => Some(FacePart::Nose),
            "hair" => Some(FacePart::Hair),
            "cheeks" => Some(FacePart::Cheeks),
            "underEyes" => Some(FacePart::UnderEyes),
            "neck" => Some(FacePart::Neck),
            "arms" => Some(FacePart::Arms),
            "legs" => Some(FacePart::Legs),
            _ => None,
        }
    }

    pub fn is_body_region(self) -> bool {
        matches!(self, FacePart::Neck | FacePart::Arms | FacePart::Legs)
    }

    fn is_body(self) -> bool {
        self == FacePart::BodySkin || self.is_body_region()
    }
}

#[derive(Clone, Copy)]
struct FaceFrame {
    center: [f32; 2],
    side: f32,
    angle: f32,
}

fn rotate([x, y]: [f32; 2], angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [cos * x - sin * y, sin * x + cos * y]
}

impl FaceFrame {
    fn to_image(self, size: usize, x: f32, y: f32) -> [f32; 2] {
        let k = self.side / size as f32;
        let half = size as f32 / 2.0;
        let [dx, dy] = rotate([(x - half) * k, (y - half) * k], self.angle);
        [self.center[0] + dx, self.center[1] + dy]
    }

    fn to_frame(self, size: usize, p: [f32; 2]) -> [f32; 2] {
        let k = size as f32 / self.side;
        let half = size as f32 / 2.0;
        let [dx, dy] = rotate([p[0] - self.center[0], p[1] - self.center[1]], -self.angle);
        [dx * k + half, dy * k + half]
    }
}

pub struct DetectedFace {
    pub(super) landmarks: Vec<[f32; 2]>,
    pub(super) center: [f32; 2],
    angle: f32,
    pub(super) size: f32,
    segment_frame: FaceFrame,
    hair: Vec<f32>,
    skin: Vec<f32>,
}

pub struct FaceAnalysis {
    pub path_hash: String,
    pub faces: Vec<DetectedFace>,
    body: Vec<(FaceFrame, Vec<f32>)>,
}

#[derive(Serialize)]
pub struct FaceInfo {
    index: usize,
    center: [f32; 2],
    size: f32,
    angle: f32,
}

impl FaceAnalysis {
    pub fn infos(&self) -> Vec<FaceInfo> {
        self.faces
            .iter()
            .enumerate()
            .map(|(index, face)| FaceInfo {
                index,
                center: face.center,
                size: face.size,
                angle: face.angle,
            })
            .collect()
    }
}

fn inside(x: f32, y: f32, width: usize, height: usize) -> bool {
    x >= -0.5 && y >= -0.5 && x <= width as f32 - 0.5 && y <= height as f32 - 0.5
}

fn bilinear(x: f32, y: f32, width: usize, height: usize) -> [(usize, f32); 4] {
    let x = x.clamp(0.0, (width - 1) as f32);
    let y = y.clamp(0.0, (height - 1) as f32);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    [
        (y0 * width + x0, (1.0 - fx) * (1.0 - fy)),
        (y0 * width + x1, fx * (1.0 - fy)),
        (y1 * width + x0, (1.0 - fx) * fy),
        (y1 * width + x1, fx * fy),
    ]
}

fn sample_rgb(image: &RgbImage, x: f32, y: f32, replicate: bool) -> [f32; 3] {
    let (w, h) = (image.width() as usize, image.height() as usize);
    if !replicate && !inside(x, y, w, h) {
        return [0.0; 3];
    }
    let taps = bilinear(x, y, w, h);
    let raw = image.as_raw();
    std::array::from_fn(|c| taps.iter().map(|&(i, k)| raw[i * 3 + c] as f32 * k).sum())
}

fn frame_tensor(
    image: &RgbImage,
    frame: &FaceFrame,
    size: usize,
    replicate: bool,
    normalize: impl Fn(f32) -> f32 + Sync,
) -> Array4<f32> {
    let mut tensor = Array4::<f32>::zeros((1, size, size, 3));
    tensor
        .as_slice_mut()
        .unwrap()
        .par_chunks_mut(size * 3)
        .enumerate()
        .for_each(|(y, row)| {
            for x in 0..size {
                let [sx, sy] = frame.to_image(size, x as f32, y as f32);
                let rgb = sample_rgb(image, sx, sy, replicate);
                for c in 0..3 {
                    row[x * 3 + c] = normalize(rgb[c]);
                }
            }
        });
    tensor
}

fn run_landmarks(
    session: &Mutex<Session>,
    image: &RgbImage,
    frame: &FaceFrame,
) -> Result<(Vec<[f32; 2]>, f32)> {
    let tensor = frame_tensor(image, frame, LANDMARK_INPUT_SIZE, false, |v| v / 255.0);
    let mut session = session.lock().unwrap();
    let outputs = session.run(ort::inputs![Tensor::from_array(tensor)?])?;
    let points = outputs[0].try_extract_array::<f32>()?;
    let score = outputs[1]
        .try_extract_array::<f32>()?
        .iter()
        .next()
        .copied()
        .unwrap_or(f32::MIN);
    let points: Vec<f32> = points.iter().copied().collect();
    let landmarks = (0..LANDMARK_COUNT)
        .map(|i| frame.to_image(LANDMARK_INPUT_SIZE, points[i * 3], points[i * 3 + 1]))
        .collect();
    Ok((landmarks, score))
}

fn upright_extent(landmarks: &[[f32; 2]], angle: f32) -> ([f32; 2], f32) {
    let (min, max) = bounds(landmarks);
    let center = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    let upright: Vec<[f32; 2]> = landmarks
        .iter()
        .map(|p| rotate([p[0] - center[0], p[1] - center[1]], -angle))
        .collect();
    let (lo, hi) = bounds(&upright);
    (center, (hi[0] - lo[0]).max(hi[1] - lo[1]))
}

pub(super) fn bounds(points: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
    points
        .iter()
        .fold(([f32::MAX; 2], [f32::MIN; 2]), |(min, max), p| {
            (
                [min[0].min(p[0]), min[1].min(p[1])],
                [max[0].max(p[0]), max[1].max(p[1])],
            )
        })
}

fn fit_landmarks(
    session: &Mutex<Session>,
    image: &RgbImage,
    face_box: [f32; 4],
    angle: f32,
) -> Result<(Vec<[f32; 2]>, f32, f32)> {
    let mut frame = FaceFrame {
        center: [
            (face_box[0] + face_box[2]) / 2.0,
            (face_box[1] + face_box[3]) / 2.0,
        ],
        side: (face_box[2] - face_box[0]).max(face_box[3] - face_box[1]) * LANDMARK_MARGIN,
        angle,
    };
    let (landmarks, score) = run_landmarks(session, image, &frame)?;
    let mut best = (landmarks, score, angle);
    let mut current = best.0.clone();
    for _ in 1..LANDMARK_PASSES {
        let (right, left) = (current[RIGHT_EYE_CORNER], current[LEFT_EYE_CORNER]);
        let angle = (left[1] - right[1]).atan2(left[0] - right[0]);
        let (center, extent) = upright_extent(&current, angle);
        frame = FaceFrame {
            center,
            side: extent * LANDMARK_MARGIN,
            angle,
        };
        let (landmarks, score) = run_landmarks(session, image, &frame)?;
        current = landmarks;
        if score > best.1 {
            best = (current.clone(), score, angle);
        }
        if score > LANDMARK_CONVERGED_SCORE {
            break;
        }
    }
    Ok(best)
}

fn run_segmenter(
    session: &Mutex<Session>,
    image: &RgbImage,
    frame: &FaceFrame,
) -> Result<[Vec<f32>; 3]> {
    let tensor = frame_tensor(image, frame, SEGMENTER_INPUT_SIZE, true, |v| {
        v / 127.5 - 1.0
    });
    let mut session = session.lock().unwrap();
    let outputs = session.run(ort::inputs![Tensor::from_array(tensor)?])?;
    let logits = outputs[0].try_extract_array::<f32>()?;
    let logits = logits
        .as_slice()
        .ok_or_else(|| anyhow::anyhow!("Unexpected face segmentation output layout"))?;
    let mut probabilities: [Vec<f32>; 3] = Default::default();
    for classes in logits.as_chunks::<SEGMENTER_CLASSES>().0 {
        let max = classes.iter().fold(f32::MIN, |m, &v| m.max(v));
        let sum: f32 = classes.iter().map(|&v| (v - max).exp()).sum();
        for (out, &class) in probabilities.iter_mut().zip(&SEGMENTER_OUTPUTS) {
            out.push((classes[class] - max).exp() / sum);
        }
    }
    Ok(probabilities)
}

fn box_overlap(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let smaller = ((a[2] - a[0]) * (a[3] - a[1])).min((b[2] - b[0]) * (b[3] - b[1]));
    w * h / smaller.max(f32::EPSILON)
}

pub struct FittedFace {
    landmarks: Vec<[f32; 2]>,
    center: [f32; 2],
    angle: f32,
    size: f32,
}

fn eye_aspect(landmarks: &[[f32; 2]], corners: [usize; 2], lids: [[usize; 2]; 2]) -> f32 {
    let distance = |a: usize, b: usize| {
        (landmarks[a][0] - landmarks[b][0]).hypot(landmarks[a][1] - landmarks[b][1])
    };
    let height: f32 = lids
        .iter()
        .map(|&[upper, lower]| distance(upper, lower))
        .sum();
    height / (2.0 * distance(corners[0], corners[1])).max(f32::EPSILON)
}

impl FittedFace {
    pub fn eye_openness(&self) -> f32 {
        let right = eye_aspect(&self.landmarks, [33, 133], [[160, 144], [158, 153]]);
        let left = eye_aspect(&self.landmarks, [362, 263], [[385, 380], [387, 373]]);
        right.max(left)
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    pub fn eye_bounds(&self) -> ([f32; 2], [f32; 2]) {
        let eyes: Vec<[f32; 2]> = RIGHT_EYE
            .iter()
            .chain(&LEFT_EYE)
            .map(|&i| self.landmarks[i])
            .collect();
        bounds(&eyes)
    }
}

pub fn fit_faces(
    rgb: &RgbImage,
    detections: &[(f32, [f32; 4])],
    landmark_session: &Mutex<Session>,
    base_angle: f32,
) -> Result<Vec<FittedFace>> {
    let (width, height) = rgb.dimensions();
    let mut boxes: Vec<[f32; 4]> = Vec::new();
    for (_, b) in detections {
        let b = [
            b[0] * width as f32,
            b[1] * height as f32,
            b[2] * width as f32,
            b[3] * height as f32,
        ];
        if !boxes
            .iter()
            .any(|kept| box_overlap(kept, &b) > DUPLICATE_BOX_OVERLAP)
        {
            boxes.push(b);
        }
    }

    let mut faces: Vec<FittedFace> = Vec::new();
    for face_box in boxes {
        let mut fitted = None;
        for quarter in 0..4 {
            let angle = base_angle + quarter as f32 * FRAC_PI_2;
            let (landmarks, score, angle) = fit_landmarks(landmark_session, rgb, face_box, angle)?;
            if score >= FACE_PRESENCE_THRESHOLD {
                fitted = Some((landmarks, angle));
                break;
            }
        }
        let Some((landmarks, angle)) = fitted else {
            continue;
        };

        let (center, size) = upright_extent(&landmarks, angle);
        if faces.iter().any(|face| {
            (face.center[0] - center[0]).hypot(face.center[1] - center[1])
                < DUPLICATE_FACE_DISTANCE * size.max(face.size)
        }) {
            continue;
        }
        faces.push(FittedFace {
            landmarks,
            center,
            angle,
            size,
        });
    }
    Ok(faces)
}

pub fn analyze_faces(
    image: &DynamicImage,
    detections: &[(f32, [f32; 4])],
    landmark_session: &Mutex<Session>,
    segmenter_session: &Mutex<Session>,
    base_angle: f32,
    path_hash: String,
) -> Result<FaceAnalysis> {
    let (width, height) = image.dimensions();
    let mut analysis = FaceAnalysis {
        path_hash,
        faces: Vec::new(),
        body: Vec::new(),
    };
    if detections.is_empty() {
        return Ok(analysis);
    }
    let rgb = image.to_rgb8();

    for FittedFace {
        landmarks,
        center,
        angle,
        size,
    } in fit_faces(&rgb, detections, landmark_session, base_angle)?
    {
        let [dx, dy] = rotate([0.0, SEGMENTER_OFFSET * size], angle);
        let segment_frame = FaceFrame {
            center: [center[0] + dx, center[1] + dy],
            side: size * SEGMENTER_SPAN,
            angle,
        };
        let [hair, skin, _] = run_segmenter(segmenter_session, &rgb, &segment_frame)?;
        let [dx, dy] = rotate([0.0, BODY_OFFSET * size], angle);
        let body_frame = FaceFrame {
            center: [center[0] + dx, center[1] + dy],
            side: size * BODY_SPAN,
            angle,
        };
        let [_, _, body] = run_segmenter(segmenter_session, &rgb, &body_frame)?;
        analysis.body.push((body_frame, body));
        analysis.faces.push(DetectedFace {
            landmarks,
            center,
            angle,
            size,
            segment_frame,
            hair,
            skin,
        });
    }
    analysis
        .faces
        .sort_by(|a, b| a.center[0].total_cmp(&b.center[0]));
    if !analysis.faces.is_empty() {
        let frame = FaceFrame {
            center: [width as f32 / 2.0, height as f32 / 2.0],
            side: width.max(height) as f32,
            angle: base_angle,
        };
        let [_, _, body] = run_segmenter(segmenter_session, &rgb, &frame)?;
        analysis.body.push((frame, body));
    }
    Ok(analysis)
}

fn rasterize(
    width: usize,
    height: usize,
    (top, bottom): (f32, f32),
    spans: impl Fn(f32) -> Vec<[f32; 2]> + Sync,
) -> Vec<f32> {
    let mut mask = vec![0.0; width * height];
    let y0 = (top.floor().max(0.0) as usize).min(height);
    let y1 = (bottom.ceil().max(0.0) as usize + 1).min(height);
    let samples = (width * SUPERSAMPLING) as f32;
    let scale = SUPERSAMPLING as f32;
    mask.par_chunks_mut(width)
        .enumerate()
        .skip(y0)
        .take(y1.saturating_sub(y0))
        .for_each(|(y, row)| {
            for sy in 0..SUPERSAMPLING {
                for [a, b] in spans(y as f32 + (sy as f32 + 0.5) / scale - 0.5) {
                    let start = ((a + 0.5) * scale - 0.5).ceil().clamp(0.0, samples) as usize;
                    let end = ((b + 0.5) * scale - 0.5).ceil().clamp(0.0, samples) as usize;
                    for n in start..end {
                        row[n / SUPERSAMPLING] += 1.0 / (scale * scale);
                    }
                }
            }
        });
    mask
}

fn polygon_mask(width: usize, height: usize, polygon: &[[f32; 2]]) -> Vec<f32> {
    let (min, max) = bounds(polygon);
    let n = polygon.len();
    rasterize(width, height, (min[1], max[1]), |y| {
        let mut crossings: Vec<f32> = (0..n)
            .map(|i| (polygon[i], polygon[(i + n - 1) % n]))
            .filter(|(a, b)| (a[1] > y) != (b[1] > y))
            .map(|(a, b)| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
            .collect();
        crossings.sort_by(f32::total_cmp);
        crossings.as_chunks::<2>().0.to_vec()
    })
}

fn convex_hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut points = points.to_vec();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut hull: Vec<[f32; 2]> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let ordered: Box<dyn Iterator<Item = &[f32; 2]>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in ordered {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

fn scaled_polygon(points: &[[f32; 2]], scale: f32) -> Vec<[f32; 2]> {
    let n = points.len() as f32;
    let cx = points.iter().map(|p| p[0]).sum::<f32>() / n;
    let cy = points.iter().map(|p| p[1]).sum::<f32>() / n;
    points
        .iter()
        .map(|p| [cx + (p[0] - cx) * scale, cy + (p[1] - cy) * scale])
        .collect()
}

fn disc_mask(width: usize, height: usize, landmarks: &[[f32; 2]], iris: &[usize]) -> Vec<f32> {
    let c = landmarks[iris[0]];
    let r = iris[1..]
        .iter()
        .map(|&i| (landmarks[i][0] - c[0]).hypot(landmarks[i][1] - c[1]))
        .sum::<f32>()
        / (iris.len() - 1) as f32;
    rasterize(width, height, (c[1] - r, c[1] + r), |y| {
        let half = (r * r - (y - c[1]) * (y - c[1])).max(0.0).sqrt();
        vec![[c[0] - half, c[0] + half]]
    })
}

fn to_gray(values: &[f32], width: usize, height: usize) -> GrayImage {
    GrayImage::from_raw(
        width as u32,
        height as u32,
        values
            .iter()
            .map(|&v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect(),
    )
    .unwrap()
}

fn from_gray(image: &GrayImage) -> Vec<f32> {
    image.as_raw().iter().map(|&v| v as f32 / 255.0).collect()
}

fn refine(guide: &RgbImage, mask: &[f32], radius: usize) -> Vec<f32> {
    let (width, height) = guide.dimensions();
    from_gray(&fast_color_guided_filter(
        guide,
        &to_gray(mask, width as usize, height as usize),
        radius.max(1),
        REFINE_EPS,
    ))
}

fn sharpen(probabilities: &[f32]) -> Vec<f32> {
    probabilities
        .iter()
        .map(|&p| (p - SEGMENT_LOW) / (SEGMENT_HIGH - SEGMENT_LOW))
        .collect()
}

fn maximum(a: &mut [f32], b: &[f32]) {
    a.iter_mut().zip(b).for_each(|(a, &b)| *a = a.max(b));
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    let mid = values.len() / 2;
    values.select_nth_unstable_by(mid, f32::total_cmp);
    Some(values[mid])
}

fn teeth_mask(rgb: &RgbImage, luma: &[f32], lips: &[f32], mouth: &[f32]) -> Vec<f32> {
    let saturation: Vec<f32> = rgb
        .pixels()
        .map(|p| {
            let max = p.0.iter().copied().max().unwrap_or(0) as f32;
            let min = p.0.iter().copied().min().unwrap_or(0) as f32;
            if max > 0.0 { (max - min) / max } else { 0.0 }
        })
        .collect();
    let lip_pixels = || {
        lips.iter()
            .enumerate()
            .filter(|&(_, &v)| v > 0.5)
            .map(|(i, _)| i)
    };
    let (Some(lip_luma), Some(lip_saturation)) = (
        median(lip_pixels().map(|i| luma[i]).collect()),
        median(lip_pixels().map(|i| saturation[i]).collect()),
    ) else {
        return vec![0.0; mouth.len()];
    };
    mouth
        .iter()
        .zip(luma)
        .zip(&saturation)
        .map(|((&m, &l), &s)| {
            let bright = ((l - lip_luma - 0.04) / 0.12).clamp(0.0, 1.0);
            let pale = ((lip_saturation * 0.9 + 0.05 - s) / 0.15).clamp(0.0, 1.0);
            m * bright * pale
        })
        .collect()
}

pub(super) fn face_region(face: &DetectedFace, width: u32, height: u32) -> (u32, u32, u32, u32) {
    let near = (0.5 + CROP_MARGIN) * face.size;
    let far = (0.5 + CROP_MARGIN_BOTTOM) * face.size;
    let corners: Vec<[f32; 2]> = [[-near, -near], [near, -near], [-near, far], [near, far]]
        .into_iter()
        .map(|corner| {
            let [dx, dy] = rotate(corner, face.angle);
            [face.center[0] + dx, face.center[1] + dy]
        })
        .collect();
    let (min, max) = bounds(&corners);
    (
        min[0].floor().clamp(0.0, width as f32) as u32,
        min[1].floor().clamp(0.0, height as f32) as u32,
        max[0].ceil().clamp(0.0, width as f32) as u32,
        max[1].ceil().clamp(0.0, height as f32) as u32,
    )
}

pub(super) fn face_parts_mask(
    image: &DynamicImage,
    face: &DetectedFace,
    parts: &[FacePart],
    region: (u32, u32, u32, u32),
) -> GrayImage {
    let (x0, y0, x1, y1) = region;
    let (crop_w, crop_h) = (x1 - x0, y1 - y0);
    let scale = (WORK_SIZE / crop_w.max(crop_h) as f32).min(1.0);
    let w = ((crop_w as f32 * scale).round() as usize).max(1);
    let h = ((crop_h as f32 * scale).round() as usize).max(1);

    let crop = image.crop_imm(x0, y0, crop_w, crop_h);
    let guide_full = crop.to_rgb8();
    let work = crop.resize_exact(w as u32, h as u32, imageops::FilterType::Triangle);
    let work_rgb = work.to_rgb8();
    let luma = from_gray(&work.to_luma8());

    let points: Vec<[f32; 2]> = face
        .landmarks
        .iter()
        .map(|p| [(p[0] - x0 as f32) * scale, (p[1] - y0 as f32) * scale])
        .collect();
    let select = |indices: &[usize]| indices.iter().map(|&i| points[i]).collect::<Vec<_>>();
    let size = face.size * scale;
    let radius = (size / REFINE_DIVISOR).round().max(1.0) as usize;
    let fine_radius = (radius / 2).max(1);

    let pair = |mut left: Vec<f32>, right: &[f32]| {
        maximum(&mut left, right);
        left
    };
    let polygons = |a: &[usize], b: &[usize]| {
        pair(
            polygon_mask(w, h, &select(a)),
            &polygon_mask(w, h, &select(b)),
        )
    };
    let eyes = polygons(&LEFT_EYE, &RIGHT_EYE);
    let brows = polygons(&LEFT_BROW, &RIGHT_BROW);
    let mut iris = pair(
        disc_mask(w, h, &points, &LEFT_IRIS),
        &disc_mask(w, h, &points, &RIGHT_IRIS),
    );
    iris.iter_mut().zip(&eyes).for_each(|(i, &e)| *i *= e);
    let lips_outer = polygon_mask(w, h, &select(&LIPS_OUTER));
    let mouth = polygon_mask(w, h, &select(&LIPS_INNER));
    let lips: Vec<f32> = lips_outer
        .iter()
        .zip(&mouth)
        .map(|(&o, &i)| (o - i).max(0.0))
        .collect();

    let soften = |mask: Vec<f32>, softness: f32| blurred(mask, w, h, size * softness);
    let face_skin = || -> Vec<f32> {
        let oval = scaled_polygon(&select(&FACE_OVAL), OVAL_EXPANSION);
        let oval = soften(polygon_mask(w, h, &oval), OVAL_SOFTNESS);
        let skin: Vec<f32> =
            segment_probabilities(&face.segment_frame, &face.skin, w, h, x0, y0, scale)
                .iter()
                .zip(&oval)
                .map(|(&s, &o)| s * o)
                .collect();
        let features = refine(
            &work_rgb,
            &pair(pair(brows.clone(), &eyes), &lips_outer),
            fine_radius,
        );
        refine(&work_rgb, &sharpen(&skin), radius * 2)
            .iter()
            .zip(&features)
            .map(|(&s, &f)| s * (1.0 - f))
            .collect()
    };
    let on_skin = |mask: Vec<f32>, softness: f32| -> Vec<f32> {
        soften(mask, softness)
            .iter()
            .zip(&face_skin())
            .map(|(&m, &s)| m * s)
            .collect()
    };

    let mut combined = vec![0.0; w * h];
    for &part in parts {
        let mask = match part {
            FacePart::EyeWhites => {
                let refined = refine(&work_rgb, &eyes, fine_radius);
                let iris = refine(&work_rgb, &iris, fine_radius);
                refined
                    .iter()
                    .zip(&iris)
                    .map(|(&e, &i)| (e - i).max(0.0))
                    .collect()
            }
            FacePart::Iris => refine(&work_rgb, &iris, fine_radius),
            FacePart::Eyebrows => refine(&work_rgb, &brows, radius),
            FacePart::Lips => refine(&work_rgb, &lips, radius),
            FacePart::Teeth => {
                let inner = polygon_mask(w, h, &scaled_polygon(&select(&LIPS_INNER), 0.95));
                let teeth = teeth_mask(&work_rgb, &luma, &lips, &inner);
                refine(&work_rgb, &teeth, fine_radius)
                    .iter()
                    .zip(&inner)
                    .map(|(&t, &m)| t * m)
                    .collect()
            }
            FacePart::Nose => refine(
                &work_rgb,
                &polygon_mask(w, h, &convex_hull(&select(&NOSE))),
                radius * 2,
            ),
            FacePart::BodySkin | FacePart::Neck | FacePart::Arms | FacePart::Legs => continue,
            FacePart::Hair => refine(
                &work_rgb,
                &sharpen(&segment_probabilities(
                    &face.segment_frame,
                    &face.hair,
                    w,
                    h,
                    x0,
                    y0,
                    scale,
                )),
                radius * 2,
            ),
            FacePart::FaceSkin => face_skin(),
            FacePart::Cheeks => on_skin(polygons(&LEFT_CHEEK, &RIGHT_CHEEK), CHEEK_SOFTNESS),
            FacePart::UnderEyes => on_skin(
                polygons(&LEFT_UNDER_EYE, &RIGHT_UNDER_EYE),
                UNDER_EYE_SOFTNESS,
            ),
        };
        maximum(&mut combined, &mask);
    }

    let fade = EDGE_FADE * size;
    let fades = [x0 > 0, y0 > 0, x1 < image.width(), y1 < image.height()];
    combined.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, v) in row.iter_mut().enumerate() {
            let distances = [x as f32, y as f32, (w - 1 - x) as f32, (h - 1 - y) as f32];
            let edge = distances
                .iter()
                .zip(fades)
                .filter(|&(_, faded)| faded)
                .fold(1.0f32, |acc, (&d, _)| acc.min(d / fade.max(1.0)));
            *v *= edge.min(1.0);
        }
    });

    let combined = to_gray(&combined, w, h);
    if (w as u32, h as u32) == (crop_w, crop_h) {
        combined
    } else {
        fast_color_guided_filter(&guide_full, &combined, fine_radius, REFINE_EPS)
    }
}

fn segment_probabilities(
    frame: &FaceFrame,
    grid: &[f32],
    width: usize,
    height: usize,
    x0: u32,
    y0: u32,
    scale: f32,
) -> Vec<f32> {
    let mut values = vec![0.0; width * height];
    values
        .par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, out) in row.iter_mut().enumerate() {
                let p = [x0 as f32 + x as f32 / scale, y0 as f32 + y as f32 / scale];
                let [u, v] = frame.to_frame(SEGMENTER_INPUT_SIZE, p);
                if inside(u, v, SEGMENTER_INPUT_SIZE, SEGMENTER_INPUT_SIZE) {
                    *out = bilinear(u, v, SEGMENTER_INPUT_SIZE, SEGMENTER_INPUT_SIZE)
                        .iter()
                        .map(|&(i, k)| grid[i] * k)
                        .sum();
                }
            }
        });
    values
}

fn body_probabilities(analysis: &FaceAnalysis, w: usize, h: usize, scale: f32) -> Vec<f32> {
    let mut body = vec![0.0; w * h];
    for (frame, grid) in &analysis.body {
        maximum(
            &mut body,
            &segment_probabilities(frame, grid, w, h, 0, 0, scale),
        );
    }
    sharpen(&body).iter().map(|v| v.clamp(0.0, 1.0)).collect()
}

pub(super) fn blurred(values: Vec<f32>, w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let values = ImageBuffer::<Luma<f32>, Vec<f32>>::from_raw(w as u32, h as u32, values).unwrap();
    imageops::blur(&values, sigma.max(0.5)).into_raw()
}

fn body_skin_mask(image: &DynamicImage, analysis: &FaceAnalysis) -> GrayImage {
    let (width, height) = image.dimensions();
    let scale = (BODY_WORK_SIZE / width.max(height) as f32).min(1.0);
    let w = ((width as f32 * scale).round() as usize).max(1);
    let h = ((height as f32 * scale).round() as usize).max(1);
    let smallest_face = analysis
        .faces
        .iter()
        .map(|face| face.size)
        .fold(f32::MAX, f32::min);
    let radius = (smallest_face * scale / BODY_REFINE_DIVISOR)
        .clamp(BODY_REFINE_RADIUS[0], BODY_REFINE_RADIUS[1]);
    fast_color_guided_filter(
        &image.to_rgb8(),
        &to_gray(&body_probabilities(analysis, w, h, scale), w, h),
        radius.round() as usize,
        REFINE_EPS,
    )
}

fn upright(angle: f32) -> f32 {
    (angle / FRAC_PI_2).round() * FRAC_PI_2
}

fn ramp(value: f32, start: f32, end: f32) -> f32 {
    ((value - start) / (end - start)).clamp(0.0, 1.0)
}

pub struct BodyRegions {
    pub path_hash: String,
    neck: GrayImage,
    arms: GrayImage,
    legs: GrayImage,
}

impl BodyRegions {
    pub fn new(
        analysis: &FaceAnalysis,
        (width, height): (u32, u32),
        [neck, arm, hand, leg]: [Option<GrayImage>; 4],
    ) -> Self {
        let scale = (BODY_WORK_SIZE / width.max(height) as f32).min(1.0);
        let w = ((width as f32 * scale).round() as usize).max(1);
        let h = ((height as f32 * scale).round() as usize).max(1);
        let shrink = |mask: Option<GrayImage>| match mask {
            Some(mask) => from_gray(&imageops::thumbnail(&mask, w as u32, h as u32)),
            None => vec![0.0; w * h],
        };
        let [neck, arm, hand, leg] = [neck, arm, hand, leg].map(shrink);
        let leg: Vec<f32> = leg.iter().map(|&v| ramp(v, 0.5, 0.8)).collect();
        let skin = body_probabilities(analysis, w, h, scale);
        let reach = analysis.faces.iter().map(|face| face.size).sum::<f32>() * scale
            / analysis.faces.len().max(1) as f32;
        let bare = leg.iter().zip(&skin).map(|(l, s)| l * s).collect();
        let bare = blurred(bare, w, h, reach * BARE_LEG_REACH);
        let near_leg = blurred(leg.clone(), w, h, reach * BARE_LEG_REACH);
        let mut regions = [(); 3].map(|_| vec![0.0; w * h]);
        for i in 0..w * h {
            let at = [(i % w) as f32 / scale, (i / w) as f32 / scale];
            let mut near_neck = 0.0f32;
            let mut nearest = (f32::MAX, 0.0f32);
            for face in &analysis.faces {
                let offset = [at[0] - face.center[0], at[1] - face.center[1]];
                let [x, y] = rotate(offset, -face.angle).map(|v| v / face.size);
                let distance = (x / NECK_RADIUS[0]).hypot((y - NECK_OFFSET) / NECK_RADIUS[1]);
                near_neck = near_neck.max(1.0 - ramp(distance, 0.8, 1.2));
                let [x, y] = rotate(offset, -upright(face.angle)).map(|v| v / face.size);
                if y > 0.0 && x.abs() < nearest.0 {
                    nearest = (x.abs(), y);
                }
            }
            let neck = ramp(neck[i], 0.2, 0.6).max(near_neck) * (1.0 - hand[i]);
            let bareness = bare[i] / near_leg[i].max(0.01);
            let leg = leg[i]
                * (1.0 - arm[i].max(hand[i]))
                * ramp(bareness, BARE_LEG_SHARE[0], BARE_LEG_SHARE[1]);
            let legs = (leg * ramp(nearest.1, LEGS_ABOVE[0], LEGS_ABOVE[1])).max(ramp(
                nearest.1,
                LEGS_BELOW[0],
                LEGS_BELOW[1],
            ));
            regions[0][i] = neck;
            regions[1][i] = (1.0 - neck) * (1.0 - legs);
            regions[2][i] = (1.0 - neck) * legs;
        }
        let [neck, arms, legs] = regions.map(|region| to_gray(&region, w, h));
        Self {
            path_hash: analysis.path_hash.clone(),
            neck,
            arms,
            legs,
        }
    }

    fn part(&self, part: FacePart) -> Option<&GrayImage> {
        match part {
            FacePart::Neck => Some(&self.neck),
            FacePart::Arms => Some(&self.arms),
            FacePart::Legs => Some(&self.legs),
            _ => None,
        }
    }
}

pub fn compose_face_mask(
    image: &DynamicImage,
    analysis: &FaceAnalysis,
    parts: &[FacePart],
    face_index: Option<usize>,
    regions: Option<&BodyRegions>,
) -> GrayImage {
    let (width, height) = image.dimensions();
    let mut mask = GrayImage::new(width, height);
    if parts.iter().any(|part| part.is_body()) {
        mask = body_skin_mask(image, analysis);
        if !parts.contains(&FacePart::BodySkin) {
            let mut wanted = GrayImage::new(width, height);
            for region in parts
                .iter()
                .filter_map(|&part| regions.and_then(|r| r.part(part)))
            {
                let region =
                    imageops::resize(region, width, height, imageops::FilterType::Triangle);
                wanted
                    .par_iter_mut()
                    .zip(region.as_raw())
                    .for_each(|(w, &r)| *w = w.saturating_add(r));
            }
            mask.par_iter_mut()
                .zip(wanted.as_raw())
                .for_each(|(m, &w)| *m = (*m as u32 * w as u32 / 255) as u8);
        }
    }
    if parts.iter().all(|part| part.is_body()) {
        return mask;
    }
    let faces: Vec<&DetectedFace> = match face_index {
        Some(index) => analysis.faces.get(index).into_iter().collect(),
        None => analysis.faces.iter().collect(),
    };
    let regions: Vec<_> = faces
        .iter()
        .map(|face| face_region(face, width, height))
        .collect();
    let face_masks: Vec<GrayImage> = faces
        .par_iter()
        .zip(&regions)
        .map(|(face, &region)| face_parts_mask(image, face, parts, region))
        .collect();
    for (face_mask, &(x0, y0, _, _)) in face_masks.iter().zip(&regions) {
        for (x, y, pixel) in face_mask.enumerate_pixels() {
            let out = mask.get_pixel_mut(x0 + x, y0 + y);
            out[0] = out[0].max(pixel[0]);
        }
    }
    mask
}
