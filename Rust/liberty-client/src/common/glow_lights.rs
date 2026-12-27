use crate::common::EngineLightBase;
use crate::common::ListedLights;
use glam::{Affine3, Vec3};
use liberty_engine::cameras::IRenderCamera;
use liberty_graphics::{Light, ListedLight};
use liberty_platform::LightType;
use liberty_rendering::alchemy::FxGlow;
use liberty_rendering::interop::RenderHost;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static DISC_FALLOFFS: Vec<Rc<[f32]>> = GlowLights::falloffs(|radii| 1.0 / (1.0 + radii * radii));
    static LINE_FALLOFFS: Vec<Rc<[f32]>> = GlowLights::falloffs(|radii| 1.0 / (1.0 + radii));
    static ROOM_GLOWS: RefCell<Vec<FxGlow>> = RefCell::default();
}

/** The lights that glowing effects cast on what is around them. */
pub struct GlowLights;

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

    /** The lights of the glows of a scene, for objects of every group. */
    pub fn listed(
        glows: impl Iterator<Item = FxGlow>,
        camera: &Rc<dyn IRenderCamera>,
    ) -> Vec<ListedLight> {
        let eye = camera.position();
        let mut found: Vec<(f32, FxGlow)> = glows
            .filter(|glow| glow.energy.max_element() > Self::FAINTEST)
            .map(|glow| {
                let near = (glow.nearest(eye) - eye).length_squared();
                let square = glow.radius * glow.radius;
                (glow.energy.max_element() * square / near.max(square), glow)
            })
            .collect();
        found.sort_by(|(first, _), (second, _)| second.total_cmp(first));
        found.truncate(Self::MOST);
        found
            .into_iter()
            .map(|(_, glow)| Self::light(&glow, camera))
            .collect()
    }

    fn light(glow: &FxGlow, camera: &Rc<dyn IRenderCamera>) -> ListedLight {
        let to_scene = if RenderHost::pipeline().borrow().view_space_lights() {
            camera.inverse_transform()
        } else {
            Affine3::IDENTITY
        };
        let position = to_scene.transform_point3(glow.position);
        let brightest = glow.energy.max_element();
        let fading_in = ((brightest - Self::FAINTEST) / Self::FAINTEST).clamp(0.0, 1.0);
        let energy = glow.energy * (Self::STRENGTH * fading_in);
        let is_line = glow.line != Vec3::ZERO;
        let radii = (energy.max_element() / Self::LEFT_AT_END - 1.0).max(0.0);
        let radii = if is_line { radii } else { radii.sqrt() };
        let step = (0..Self::REACHES - 1)
            .find(|step| Self::reach(*step) >= radii)
            .unwrap_or(Self::REACHES - 1);
        let mut light = Light {
            r#type: match glow.cone {
                Some(_) => LightType::Spot,
                None => LightType::Point,
            },
            diffuse: energy.powf(1.0 / 2.2).extend(1.0),
            range: glow.radius * Self::reach(step),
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
        ListedLight {
            light,
            group: ListedLight::EVERY_GROUP,
            from_effect: true,
            curve: Some(falloffs.with(|falloffs| falloffs[step].clone())),
            length: glow.line.length(),
        }
    }

    /** Remembers the glow of an effect that is drawn in a room, to light the room when it is drawn next. */
    pub fn remember(glow: Option<FxGlow>) {
        if ListedLights::are_used() {
            ROOM_GLOWS.with_borrow_mut(|glows| glows.extend(glow));
        }
    }

    pub fn take_remembered() -> Vec<FxGlow> {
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
