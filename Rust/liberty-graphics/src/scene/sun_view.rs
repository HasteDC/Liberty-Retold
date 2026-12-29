use glam::{DMat3, DVec2, DVec3, Mat4, Vec3, Vec4};

use crate::{ShadowQuality, ShadowSettings};

/** How the scene is seen from its sun, for the maps of what stands in its light. A sun is a point, so that a shadow
stays where it is while the player flies past it. Its view is aimed at the player, but only turned again once they
have moved far from its middle, and its maps move by whole pixels: so no shadow crawls. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct SunView {
    sun: DVec3,
    /** From the world to the sun's own directions, the last one away from it. */
    turn: DMat3,
    /** How far the player was when it was aimed. */
    distance: f64,
}

/** How finely shadows are drawn. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct ShadowDetail {
    /** The width of a map in pixels. */
    pub size: u32,
    /** How many of DEPTHS are reached. */
    count: usize,
    /** There is a map for every so many of them, always for the last one. */
    step: usize,
    /** At how many places a map is read for the edge of a shadow, which is equally soft everywhere. If at none, it is found
    first how far away it is what throws the shadow, and the edge is the softer, the farther. */
    pub looks: u32,
    /** Whether small things throw short shadows. */
    pub short: bool,
}

impl ShadowDetail {
    /** How far into the view each map reaches, in metres. What is near looks as much larger as it is nearer, so each map
    reaches only twice as far as the one before: then their pixels are never much larger than those of the screen,
    whatever throws the shadow and however near it is. */
    pub const DEPTHS: [f64; 10] = [
        8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1024.0, 2048.0, 4096.0,
    ];

    /** The share of a sphere that is read from its map alone, as SHADOW_FADE in scene_maps.wgsl. */
    const UNFADED: f64 = 0.9;

    pub fn of(settings: ShadowSettings) -> Option<Self> {
        let (size, step, looks) = match settings.quality {
            ShadowQuality::Off => return None,
            ShadowQuality::Low => (2048, 2, 4),
            ShadowQuality::Medium => (2048, 1, 8),
            ShadowQuality::High => (4096, 1, 0),
        };
        let reached = |depth: &&f64| **depth <= settings.distance;
        Some(Self {
            size,
            count: Self::DEPTHS.iter().filter(reached).count().max(1),
            step,
            looks,
            short: settings.short,
        })
    }

    /** Which of the maps there are a second time for short shadows, beginning with the one that holds what is nearest. */
    pub fn short_maps(self) -> [usize; 3] {
        if self.step == 1 { [5, 7, 8] } else { [2, 3, 4] }
    }

    /** How far into the view the maps reach that there are. */
    pub fn depths(self) -> impl ExactSizeIterator<Item = f64> {
        Self::DEPTHS
            .into_iter()
            .take(self.count)
            .skip((self.count - 1) % self.step)
            .step_by(self.step)
    }
}

/** One of the maps: it holds a sphere of what the player can see. */
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct SunMap {
    /** The place of its middle and half its width, both at a distance of 1 from the sun. */
    pub middle: DVec2,
    pub half_width: f64,
    /** The width of a pixel, at a distance of 1 from the sun. */
    pub pixel: f64,
    /** The distances from the sun that it covers. */
    pub near: f64,
    pub far: f64,
    /** How far into the view it reaches. */
    pub depth: f64,
    /** How far ahead of the player the middle of its sphere is, and where that is in the directions of the sun. */
    pub ahead: f64,
    pub center: DVec3,
    pub radius: f64,
}

/** The place of the camera in the view from the sun. */
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct SeenFromSun {
    /** From the directions of the camera to those of the sun. */
    pub turn: DMat3,
    pub place: DVec3,
}

impl SunView {
    const TURNED: f64 = 0.0872;
    const NEARER: f64 = 0.05;

    /** Aims at the player, unless the view from before still holds. */
    pub fn aimed(before: Option<SunView>, sun: DVec3, player: DVec3) -> SunView {
        let offset = player - sun;
        let distance = offset.length().max(1.0);
        if let Some(before) = before {
            let still = before.sun.distance(sun) < 1.0 + distance * 1e-5;
            let held = DVec3::new(
                before.turn.x_axis.z,
                before.turn.y_axis.z,
                before.turn.z_axis.z,
            );
            if still
                && held.dot(offset / distance) > Self::TURNED.cos()
                && (distance / before.distance - 1.0).abs() < Self::NEARER
            {
                return before;
            }
        }
        let away = offset / distance;
        let up = if away.y.abs() < 0.9 {
            DVec3::Y
        } else {
            DVec3::X
        };
        let right = up.cross(away).normalize();
        SunView {
            sun,
            turn: DMat3::from_cols(right, away.cross(right), away).transpose(),
            distance,
        }
    }

