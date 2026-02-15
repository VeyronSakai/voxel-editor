use glam::{Mat4, Vec3, Vec4};

/// Orbit camera using spherical coordinates.
pub struct OrbitCamera {
    /// Horizontal angle in radians.
    pub azimuth: f32,
    /// Vertical angle in radians (clamped to avoid gimbal lock).
    pub elevation: f32,
    /// Distance from target.
    pub distance: f32,
    /// Look-at target position.
    pub target: Vec3,
    /// Vertical field of view in radians.
    pub fov: f32,
    /// Viewport aspect ratio (width / height).
    pub aspect: f32,
    /// Near clipping plane.
    pub near: f32,
    /// Far clipping plane.
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            azimuth: std::f32::consts::FRAC_PI_4,
            elevation: std::f32::consts::FRAC_PI_6,
            distance: 30.0,
            target: Vec3::new(8.0, 4.0, 8.0),
            fov: 45.0_f32.to_radians(),
            aspect: 1.0,
            near: 0.1,
            far: 500.0,
        }
    }
}

impl OrbitCamera {
    /// Compute the camera eye position from spherical coordinates.
    pub fn eye_position(&self) -> Vec3 {
        let x = self.distance * self.elevation.cos() * self.azimuth.cos();
        let y = self.distance * self.elevation.sin();
        let z = self.distance * self.elevation.cos() * self.azimuth.sin();
        self.target + Vec3::new(x, y, z)
    }

    /// Compute the view matrix (right-handed look-at).
    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y)
    }

    /// Compute the perspective projection matrix.
    pub fn projection_matrix(&self) -> Mat4 {
        Mat4::perspective_rh(self.fov, self.aspect, self.near, self.far)
    }

    /// Generate a ray from screen coordinates (normalized 0..1).
    pub fn screen_ray(&self, ndc_x: f32, ndc_y: f32) -> (Vec3, Vec3) {
        let inv_vp = (self.projection_matrix() * self.view_matrix()).inverse();

        // Clip space: x,y in [-1, 1], z = -1 (near), 1 (far)
        let clip_x = ndc_x * 2.0 - 1.0;
        let clip_y = 1.0 - ndc_y * 2.0; // flip Y

        let near_point = inv_vp * Vec4::new(clip_x, clip_y, -1.0, 1.0);
        let far_point = inv_vp * Vec4::new(clip_x, clip_y, 1.0, 1.0);

        let near_point = near_point.truncate() / near_point.w;
        let far_point = far_point.truncate() / far_point.w;

        let direction = (far_point - near_point).normalize();
        (near_point, direction)
    }

    /// Rotate camera by mouse delta.
    pub fn rotate(&mut self, dx: f32, dy: f32) {
        let sensitivity = 0.005;
        self.azimuth -= dx * sensitivity;
        self.elevation += dy * sensitivity;

        let limit = std::f32::consts::FRAC_PI_2 - 0.01;
        self.elevation = self.elevation.clamp(-limit, limit);
    }

    /// Pan camera by mouse delta.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let sensitivity = 0.01 * self.distance * 0.1;
        let view = self.view_matrix();

        let right = Vec3::new(view.col(0).x, view.col(1).x, view.col(2).x);
        let up = Vec3::new(view.col(0).y, view.col(1).y, view.col(2).y);

        self.target -= right * dx * sensitivity;
        self.target += up * dy * sensitivity;
    }

    /// Zoom camera by scroll delta.
    pub fn zoom(&mut self, delta: f32) {
        self.distance *= (-delta * 0.1).exp();
        self.distance = self.distance.clamp(1.0, 200.0);
    }
}
