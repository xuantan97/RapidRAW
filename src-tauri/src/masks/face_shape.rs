use serde::Serialize;

use crate::masks::face::DetectedFace;
use crate::masks::shapes::{BrushLine, Point};
use crate::render::source::{Affine, apply};

const FACE_TOP: usize = 10;
const CHIN: usize = 152;
const NOSE_TIP: usize = 1;
const SIDES: [Side; 2] = [
    Side {
        edge: 234,
        cheek: [132, 58, 172, 136],
        chin: [149, 176, 148],
        nostril: 129,
        eye: [33, 133],
    },
    Side {
        edge: 454,
        cheek: [361, 288, 397, 365],
        chin: [378, 400, 377],
        nostril: 358,
        eye: [362, 263],
    },
];
const TURNED_AWAY: f64 = 0.3;
const PUSH_GAIN: f64 = 0.6;
const STEP_LIMIT: f64 = 0.14;
const CHEEK_SHIFT: f64 = 0.052;
const CHEEK_REACH: f64 = 0.24;
const CHIN_SHIFT: f64 = 0.05;
const CHIN_LIFT: f64 = 0.045;
const CHIN_REACH: f64 = 0.16;
const NOSE_SHIFT: f64 = 0.055;
const NOSE_REACH: f64 = 0.11;
const EYE_REACH: f64 = 1.15;
const EYE_FEATHER: f32 = 0.7;
/// One expand stroke at full pressure barely shows.
const EYE_PASSES: usize = 2;

struct Side {
    edge: usize,
    cheek: [usize; 4],
    chin: [usize; 3],
    nostril: usize,
    eye: [usize; 2],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceShape {
    shape: &'static str,
    liquify_mode: &'static str,
    lines: Vec<BrushLine>,
}

type P = (f64, f64);

fn minus(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

fn length(v: P) -> f64 {
    v.0.hypot(v.1)
}

fn stroke(points: Vec<P>, radius: f64, feather: f32) -> BrushLine {
    BrushLine {
        tool: "brush".into(),
        brush_size: (radius * 2.0) as f32,
        points: points.into_iter().map(|(x, y)| Point { x, y }).collect(),
        feather,
    }
}

/// Liquify drops what is left of a stroke shorter than one dab spacing, so a push is split into strokes that
/// each fit in a single dab.
fn push(lines: &mut Vec<BrushLine>, at: P, shift: P, radius: f64) {
    let travel = length(shift) / PUSH_GAIN;
    let count = (travel / (STEP_LIMIT * radius)).ceil().max(1.0);
    let step = (shift.0 / PUSH_GAIN / count, shift.1 / PUSH_GAIN / count);
    for _ in 0..count as usize {
        lines.push(stroke(
            vec![(at.0 - step.0, at.1 - step.1), at],
            radius,
            1.0,
        ));
    }
}

/// Strokes that reshape a face at full strength, or `None` when it is turned too far to the side.
pub fn face_shapes(face: &DetectedFace, to_frame: &Affine) -> Option<Vec<FaceShape>> {
    let at = |index: usize| {
        let [x, y] = face.landmarks[index];
        apply(to_frame, (x as f64, y as f64))
    };
    let down = minus(at(CHIN), at(FACE_TOP));
    let height = length(down).max(1.0);
    let down = (down.0 / height, down.1 / height);
    let width = length(minus(at(SIDES[0].edge), at(SIDES[1].edge)));
    let across = minus(at(SIDES[1].edge), at(SIDES[0].edge));
    let across = (across.0 / width.max(1.0), across.1 / width.max(1.0));
    let tip = at(NOSE_TIP);
    let reach = SIDES.each_ref().map(|side| {
        let from_tip = minus(at(side.edge), tip);
        (from_tip.0 * across.0 + from_tip.1 * across.1).abs()
    });
    if reach[0].min(reach[1]) < TURNED_AWAY * reach[0].max(reach[1]) {
        return None;
    }

    let mut cheeks = Vec::new();
    let mut chin = Vec::new();
    let mut nose = Vec::new();
    let mut eyes = Vec::new();
    for (index, side) in SIDES.iter().enumerate() {
        let share = 2.0 * reach[index] / (reach[0] + reach[1]);
        let inward = |amount: f64| {
            let sign = if index == 0 { 1.0 } else { -1.0 };
            let amount = sign * amount * width * share;
            (across.0 * amount, across.1 * amount)
        };
        for point in side.cheek {
            push(
                &mut cheeks,
                at(point),
                inward(CHEEK_SHIFT / 2.0),
                CHEEK_REACH * width,
            );
        }
        for point in side.chin {
            push(
                &mut chin,
                at(point),
                inward(CHIN_SHIFT / 2.0),
                CHIN_REACH * width,
            );
        }
        push(
            &mut nose,
            at(side.nostril),
            inward(NOSE_SHIFT),
            NOSE_REACH * width,
        );
        let [a, b] = side.eye.map(at);
        let eye = stroke(
            vec![((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)],
            EYE_REACH * length(minus(a, b)),
            EYE_FEATHER,
        );
        eyes.extend(vec![eye; EYE_PASSES]);
    }
    push(
        &mut chin,
        at(CHIN),
        (-down.0 * CHIN_LIFT * width, -down.1 * CHIN_LIFT * width),
        CHIN_REACH * width,
    );

    Some(
        [
            ("slim", "push", cheeks),
            ("chin", "push", chin),
            ("nose", "push", nose),
            ("bigEyes", "expand", eyes),
        ]
        .into_iter()
        .map(|(shape, liquify_mode, lines)| FaceShape {
            shape,
            liquify_mode,
            lines,
        })
        .collect(),
    )
}
