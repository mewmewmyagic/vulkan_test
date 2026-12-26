use glam::Mat4;
use glam::Vec3;
use glam::camera;
use winit::keyboard::KeyCode;

const YAW: f32 = -90.0;
const PITCH: f32 = 0.0;
const MOVEMENT_SPEED: f32 = 5.0;
pub struct Camera
{
    position: Vec3,
    front: Vec3,
    up: Vec3,
    right: Vec3,
    world_up: Vec3,

    yaw: f32,
    pitch: f32
}

impl Camera
{
    pub fn new() -> Self
    {
        let position =  Vec3 { x: 2.0, y: 2.0, z: 2.0 };
        let front = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let up = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
        let right = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let world_up = up;
        let yaw = YAW;
        let pitch = PITCH;

        let mut cam = Self {position, front, up, right, world_up, yaw, pitch };
        cam.update_camera_vectors();
        return cam;
    }

    pub fn get_view_matrix(&self) -> Mat4
    {
        camera::rh::view::look_at_mat4(self.position, self.position + self.front, self.up)
    }

    fn update_camera_vectors(&mut self)
    {
        let mut default_front: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

        default_front.x = self.yaw.to_radians().cos() * self.pitch.to_radians().cos();
        default_front.y = self.pitch.to_radians().sin();
        default_front.z = self.yaw.to_radians().sin() * self.pitch.to_radians().cos();
        self.front = default_front.normalize();

        self.right = self.front.cross(self.world_up);
        self.up = self.right.cross(self.front);
    }

    pub fn process_keyboard(&mut self, dir: KeyCode, dt: f32)
    {
        let vel = MOVEMENT_SPEED * dt;
        match dir
        {
            KeyCode::KeyW => self.position += self.front * vel,
            KeyCode::KeyS => self.position -= self.front * vel,
            KeyCode::KeyA => self.position -= self.right * vel,
            KeyCode::KeyD => self.position += self.right * vel,
            _ => {}
        }
    }
}