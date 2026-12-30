use crate::common::EngineLightBase;
use crate::common::ListedLights;
use glam::{Affine3, Vec3};
use liberty_engine::cameras::IRenderCamera;
use liberty_graphics::{Light, LightSource, ListedLight};
use liberty_platform::LightType;
use liberty_rendering::alchemy::FxGlow;
use liberty_rendering::interop::RenderHost;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static REACHES: Vec<f32> = (0..GlowLights::REACHES).map(GlowLights::reach).collect();
    static DISC_FALLOFFS: Vec<Rc<[f32]>> = GlowLights::falloffs(|radii| 1.0 / (1.0 + radii * radii));
    static LINE_FALLOFFS: Vec<Rc<[f32]>> = GlowLights::falloffs(|radii| 1.0 / (1.0 + radii));
    static ROOM_GLOWS: RefCell<Vec<(LightSource, FxGlow)>> = RefCell::default();
}

/** The lights that glowing effects cast on what is around them. */
pub struct GlowLights;

/** What the player can see. */
struct View {
    eye: Vec3,
    /** The directions away from the view: behind the player and across its four sides. */
    away: [Vec3; 5],
    /** From the world to the space the lights are given in. */
    to_scene: Affine3,
}

impl View {
    fn new(camera: &Rc<dyn IRenderCamera>) -> Self {
        let beside = camera.seen_beside();
        let orientation = camera.orientation();
        let away = [
            Vec3::Z,
            Vec3::new(1.0, 0.0, beside.x),
            Vec3::new(-1.0, 0.0, beside.x),
            Vec3::new(0.0, 1.0, beside.y),
            Vec3::new(0.0, -1.0, beside.y),
        ];
        let to_scene = if RenderHost::pipeline().borrow().view_space_lights() {
            camera.inverse_transform()
        } else {
            Affine3::IDENTITY
        };
        Self {
            eye: camera.position(),
            away: away.map(|way| orientation * way.normalize()),
            to_scene,
        }
    }

    /** Whether a glow lights anything in view, if it shines this far. */
    fn is_reached(&self, glow: &FxGlow, reach: f32) -> bool {
        let start = glow.position - self.eye;
        !self.away.iter().any(|way| {
            let beyond = start.dot(*way);
            beyond.min(beyond + glow.line.dot(*way)) > reach
        })
    }
}

impl GlowLights {
    /** How many reaches there are for glows, how far the nearest and the farthest one shines, in radii of the glow.
    Each glow takes the first at which it is faint enough. They lie so close that no glow is seen to change its own. */
    const REACHES: usize = 16;
    const NEAREST_REACH: f32 = 4.0;
    const FARTHEST_REACH: f32 = 24.0;
    /** The energy a glow may have left at the end of its reach. */
    const LEFT_AT_END: f32 = 0.01;
    /** How much stronger the lights are than the glows are bright. Sprites of effects are made to be seen against
    space, much fainter than what they show would be. */
    const STRENGTH: f32 = 2.0;
    /** Glows with less energy than this are not worth a light. Those with a little more fade in. */
    const FAINTEST: f32 = 0.01;
    /** Glows that look smaller than this are not worth a light either, by their radius as a share of their distance. It is
    about a pixel, and the game draws no smaller lamps. */
    const SMALLEST: f32 = 0.001;
    /** How many seconds it takes until most of a change is seen. A flame is made of sprites that come and go at random,
    and its light is not to flicker with each. */
    const SETTLING_SECONDS: f32 = 0.25;
    /** The most glows that light a scene. The ones that look largest and brightest are taken. */
    const MOST: usize = 2048;

    fn reach(step: usize) -> f32 {
        let share = step as f32 / (Self::REACHES - 1) as f32;
        Self::NEAREST_REACH * (Self::FARTHEST_REACH / Self::NEAREST_REACH).powf(share)
    }

    /** How a glow lights a surface facing it at even steps over each reach, as the display shows it. `light` says how at so
    many radii of the glow: one of a line loses less on the way than one of a disc. */
    fn falloffs(light: impl Fn(f32) -> f32) -> Vec<Rc<[f32]>> {
        let falloff = |reach: f32| {
            let last = light(reach);
            (0..=ListedLight::CURVE_STEPS)
                .map(|step| light(reach * step as f32 / ListedLight::CURVE_STEPS as f32))
                .map(|light| (light - last).max(0.0).powf(1.0 / 2.2))
                .collect()
        };
        (0..Self::REACHES)
            .map(|step| falloff(Self::reach(step)))
            .collect()
    }

    /** The first step whose reach is not nearer than this. */
    fn step_of(reach: f32) -> usize {
        let share =
            (reach / Self::NEAREST_REACH).ln() / (Self::FARTHEST_REACH / Self::NEAREST_REACH).ln();
        // A little less than a whole step farther is as good.
        let step = (share * (Self::REACHES - 1) as f32 - 0.001).ceil();
        (step.max(0.0) as usize).min(Self::REACHES - 1)
    }

    /** The lights of the glows of a scene that can be seen, for objects of every group. */
    pub fn listed(
        glows: impl Iterator<Item = (LightSource, FxGlow)>,
        camera: &Rc<dyn IRenderCamera>,
    ) -> Vec<ListedLight> {
        let view = View::new(camera);
        let mut found: Vec<(f32, ListedLight)> = glows
            .filter_map(|(source, glow)| Self::light(source, &glow, &view))
            .collect();
        if found.len() > Self::MOST {
            found.sort_by(|(first, _), (second, _)| second.total_cmp(first));
            found.truncate(Self::MOST);
        }
        found.into_iter().map(|(_, light)| light).collect()
    }

