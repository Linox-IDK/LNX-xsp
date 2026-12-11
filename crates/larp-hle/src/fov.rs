//! GIMZZY: the `fov` option (F10 > Misc, `LARP_FOV`): the camera's vertical field of view
//! times a factor. The hook is `apps/larp` `hooks.rs` `camera_fov`.

use std::sync::atomic::{AtomicU32, Ordering};

static SCALE: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0

pub fn set(scale: f32) {
    let scale = if scale.is_finite() { scale.clamp(0.1, 3.0) } else { 1.0 };
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

/// The field of view to draw with instead of `degrees`; `None` to leave it alone (the option at
/// 100%, or a value that is no field of view).
pub fn scaled(degrees: f32) -> Option<f32> {
    let scale = f32::from_bits(SCALE.load(Ordering::Relaxed));
    if scale == 1.0 || !(1.0..=170.0).contains(&degrees) {
        return None;
    }
    // 180 degrees and over has no projection.
    Some((degrees * scale).clamp(1.0, 170.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_a_field_of_view_and_leaves_the_rest() {
        set(1.0);
        assert_eq!(scaled(50.0), None);
        set(1.2);
        assert!(scaled(50.0).is_some_and(|v| (v - 60.0).abs() < 0.001));
        assert_eq!(scaled(160.0), Some(170.0));
        set(9.0);
        assert_eq!(scaled(50.0), Some(150.0));
        set(1.2);
        assert_eq!(scaled(f32::NAN), None);
        assert_eq!(scaled(0.0), None);
        set(1.0);
    }
}
