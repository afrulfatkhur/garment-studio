//! Kamera orbit. Satuan dunia mm, y ke atas, depan garmen menghadap +z.
pub type Vec3 = [f32; 3];
pub type Mat4 = [[f32; 4]; 4];

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: Vec3, k: f32) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn normalize(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt();
    if l > 1e-9 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

const FOV: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    Front,
    Back,
    Side,
    /// Sisi berlawanan dari `Side`.
    OtherSide,
    Top,
    /// Tampak serong tiga perempat; "kiri" sama artinya dengan `Side`.
    FrontLeft,
    FrontRight,
    BackLeft,
    BackRight,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.5,
            pitch: 0.2,
            distance: 2500.0,
            target: [0.0, -350.0, 0.0],
        }
    }
}

impl Camera {
    /// Arah dari target ke mata.
    fn back(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [sy * cp, sp, cy * cp]
    }

    fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let back = self.back();
        let right = normalize(cross([0.0, 1.0, 0.0], back));
        (right, cross(back, right), back)
    }

    pub fn eye(&self) -> Vec3 {
        add(self.target, scale(self.back(), self.distance))
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw - dx * 0.008).rem_euclid(std::f32::consts::TAU);
        // Tidak tepat di kutub agar arah atas tetap terdefinisi.
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.55, 1.55);
    }

    pub fn pan(&mut self, dx: f32, dy: f32, height_px: f32) {
        let mm = 2.0 * self.distance * (FOV / 2.0).tan() / height_px.max(1.0);
        let (right, up, _) = self.basis();
        self.target = add(self.target, add(scale(right, -dx * mm), scale(up, dy * mm)));
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance / factor).clamp(100.0, 40_000.0);
    }

    pub fn view(&mut self, view: View) {
        (self.yaw, self.pitch) = match view {
            View::Front => (0.0, 0.0),
            View::Back => (std::f32::consts::PI, 0.0),
            View::Side => (std::f32::consts::FRAC_PI_2, 0.0),
            View::OtherSide => (-std::f32::consts::FRAC_PI_2, 0.0),
            View::Top => (0.0, 1.55),
            View::FrontLeft => (std::f32::consts::FRAC_PI_4, 0.08),
            View::FrontRight => (-std::f32::consts::FRAC_PI_4, 0.08),
            View::BackLeft => (3.0 * std::f32::consts::FRAC_PI_4, 0.08),
            View::BackRight => (-3.0 * std::f32::consts::FRAC_PI_4, 0.08),
        };
    }

    /// Pusatkan dan jauhkan sampai seluruh kotak batas terlihat.
    pub fn fit(&mut self, lo: Vec3, hi: Vec3, aspect: f32) {
        self.target = scale(add(lo, hi), 0.5);
        let d = sub(hi, lo);
        let radius = (dot(d, d).sqrt() / 2.0).max(50.0);
        let half = (FOV / 2.0).tan() * aspect.clamp(0.1, 1.0);
        self.distance = radius / half.atan().sin();
    }

    /// Untuk model yang diputar pada sumbu tegak: pas dari sudut mana pun, lebih rapat daripada
    /// [`Camera::fit`] karena tidak memakai bola pembungkus.
    pub fn fit_turning(&mut self, lo: Vec3, hi: Vec3, aspect: f32) {
        self.target = scale(add(lo, hi), 0.5);
        let d = sub(hi, lo);
        let radius = (d[0].hypot(d[2]) / 2.0).max(50.0);
        let half = (FOV / 2.0).tan();
        let needed = (d[1] / 2.0 / half).max(radius / (half * aspect.max(0.1)));
        self.distance = 1.1 * needed + radius;
    }

    pub fn pixels_per_mm(&self, height_px: f32) -> f32 {
        height_px / (2.0 * self.distance * (FOV / 2.0).tan())
    }

    /// Matriks kolom-mayor untuk WGSL; kedalaman 0..1.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let (r, u, b) = self.basis();
        let eye = self.eye();
        let view: Mat4 = [
            [r[0], u[0], b[0], 0.0],
            [r[1], u[1], b[1], 0.0],
            [r[2], u[2], b[2], 0.0],
            [-dot(r, eye), -dot(u, eye), -dot(b, eye), 1.0],
        ];
        let f = 1.0 / (FOV / 2.0).tan();
        let (near, far) = (self.distance * 0.02, self.distance * 4.0 + 20_000.0);
        let projection: Mat4 = [
            [f / aspect.max(0.01), 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, far / (near - far), -1.0],
            [0.0, 0.0, near * far / (near - far), 0.0],
        ];
        let mut out = [[0.0; 4]; 4];
        for (c, column) in out.iter_mut().enumerate() {
            for (row, value) in column.iter_mut().enumerate() {
                *value = (0..4).map(|k| projection[k][row] * view[c][k]).sum();
            }
        }
        out
    }
}