    /** `turn` is from the directions of the camera to those of the world. */
    pub fn seen(&self, player: DVec3, turn: DMat3) -> SeenFromSun {
        SeenFromSun {
            turn: self.turn * turn,
            place: self.turn * (player - self.sun),
        }
    }

    /** The maps for a player who sees the sun like this. `spread` is how far from its middle the view reaches in the
    corners, at a distance of 1. A sun that is too near has fewer maps. */
    pub fn maps(
        &self,
        seen: SeenFromSun,
        spread: f64,
        detail: ShadowDetail,
    ) -> impl Iterator<Item = SunMap> {
        // The player may come as much nearer as this before the view is aimed again.
        let least = self.distance * (1.0 - Self::NEARER) * Self::TURNED.cos();
        let mut held = 0.0;
        detail.depths().map_while(move |depth| {
            // The smallest sphere that holds the view from where the map before ends up to this depth.
            let ahead = ((depth + held) / 2.0 * (1.0 + spread * spread)).min(depth);
            let radius = (depth - ahead).hypot(depth * spread) / ShadowDetail::UNFADED;
            held = depth;
            let least = least - ahead;
            if least < radius * 3.0 {
                return None;
            }
            let center = seen.turn.z_axis * ahead;
            let place = seen.place + center;
            // A sphere that is seen from the side looks a little wider.
            let half_width = radius / (least - radius) * 1.05;
            let pixel = 2.0 * half_width / detail.size as f64;
            // The maps for short shadows have pixels twice as wide, and they may not crawl either.
            let step = 2.0 * pixel;
            Some(SunMap {
                middle: (place.truncate() / place.z / step).round() * step,
                half_width: half_width + step,
                pixel,
                near: place.z - radius,
                far: place.z + radius,
                depth,
                ahead,
                center,
                radius,
            })
        })
    }
}

impl SunMap {
    /** From the space of the camera to the map. */
    pub fn clip_from_view(&self, seen: &SeenFromSun) -> Mat4 {
        let rows = seen.turn.transpose();
        let (x, y, z) = (rows.x_axis, rows.y_axis, rows.z_axis);
        let depth = self.far / (self.far - self.near);
        let row = |turned: DVec3, moved: f64| turned.as_vec3().extend(moved as f32);
        Mat4::from_cols(
            row(
                (x - z * self.middle.x) / self.half_width,
                (seen.place.x - seen.place.z * self.middle.x) / self.half_width,
            ),
            row(
                (y - z * self.middle.y) / self.half_width,
                (seen.place.y - seen.place.z * self.middle.y) / self.half_width,
            ),
            row(z * depth, (seen.place.z - self.near) * depth),
            row(z, seen.place.z),
        )
        .transpose()
    }

    /** Whether the shadow of something of this radius takes more than a few of its pixels. If not, then neither does it in
    the maps that reach farther. */
    pub fn shows(&self, radius: f64) -> bool {
        radius > 3.0 * self.pixel * self.far
    }

    /** Whether something can throw a shadow into it. What is nearer to the sun always can, however near. `offset` is from
    the player, in the directions of the sun. */
    pub fn is_reached(&self, offset: DVec3, radius: f64) -> bool {
        falls_into(offset - self.center, radius, self.radius)
    }

    /** Whether the shadow of something can be seen at all, if this is the map that reaches farthest. */
    pub fn is_seen(&self, offset: DVec3, radius: f64) -> bool {
        falls_into(offset, radius, self.depth)
    }

    pub fn middle_and_size(&self) -> Vec4 {
        Vec3::new(
            self.middle.x as f32,
            self.middle.y as f32,
            self.half_width as f32,
        )
        .extend(self.radius as f32)
    }
}

/** Whether the shadow of something falls into a sphere. `offset` is from the middle of the sphere. */
fn falls_into(offset: DVec3, radius: f64, sphere: f64) -> bool {
    let reach = sphere + radius;
    offset.z < reach && offset.truncate().length_squared() < reach * reach
}

#[cfg(test)]
mod tests {
    use super::{SeenFromSun, ShadowDetail, SunMap, SunView};
    use crate::{ShadowQuality, ShadowSettings};
    use glam::{DMat3, DVec2, DVec3, Vec4Swizzles};