    /** The light of a glow and how large and bright it looks, or None if nothing would be seen of it. */
    fn light(source: LightSource, glow: &FxGlow, view: &View) -> Option<(f32, ListedLight)> {
        let brightest = glow.energy.max_element();
        let distance = (glow.nearest(view.eye) - view.eye).length();
        let size = glow.radius / distance.max(glow.radius);
        let fading_in = (brightest / Self::FAINTEST).min(size / Self::SMALLEST) - 1.0;
        if fading_in <= 0.0 {
            return None;
        }
        let energy = glow.energy * (Self::STRENGTH * fading_in.min(1.0));
        let is_line = glow.line != Vec3::ZERO;
        let radii = (energy.max_element() / Self::LEFT_AT_END - 1.0).max(0.0);
        let radii = if is_line { radii } else { radii.sqrt() };
        let step = Self::step_of(radii);
        let range = glow.radius * REACHES.with(|reaches| reaches[step]);
        if !view.is_reached(glow, range * ListedLight::REACH) {
            return None;
        }
        let to_scene = &view.to_scene;
        let position = to_scene.transform_point3(glow.position);
        let mut light = Light {
            r#type: match glow.cone {
                Some(_) => LightType::Spot,
                None => LightType::Point,
            },
            diffuse: energy.extend(1.0),
            range,
            constant_attenuation: 1.0,
            ..Light::default()
        };
        EngineLightBase::set_pipeline_vector(&mut light.position, position);
        if let Some(cone) = glow.cone {
            let direction = to_scene.transform_vector3(cone.direction);
            EngineLightBase::set_pipeline_vector(&mut light.direction, direction);
            light.theta = 2.0 * cone.full.acos();
            light.phi = 2.0 * cone.none.acos();
            light.falloff = 1.0;
        } else {
            let direction = to_scene.transform_vector3(glow.line);
            EngineLightBase::set_pipeline_vector(&mut light.direction, direction);
        }
        let falloffs = if is_line {
            &LINE_FALLOFFS
        } else {
            &DISC_FALLOFFS
        };
        let light = ListedLight {
            light,
            group: ListedLight::EVERY_GROUP,
            from_effect: true,
            source,
            curve: Some(falloffs.with(|falloffs| falloffs[step].clone())),
            length: glow.line.length(),
        };
        Some((brightest * size * size, light))
    }

    /** Remembers the glow of an effect that is drawn in a room, to light the room when it is drawn next. */
    pub fn remember(source: LightSource, glow: Option<FxGlow>) {
        if ListedLights::are_used() {
            ROOM_GLOWS.with_borrow_mut(|glows| glows.extend(glow.map(|glow| (source, glow))));
        }
    }

    pub fn take_remembered() -> Vec<(LightSource, FxGlow)> {
        ROOM_GLOWS.take()
    }

    /** What is seen of a glow some seconds after the last one. */
    pub fn settled(last: Option<FxGlow>, new: Option<FxGlow>, seconds: f32) -> Option<FxGlow> {
        let share = 1.0 - (-seconds / Self::SETTLING_SECONDS).exp();
        let dark = |glow: FxGlow| FxGlow {
            energy: Vec3::ZERO,
            ..glow
        };
        let (last, new) = match (last, new) {
            (None, None) => return None,
            (Some(last), None) => (last, dark(last)),
            (None, Some(new)) => (new, new),
            (Some(last), Some(new)) => (last, new),
        };
        let mixed = FxGlow {
            position: last.position.lerp(new.position, share),
            energy: last.energy.lerp(new.energy, share),
            radius: last.radius + (new.radius - last.radius) * share,
            cone: new.cone,
            line: new.line,
        };
        (mixed.energy.max_element() > Self::FAINTEST * 0.1).then_some(mixed)
    }
}

#[cfg(test)]
mod tests {
    use super::{GlowLights, View};
    use glam::{Affine3, Vec3};
    use liberty_rendering::alchemy::FxGlow;

    #[test]
    fn a_glow_beside_the_view_counts_if_it_reaches_in() {
        // This view is as wide as it is deep, to the right and upward.
        let view = View {
            eye: Vec3::ZERO,
            away: [
                Vec3::Z,
                Vec3::new(1.0, 0.0, 1.0).normalize(),
                Vec3::new(-1.0, 0.0, 1.0).normalize(),
                Vec3::new(0.0, 1.0, 1.0).normalize(),
                Vec3::new(0.0, -1.0, 1.0).normalize(),
            ],
            to_scene: Affine3::IDENTITY,
        };
        let lamp = |place| FxGlow::of_lamp(place, Vec3::ONE, 1.0, None);
        assert!(view.is_reached(&lamp(Vec3::new(5.0, 0.0, -10.0)), 1.0));
        assert!(!view.is_reached(&lamp(Vec3::new(20.0, 0.0, -10.0)), 5.0));
        assert!(view.is_reached(&lamp(Vec3::new(20.0, 0.0, -10.0)), 8.0));
        assert!(!view.is_reached(&lamp(Vec3::Z * 10.0), 5.0));
        // A beam across the view, whose ends are both beside it.
        let (left, right) = (Vec3::new(-50.0, 0.0, -10.0), Vec3::new(50.0, 0.0, -10.0));
        assert!(view.is_reached(&FxGlow::of_beam(left, right, Vec3::ONE, 1.0), 1.0));
    }

    #[test]
    fn a_glow_takes_the_first_reach_that_is_far_enough() {
        for reach in [0.5, 4.0, 4.1, 7.3, 15.0, 23.9, 24.0, 90.0] {
            let step = GlowLights::step_of(reach);
            let last = GlowLights::REACHES - 1;
            assert!(step == last || GlowLights::reach(step) >= reach * 0.999);
            assert!(step == 0 || GlowLights::reach(step - 1) < reach);
        }
        assert_eq!(GlowLights::step_of(0.0), 0);
    }
}