/// Titik dunia ke koordinat layar ternormalisasi (x, y dalam -1..1) dan kedalaman.
pub fn project(m: &Mat4, p: Vec3) -> [f32; 3] {
    let v: [f32; 4] =
        std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]);
    [v[0] / v[3], v[1] / v[3], v[2] / v[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_centered_and_views_face_the_right_way() {
        let mut c = Camera::default();
        let p = project(&c.view_projection(1.5), c.target);
        assert!(p[0].abs() < 1e-4 && p[1].abs() < 1e-4 && (0.0..1.0).contains(&p[2]));
        c.view(View::Front);
        assert!(c.eye()[2] > c.target[2]);
        // Pada tampak depan, +x dunia berada di kanan layar.
        let right = add(c.target, [100.0, 0.0, 0.0]);
        assert!(project(&c.view_projection(1.0), right)[0] > 0.0);
        c.view(View::Back);
        assert!(c.eye()[2] < c.target[2]);
        c.view(View::Side);
        assert!(c.eye()[0] > c.target[0]);
        for (view, x, z) in [
            (View::FrontLeft, 1.0, 1.0),
            (View::FrontRight, -1.0, 1.0),
            (View::BackLeft, 1.0, -1.0),
            (View::BackRight, -1.0, -1.0),
        ] {
            c.view(view);
            assert!((c.eye()[0] - c.target[0]) * x > 0.0, "{view:?}");
            assert!((c.eye()[2] - c.target[2]) * z > 0.0, "{view:?}");
        }
        c.view(View::Top);
        assert!(c.eye()[1] > c.target[1] + c.distance * 0.99);
    }

    #[test]
    fn turning_fit_keeps_the_box_on_screen() {
        let (lo, hi) = ([-350.0, -750.0, -130.0], [350.0, 0.0, 130.0]);
        for aspect in [0.5625, 1.0, 1.7778] {
            let mut c = Camera {
                pitch: 0.05,
                ..Camera::default()
            };
            c.fit_turning(lo, hi, aspect);
            for step in 0..36 {
                c.yaw = step as f32 * std::f32::consts::TAU / 36.0;
                let m = c.view_projection(aspect);
                for corner in 0..8 {
                    let p =
                        std::array::from_fn(|a| if corner >> a & 1 == 0 { lo[a] } else { hi[a] });
                    let p = project(&m, p);
                    assert!(p[0].abs() < 1.0 && p[1].abs() < 1.0, "{aspect} {p:?}");
                }
            }
        }
    }

    #[test]
    fn fit_keeps_the_box_on_screen_from_any_angle() {
        let (lo, hi) = ([-600.0, -900.0, -200.0], [600.0, 50.0, 200.0]);
        for aspect in [0.5, 1.0, 2.0] {
            let mut c = Camera::default();
            c.fit(lo, hi, aspect);
            for step in 0..8 {
                c.yaw = step as f32 * 0.8;
                let m = c.view_projection(aspect);
                for corner in 0..8 {
                    let pick = |i: usize| if corner >> i & 1 == 0 { lo[i] } else { hi[i] };
                    let p = project(&m, [pick(0), pick(1), pick(2)]);
                    assert!(p[0].abs() <= 1.0 && p[1].abs() <= 1.0, "{p:?}");
                }
            }
        }
    }
}