    const SUN: DVec3 = DVec3::new(3000.0, 200.0, -1000.0);
    const PLAYER: DVec3 = DVec3::new(-30000.0, 4000.0, 15000.0);
    const DETAIL: ShadowDetail = ShadowDetail {
        size: 4096,
        count: 10,
        step: 1,
        looks: 0,
        short: true,
    };

    fn maps(
        view: &SunView,
        player: DVec3,
        looking: f64,
        spread: f64,
        detail: ShadowDetail,
    ) -> (SeenFromSun, Vec<SunMap>) {
        let seen = view.seen(player, DMat3::from_rotation_y(looking));
        (seen, view.maps(seen, spread, detail).collect())
    }

    #[test]
    fn all_that_is_seen_is_in_a_map() {
        let view = SunView::aimed(None, SUN, PLAYER);
        // As far as the player can move before the view is aimed again.
        for moved in [
            DVec3::ZERO,
            DVec3::new(900.0, 0.0, -600.0),
            DVec3::new(-300.0, 1500.0, 0.0),
        ] {
            let player = PLAYER + moved;
            assert_eq!(SunView::aimed(Some(view), SUN, player), view);
            let views = [(0.7, 0.8), (2.5, 0.4), (4.0, 1.3)];
            let details = ShadowQuality::ALL.into_iter().filter_map(|quality| {
                ShadowDetail::of(ShadowSettings {
                    quality,
                    ..Default::default()
                })
            });
            for ((looking, spread), detail) in
                details.flat_map(|detail| views.map(|view| (view, detail)))
            {
                let (seen, maps) = maps(&view, player, looking, spread, detail);
                assert_eq!(maps.len(), detail.depths().len());
                assert_eq!(maps.last().unwrap().depth, 4096.0);
                for step in 0..4000 {
                    let (depth, around) = (step as f64 + 0.5, step as f64 * 2.4);
                    let across = DVec2::from_angle(around) * depth * spread;
                    let place = across.extend(depth);
                    let share = |map: &&SunMap| place.distance(DVec3::Z * map.ahead) / map.radius;
                    let map = maps
                        .iter()
                        .find(|map| share(map) <= ShadowDetail::UNFADED + 1e-9)
                        .expect("no map holds what is seen");
                    let clip = map.clip_from_view(&seen) * place.as_vec3().extend(1.0);
                    let clip = clip.xyz() / clip.w;
                    assert!(clip.x.abs() <= 1.0 && clip.y.abs() <= 1.0, "{clip}");
                    assert!((-0.001..=1.001).contains(&clip.z), "{clip}");
                }
            }
        }
    }

    #[test]
    fn the_last_map_reaches_the_distance() {
        for quality in [ShadowQuality::Low, ShadowQuality::Medium] {
            for distance in [1024.0, 2048.0, 4096.0] {
                let detail = ShadowDetail::of(ShadowSettings {
                    quality,
                    distance,
                    short: false,
                });
                assert_eq!(detail.unwrap().depths().last(), Some(distance));
            }
        }
    }

    #[test]
    fn a_map_moves_by_whole_pixels() {
        let view = SunView::aimed(None, SUN, PLAYER);
        let moved = PLAYER + DVec3::new(37.3, -21.9, 55.1);
        let (_, before) = maps(&view, PLAYER, 0.7, 0.8, DETAIL);
        let (_, after) = maps(&view, moved, 0.9, 0.8, DETAIL);
        for (before, after) in before.iter().zip(&after) {
            assert_eq!(before.half_width, after.half_width);
            let pixels = (after.middle - before.middle) / (2.0 * before.pixel);
            assert!((pixels - pixels.round()).length() < 1e-4, "{pixels}");
        }
    }

    #[test]
    fn a_near_sun_has_fewer_maps() {
        let player = SUN + DVec3::new(0.0, 0.0, 1000.0);
        let view = SunView::aimed(None, SUN, player);
        assert_eq!(maps(&view, player, 0.0, 0.8, DETAIL).1.len(), 6);
    }

    #[test]
    fn what_stands_before_the_sun_reaches_every_map() {
        let view = SunView::aimed(None, SUN, PLAYER);
        for map in maps(&view, PLAYER, 0.7, 0.8, DETAIL).1 {
            let to_sun = DVec3::new(0.0, 0.0, -9000.0);
            assert!(map.is_reached(map.center + to_sun, 500.0));
            assert!(!map.is_reached(map.center - to_sun, 500.0));
            assert!(!map.is_reached(map.center + DVec3::new(9000.0, 0.0, 0.0), 500.0));
        }
    }
}
