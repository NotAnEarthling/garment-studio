use glam::{Mat4, Vec3, Vec4};

/// Rechtshändige Blickmatrix (Kamera schaut entlang −z).
pub(crate) fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Rechtshändige Parallelprojektion mit Tiefe 0..1 (wgpu-Konvention).
pub(crate) fn orthographic_rh(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> Mat4 {
    let rl = 1.0 / (r - l);
    let tb = 1.0 / (t - b);
    let fnr = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(2.0 * rl, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 * tb, 0.0, 0.0),
        Vec4::new(0.0, 0.0, fnr, 0.0),
        Vec4::new(-(r + l) * rl, -(t + b) * tb, near * fnr, 1.0),
    )
}

/// Rechtshändige Perspektive mit Tiefe 0..1 (wgpu-Konvention).
fn perspective_rh(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let h = 1.0 / (0.5 * fov_y).tan();
    let w = h / aspect;
    let r = far / (near - far);
    Mat4::from_cols(
        Vec4::new(w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, -1.0),
        Vec4::new(0.0, 0.0, r * near, 0.0),
    )
}

/// Kamera, die um einen Zielpunkt kreist.
#[derive(Clone, Copy, Debug)]
pub struct OrbitCamera {
    pub target: Vec3,
    /// Drehung um die Hochachse (Bogenmaß), 0 = Blick von vorn (+z)
    pub yaw: f32,
    /// Neigung (Bogenmaß), positiv = von oben
    pub pitch: f32,
    pub distance: f32,
    /// vertikaler Bildwinkel (Bogenmaß)
    pub fov_y: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 1.15, 0.0),
            yaw: 0.0,
            pitch: 0.05,
            distance: 2.4,
            fov_y: 35f32.to_radians(),
        }
    }
}

impl OrbitCamera {
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(sy * cp, sp, cy * cp) * self.distance
    }

    pub fn view(&self) -> Mat4 {
        look_at_rh(self.eye(), self.target, Vec3::Y)
    }

    pub fn proj(&self, aspect: f32) -> Mat4 {
        perspective_rh(self.fov_y, aspect.max(1e-3), 0.02, 50.0)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj(aspect) * self.view()
    }

    /// Strahl durch einen Bildpunkt (0..1, y nach unten): Ursprung und Richtung.
    pub fn ray(&self, aspect: f32, u: f32, v: f32) -> (Vec3, Vec3) {
        let inv = self.view_proj(aspect).inverse();
        let ndc = glam::Vec2::new(u * 2.0 - 1.0, 1.0 - v * 2.0);
        let near = inv.project_point3(ndc.extend(0.0));
        let far = inv.project_point3(ndc.extend(1.0));
        (near, (far - near).normalize())
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.4, 1.4);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.3, 10.0);
    }

    /// Verschiebt das Ziel in der Bildebene.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let fwd = (self.target - self.eye()).normalize();
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd);
        let s = self.distance * 0.0012;
        self.target += (-right * dx + up * dy) * s;
    }
}
