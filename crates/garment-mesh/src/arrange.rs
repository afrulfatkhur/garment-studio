//! Penataan awal panel di ruang 3D (seperti "arrangement point"). Ini BUKAN simulasi kain:
//! panel hanya dilengkungkan mengelilingi badan, lengan, dan leher bayangan.
use crate::camera::{add, cross, normalize, scale, Vec3};
use garment_pattern::{
    assembly::{Assembly, Role},
    Point, Template,
};

/// Ketebalan badan relatif terhadap lebarnya.
const DEPTH: f32 = 0.65;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// Setengah silinder pipih di depan atau belakang badan.
    Torso {
        radius: f32,
        center_x: f32,
        top: f32,
        back: bool,
    },
    /// Tabung mengelilingi sumbu (lengan, kerah, manset).
    Tube {
        origin: Vec3,
        axis: Vec3,
        outward: Vec3,
        radius: f32,
        center_x: f32,
        top: f32,
    },
    /// Cincin tegak di leher; tengah pola di depan.
    Ring {
        top_y: f32,
        radius: f32,
        center_x: f32,
        top: f32,
    },
    /// Panel datar untuk yang belum punya peran.
    Flat { origin: Vec3, left: f32, top: f32 },
}

impl Placement {
    pub fn point(&self, p: Point) -> Vec3 {
        let (x, y) = (p.x as f32, p.y as f32);
        match *self {
            Self::Torso {
                radius,
                center_x,
                top,
                back,
            } => {
                // Jarak mendatar pada pola = panjang busur elips, agar lebar tidak terjepit.
                let angle = ellipse_angle((x - center_x) / radius);
                let sign = if back { -1.0 } else { 1.0 };
                [
                    sign * radius * angle.sin(),
                    top - y,
                    sign * DEPTH * radius * angle.cos(),
                ]
            }
            Self::Tube {
                origin,
                axis,
                outward,
                radius,
                center_x,
                top,
            } => {
                let (sin, cos) = ((x - center_x) / radius).sin_cos();
                // Arah x pola: dari luar tabung selalu ke kanan, sehingga tidak tercermin.
                // Lengan kiri: x kecil di depan; lengan kanan: x kecil di belakang.
                let across = normalize(cross(outward, axis));
                add(
                    add(origin, scale(axis, y - top)),
                    add(scale(outward, radius * cos), scale(across, radius * sin)),
                )
            }
            Self::Ring {
                top_y,
                radius,
                center_x,
                top,
            } => {
                let (sin, cos) = ((x - center_x) / radius).sin_cos();
                [radius * sin, top_y - (y - top), radius * cos]
            }
            Self::Flat { origin, left, top } => add(origin, [x - left, top - y, 0.0]),
        }
    }
}

/// Sudut pada elips (setengah sumbu 1 dan `DEPTH`) sejauh `arc` dari titik tengah depan.
fn ellipse_angle(arc: f32) -> f32 {
    const STEP: f32 = 0.02;
    let speed = |a: f32| (a.cos().powi(2) + (DEPTH * a.sin()).powi(2)).sqrt();
    let (mut angle, mut left) = (0.0_f32, arc.abs());
    while left > 0.0 && angle < std::f32::consts::PI {
        let v = speed(angle + STEP / 2.0);
        angle += STEP.min(left / v);
        left -= STEP * v;
    }
    angle.copysign(arc)
}

/// Panjang setengah keliling elips tersebut (rumus Ramanujan).
fn half_ellipse() -> f32 {
    let h = ((1.0 - DEPTH) / (1.0 + DEPTH)).powi(2);
    std::f32::consts::FRAC_PI_2 * (1.0 + DEPTH) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()))
}

struct Size {
    width: f32,
    height: f32,
    lo: Point,
    hi: Point,
}

