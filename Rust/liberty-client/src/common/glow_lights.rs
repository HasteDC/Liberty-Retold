use crate::common::EngineLightBase;
use crate::common::ListedLights;
use glam::Vec3;
use liberty_engine::cameras::IRenderCamera;
use liberty_graphics::{Light, ListedLight};
use liberty_platform::{LightType, Settings};
use liberty_rendering::alchemy::FxGlow;
use liberty_rendering::interop::RenderHost;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static USED: bool = Settings::flag("Graphics", "EffectLights", true);
    static FALLOFFS: [Rc<[f32]>; GlowLights::REACHES.len()] = GlowLights::REACHES.map(GlowLights::falloff);
    static ROOM_GLOWS: RefCell<Vec<FxGlow>> = RefCell::default();
}

/** The lights that glowing effects cast on what is around them. */
pub struct GlowLights;

impl GlowLights {
    /** How far glows shine, in their own radii. Each takes the first reach at which it is faint enough. */
    const REACHES: [f32; 4] = [4.0, 8.0, 14.0, 24.0];
    /** The energy a glow may have left at the end of its reach. */
    const LEFT_AT_END: f32 = 0.01;
    /** How much stronger the lights are than the glows are bright. Sprites of effects are made to be seen against
    space, much fainter than what they show would be. */
    const STRENGTH: f32 = 2.0;
    /** Glows with less energy than this are not worth a light. */
    const FAINTEST: f32 = 0.01;
    /** The most glows that light a scene. The ones that look largest and brightest are taken. */
    const MOST: usize = 256;

    /** Whether effects light what is around them, which the settings can forbid. */
    pub fn are_used() -> bool {
        USED.with(|used| *used) && ListedLights::are_used()
    }

    /** How a disc that glows lights a surface facing it at even steps over its reach, as the display shows it. */
    fn falloff(reach: f32) -> Rc<[f32]> {
        let light = |step| {
            let radii = reach * step as f32 / ListedLight::CURVE_STEPS as f32;
            1.0 / (1.0 + radii * radii)
        };
        let last = light(ListedLight::CURVE_STEPS);
        (0..=ListedLight::CURVE_STEPS)
            .map(|step| (light(step) - last).max(0.0).powf(1.0 / 2.2))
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
                let near = (glow.position - eye).length_squared();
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
        let position = if RenderHost::pipeline().borrow().view_space_lights() {
            camera.inverse_transform().transform_point3(glow.position)
        } else {
            glow.position
        };
        let energy = glow.energy * Self::STRENGTH;
        let faint = |reach: &f32| energy.max_element() < Self::LEFT_AT_END * (1.0 + reach * reach);
        let reach = Self::REACHES
            .iter()
            .position(faint)
            .unwrap_or(Self::REACHES.len() - 1);
        let mut light = Light {
            r#type: LightType::Point,
            diffuse: energy.powf(1.0 / 2.2).extend(1.0),
            range: glow.radius * Self::REACHES[reach],
            constant_attenuation: 1.0,
            ..Light::default()
        };
        EngineLightBase::set_pipeline_vector(&mut light.position, position);
        ListedLight {
            light,
            group: ListedLight::EVERY_GROUP,
            from_effect: true,
            curve: Some(FALLOFFS.with(|falloffs| falloffs[reach].clone())),
        }
    }

    /** Remembers the glow of an effect that is drawn in a room, to light the room when it is drawn next. */
    pub fn remember(glow: Option<FxGlow>) {
        if Self::are_used() {
            ROOM_GLOWS.with_borrow_mut(|glows| glows.extend(glow));
        }
    }

    pub fn take_remembered() -> Vec<FxGlow> {
        ROOM_GLOWS.take()
    }

    /** A glow between two others, so that it does not flicker with single particles. */
    pub fn between(last: Option<FxGlow>, new: Option<FxGlow>, share: f32) -> Option<FxGlow> {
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
        };
        (mixed.energy.max_element() > Self::FAINTEST * 0.1).then_some(mixed)
    }
}
