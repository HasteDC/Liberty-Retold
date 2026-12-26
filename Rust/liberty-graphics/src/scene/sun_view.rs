use glam::{DMat3, DVec2, DVec3, Mat4, Vec3, Vec4};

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
    /** The radii of the spheres around the player that each have a map, in metres. */
    pub radii: &'static [f64],
    /** The width of a map in pixels. */
    pub size: u32,
}

impl ShadowDetail {
    /** One of them is for the ship of the player. */
    pub const MOST_MAPS: usize = 7;

    const LOW: Self = Self {
        radii: &[80.0, 334.0, 1143.0, 4000.0],
        size: 2048,
    };
    const HIGH: Self = Self {
        radii: &[40.0, 100.0, 250.0, 630.0, 1600.0, 4000.0],
        size: 4096,
    };
    const VERY_HIGH: Self = Self {
        size: 8192,
        ..Self::HIGH
    };

    /** The detail for the number in the settings, where 0 is no shadows. */
    pub fn of(level: u32) -> Option<Self> {
        match level {
            0 => None,
            1 => Some(Self::LOW),
            2 => Some(Self::HIGH),
            _ => Some(Self::VERY_HIGH),
        }
    }
}

/** One of the maps: it holds a sphere around the player, whichever way they look, or around their ship. */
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
    /** The middle of its sphere, from the player and in the directions of the sun. */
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

    /** The maps for a player who is there, the first one for their ship. The place of the ship is given from the player and
    in the directions of the sun, with its radius. A sun that is too near has fewer maps. */
    pub fn maps(
        &self,
        player: DVec3,
        ship: Option<(DVec3, f64)>,
        detail: ShadowDetail,
    ) -> impl Iterator<Item = SunMap> {
        let place = self.turn * (player - self.sun);
        // The player may come as much nearer as this before the view is aimed again.
        let least = self.distance * (1.0 - Self::NEARER) * Self::TURNED.cos();
        let around = detail.radii.iter().map(|&radius| (DVec3::ZERO, radius));
        ship.into_iter()
            .chain(around)
            .map_while(move |(center, radius)| {
                if least < radius * 3.0 {
                    return None;
                }
                // A sphere that is seen from the side looks a little wider.
                let half_width = radius / (least - radius) * 1.05;
                let pixel = 2.0 * half_width / detail.size as f64;
                let place = place + center;
                Some(SunMap {
                    middle: (place.truncate() / place.z / pixel).round() * pixel,
                    half_width: half_width + pixel,
                    pixel,
                    near: place.z - radius,
                    far: place.z + radius,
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

    /** Whether something can throw a shadow into it that is worth it, which takes a few pixels. What is nearer to the sun always
    can, however near. `offset` is from the player, in the directions of the sun. */
    pub fn is_reached(&self, offset: DVec3, radius: f64) -> bool {
        let pixel = self.pixel * self.far;
        let offset = offset - self.center;
        let reach = self.radius + radius;
        radius > 3.0 * pixel && offset.z < reach && offset.truncate().length() < reach
    }

    pub fn middle_size_and_near(&self) -> Vec4 {
        Vec3::new(
            self.middle.x as f32,
            self.middle.y as f32,
            self.half_width as f32,
        )
        .extend(self.near as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::{ShadowDetail, SunView};
    use glam::{DMat3, DVec3, Vec4Swizzles};

    const SUN: DVec3 = DVec3::new(3000.0, 200.0, -1000.0);
    const DETAIL: ShadowDetail = ShadowDetail::HIGH;
    const SHIP: Option<(DVec3, f64)> = Some((DVec3::new(20.0, -30.0, 25.0), 12.0));

    fn directions() -> impl Iterator<Item = DVec3> {
        (0..200).map(|index| {
            let (up, around) = (1.0 - index as f64 / 100.0, index as f64 * 2.4);
            let across = (1.0 - up * up).max(0.0).sqrt();
            DVec3::new(across * around.cos(), up, across * around.sin())
        })
    }

    #[test]
    fn a_map_holds_all_of_its_sphere() {
        let first = DVec3::new(-20000.0, 4000.0, 15000.0);
        let view = SunView::aimed(None, SUN, first);
        // As far as the player can move before the view is aimed again.
        for moved in [
            DVec3::ZERO,
            DVec3::new(900.0, 0.0, -600.0),
            DVec3::new(-300.0, 1500.0, 0.0),
        ] {
            let player = first + moved;
            assert_eq!(SunView::aimed(Some(view), SUN, player), view);
            let seen = view.seen(player, DMat3::from_rotation_y(0.7));
            assert_eq!(view.maps(player, SHIP, DETAIL).count(), 7);
            for map in view.maps(player, SHIP, DETAIL) {
                let clip = map.clip_from_view(&seen);
                let center = seen.turn.transpose() * map.center;
                for direction in directions() {
                    let place = clip * (center + direction * map.radius).as_vec3().extend(1.0);
                    let place = place.xyz() / place.w;
                    assert!(place.x.abs() <= 1.0 && place.y.abs() <= 1.0, "{place}");
                    assert!((-0.001..=1.001).contains(&place.z), "{place}");
                }
            }
        }
    }

    #[test]
    fn a_map_moves_by_whole_pixels() {
        let first = DVec3::new(-20000.0, 4000.0, 15000.0);
        let view = SunView::aimed(None, SUN, first);
        let maps: Vec<_> = view.maps(first, SHIP, DETAIL).collect();
        for (map, moved) in
            maps.iter()
                .zip(view.maps(first + DVec3::new(37.3, -21.9, 55.1), SHIP, DETAIL))
        {
            assert_eq!(map.half_width, moved.half_width);
            let pixels = (moved.middle - map.middle) / map.pixel;
            assert!((pixels - pixels.round()).length() < 1e-4, "{pixels}");
        }
    }

    #[test]
    fn a_near_sun_has_fewer_maps() {
        let player = SUN + DVec3::new(0.0, 0.0, 1000.0);
        assert_eq!(
            SunView::aimed(None, SUN, player)
                .maps(player, SHIP, DETAIL)
                .count(),
            4
        );
    }

    #[test]
    fn what_stands_before_the_sun_reaches_every_map() {
        let player = DVec3::new(-20000.0, 4000.0, 15000.0);
        let view = SunView::aimed(None, SUN, player);
        for map in view.maps(player, SHIP, DETAIL) {
            assert!(map.is_reached(DVec3::new(0.0, 0.0, -9000.0), 500.0));
            assert!(!map.is_reached(DVec3::new(0.0, 0.0, 9000.0), 500.0));
            assert!(!map.is_reached(DVec3::new(9000.0, 0.0, 0.0), 500.0));
        }
    }
}
