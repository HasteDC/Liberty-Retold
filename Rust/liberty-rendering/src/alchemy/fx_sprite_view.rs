use glam::{Affine3, Vec2, Vec3};
use liberty_engine::cameras::IFxCamera;
use liberty_graphics::SmallEffectsView;

/** How many pixels of the frame sprites cover, and how many times the image they are drawn into can be halved. */
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FxSpriteCost {
    pub pixels: f32,
    pub step: u32,
}

/** A part of the frame, in pixels from its middle. */
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FxCovered {
    low: Vec2,
    high: Vec2,
}

impl FxCovered {
    pub fn pixels(&self) -> f32 {
        (self.high - self.low).max(Vec2::ZERO).element_product()
    }

    /** The part that both are in, and what lies between them. */
    pub fn with(&self, other: &FxCovered) -> FxCovered {
        if self.pixels() <= 0.0 {
            return *other;
        }
        FxCovered {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }
}

/** Tells how large sprites are in the frame, to choose those that can be drawn into a smaller image. */
#[derive(Clone, Copy, Debug)]
pub(crate) struct FxSpriteView {
    to_view: Affine3,
    /** How many pixels wide something is that is as wide as it is far away. */
    pixels: f32,
    half_frame: Vec2,
    /** How many pixels of the world are across one of the frame. */
    pub scale: f32,
    pub most_lost: f32,
}

impl FxSpriteView {
    /** None if the camera does not tell what it sees. */
    pub fn new(camera: &dyn IFxCamera, view: &SmallEffectsView) -> Option<Self> {
        let half_frame = Vec2::from(view.frame) * 0.5;
        Some(Self {
            to_view: camera.inverse_transform(),
            pixels: half_frame.y / camera.as_render_camera()?.seen_beside().y,
            half_frame,
            scale: view.scale,
            most_lost: view.most_lost,
        })
    }

    /** How many pixels of the frame wide and high a sprite of this extent is, and the part of the frame that it covers. None if it is behind
    the camera. */
    pub fn covered(&self, position: Vec3, extent: Vec2) -> Option<(Vec2, FxCovered)> {
        let place = self.to_view.transform_point3(position);
        if place.z >= 0.0 {
            return None;
        }
        let pixels = self.pixels / -place.z;
        let middle = place.truncate() * pixels;
        let whole = extent * pixels;
        // Which way it is turned is not known.
        let half = Vec2::splat(whole.element_product().max(0.0).sqrt() * 0.5);
        let covered = FxCovered {
            low: (middle - half).max(-self.half_frame),
            high: (middle + half).min(self.half_frame),
        };
        Some((whole, covered))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec2;

    #[test]
    fn only_what_is_in_the_frame_is_seen() {
        let view = FxSpriteView {
            to_view: Affine3::IDENTITY,
            pixels: 100.0,
            half_frame: Vec2::new(100.0, 50.0),
            scale: 1.0,
            most_lost: 0.0,
        };
        let seen = |x: f32, extent: Vec2| {
            let (whole, seen) = view.covered(Vec3::new(x, 0.0, -10.0), extent)?;
            Some((whole.round().as_ivec2(), seen.pixels().round()))
        };
        let extent = Vec2::new(4.0, 1.0);
        let whole = IVec2::new(40, 10);
        assert_eq!(seen(0.0, extent), Some((whole, 400.0)));
        assert_eq!(seen(10.0, extent), Some((whole, 200.0)));
        assert_eq!(seen(20.0, extent), Some((whole, 0.0)));
        assert_eq!(seen(0.0, Vec2::splat(1.0e3)).unwrap().1, 20000.0);
        assert!(view.covered(Vec3::Z * 10.0, extent).is_none());
        let part = |low, high| FxCovered {
            low: Vec2::splat(low),
            high: Vec2::splat(high),
        };
        assert_eq!(part(0.0, 2.0).with(&part(4.0, 5.0)).pixels(), 25.0);
        let nothing = FxCovered::default();
        assert_eq!(nothing.with(&part(4.0, 5.0)).pixels(), 1.0);
    }
}