/// Satu penempatan per komponen, urut sama dengan `Template::pieces`.
pub fn arrange(t: &Template, assembly: &Assembly) -> Vec<Placement> {
    let sizes: Vec<Size> = t
        .pieces
        .iter()
        .map(|p| {
            let (lo, hi) = p.bounds();
            Size {
                width: (hi.x - lo.x).max(1.0) as f32,
                height: (hi.y - lo.y).max(1.0) as f32,
                lo,
                hi,
            }
        })
        .collect();
    let role = |i: usize| assembly.panels.get(i).map_or(Role::Other, |p| p.role);
    let body = (0..sizes.len())
        .filter(|&i| matches!(role(i), Role::Front | Role::Back))
        .map(|i| sizes[i].width)
        .fold(0.0_f32, f32::max);
    let torso = if body > 0.0 {
        body / half_ellipse()
    } else {
        160.0
    };
    let sleeve_axis = |left: bool, radius: f32| -> (Vec3, Vec3, Vec3) {
        let side = if left { 1.0 } else { -1.0 };
        let origin = [side * (torso + radius * 0.9), -radius * 0.6, 0.0];
        let axis = normalize([side * 0.55, -1.0, 0.0]);
        let outward = normalize([side, 0.55, 0.0]);
        (origin, axis, outward)
    };
    let sleeve_length = |left: bool| {
        let wanted = if left {
            Role::LeftSleeve
        } else {
            Role::RightSleeve
        };
        (0..sizes.len())
            .find(|&i| role(i) == wanted)
            .map(|i| (sizes[i].height, sizes[i].width / std::f32::consts::TAU))
    };
    let mut flat_x = torso + 650.0;
    (0..sizes.len())
        .map(|i| {
            let s = &sizes[i];
            let center_x = (s.lo.x + s.hi.x) as f32 / 2.0;
            let radius = s.width / std::f32::consts::TAU;
            let top = s.lo.y as f32;
            match role(i) {
                Role::Front | Role::Back => Placement::Torso {
                    radius: torso,
                    center_x,
                    top,
                    back: role(i) == Role::Back,
                },
                Role::LeftSleeve | Role::RightSleeve => {
                    let (origin, axis, outward) = sleeve_axis(role(i) == Role::LeftSleeve, radius);
                    Placement::Tube {
                        origin,
                        axis,
                        outward,
                        radius,
                        center_x,
                        top,
                    }
                }
                Role::LeftCuff | Role::RightCuff => {
                    let left = role(i) == Role::LeftCuff;
                    let (length, sleeve_radius) = sleeve_length(left).unwrap_or((250.0, radius));
                    let (origin, axis, outward) = sleeve_axis(left, sleeve_radius);
                    Placement::Tube {
                        origin: add(origin, scale(axis, length + 15.0)),
                        axis,
                        outward,
                        radius,
                        center_x,
                        top,
                    }
                }
                Role::Collar => Placement::Ring {
                    top_y: s.height + 20.0,
                    radius,
                    center_x,
                    top,
                },
                Role::Other => {
                    let placement = Placement::Flat {
                        origin: [flat_x, 0.0, 0.0],
                        left: s.lo.x as f32,
                        top,
                    };
                    flat_x += s.width + 60.0;
                    placement
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::{assembly::assemble, basic_tee_m, geometry::pt};

    #[test]
    fn roles_decide_where_panels_go() {
        let t = basic_tee_m();
        let places = arrange(&t, &assemble(&t));
        let center = |i: usize| {
            let (lo, hi) = t.pieces[i].bounds();
            places[i].point(pt((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0))
        };
        assert!(center(0)[2] > 0.0 && center(1)[2] < 0.0);
        assert!(center(2)[0] > 100.0 && center(3)[0] < -100.0);
        assert!(center(4)[1] > center(0)[1]);
    }

    #[test]
    fn torso_side_edges_meet_and_width_is_preserved() {
        let t = basic_tee_m();
        let places = arrange(&t, &assemble(&t));
        // Sisi kanan depan dan sisi kiri belakang berada di tempat yang sama.
        let a = places[0].point(pt(520.0, 500.0));
        let b = places[1].point(pt(0.0, 500.0));
        assert!(
            (a[0] - b[0]).abs() < 1.0 && (a[2] - b[2]).abs() < 1.0,
            "{a:?} {b:?}"
        );
    }
}
