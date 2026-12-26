use crate::ClientConfig;
use crate::ConfigOption;
use crate::common::EngineLight;
use crate::common::EngineLightBase;
use crate::common::GlowLights;
use crate::common::Graph;
use crate::common::GraphRange;
use glam::Vec3;
use liberty_engine::cameras::IRenderCamera;
use liberty_game::common::ObjectType;
use liberty_graphics::{LightSelection, ListedLight};
use liberty_platform::LightType;
use liberty_rendering::alchemy::FxGlow;
use liberty_rendering::interop::RenderHost;
use liberty_rendering::pipeline_extensions::pipeline_values;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    static CURVES: RefCell<HashMap<String, Rc<[f32]>>> = RefCell::default();
}

/** Lights a scene by the list of all its lights, which is given to the pipeline once for each time the scene is
drawn, where the pipeline can take one. Otherwise the lights that reach an object are looked for and enabled before
it is drawn. */
pub struct ListedLights;

impl ListedLights {
    pub fn are_used() -> bool {
        ClientConfig::is_option_on(ConfigOption::Lighting)
            && RenderHost::pipeline().borrow().takes_listed_lights()
    }

    /** Gives the lights of a scene, each with its group, and those of glowing effects to the pipeline. */
    pub fn give(
        lights: impl Iterator<Item = (Rc<dyn EngineLight>, u8)>,
        glows: impl Iterator<Item = FxGlow>,
        camera: &Rc<dyn IRenderCamera>,
    ) {
        if Self::are_used() {
            let listed = lights
                .filter_map(|(light, group)| Self::listed(&*light, group, camera))
                .chain(GlowLights::listed(glows, camera))
                .collect();
            RenderHost::pipeline()
                .borrow_mut()
                .list_lights(listed, camera.orientation());
        }
    }

    /** Has the listed lights of a group, and no others, shine on what is drawn next. */
    pub fn select(selection: LightSelection) {
        EngineLightBase::disable_all();
        RenderHost::pipeline()
            .borrow_mut()
            .select_listed_lights(Some(selection));
    }

    /** How much of its lights an object in space reflects. */
    pub fn gloss_of(r#type: ObjectType) -> u8 {
        match r#type {
            ObjectType::Moon | ObjectType::Planet | ObjectType::Sun => LightSelection::DULL,
            ObjectType::BlackHole | ObjectType::JumpHole => LightSelection::DULL,
            ObjectType::Asteroid => LightSelection::STONE,
            _ => LightSelection::METAL,
        }
    }

    fn listed(
        light: &dyn EngineLight,
        group: u8,
        camera: &Rc<dyn IRenderCamera>,
    ) -> Option<ListedLight> {
        let base = light.engine_light_base();
        let mut values = base.light.get();
        let r#type = base.r#type.get();
        let positional = r#type == LightType::Point || r#type == LightType::Spot;
        if !base.enabled.get()
            || !(positional || r#type == LightType::Directional)
            || (positional && values.range <= 0.0)
        {
            return None;
        }

        let mut curve = None;
        if !base.has_fixed_values.get() {
            let attenuation_curve = base.attenuation_curve.borrow().clone();
            let mut color = Vec3::default();
            if light.get_source_color(&mut color) || attenuation_curve.is_some() {
                values.diffuse.r = color.x;
                values.diffuse.g = color.y;
                values.diffuse.b = color.z;
                values.diffuse.a = 1.0;
            }
            if EngineLightBase::is_black(color) {
                return None;
            }
            curve = attenuation_curve.map(|curve| Self::sampled(&*curve));
        }

        let mut position = base.transform.get().translation;
        let mut direction = light.get_direction();
        if RenderHost::pipeline().borrow().view_space_lights() {
            let to_camera = camera.inverse_transform();
            position = to_camera.transform_point3(position);
            direction = to_camera.transform_vector3(direction);
        }
        EngineLightBase::set_pipeline_vector(&mut values.position, position);
        EngineLightBase::set_pipeline_vector(&mut values.direction, direction);
        if r#type == LightType::Spot && base.animated.get() {
            // Such a cone is turned to whatever it lights.
            values.r#type = LightType::Point;
        }
        Some(ListedLight {
            light: pipeline_values(&values),
            group,
            from_effect: base.effect_owned.get(),
            curve,
        })
    }

    /** The values of a curve at even steps over its range. */
    fn sampled(curve: &dyn Graph) -> Rc<[f32]> {
        const RANGE: f32 = 1000.0;
        CURVES.with_borrow_mut(|curves| {
            curves
                .entry(curve.get_name())
                .or_insert_with(|| {
                    let range = GraphRange::new(true, 0.0, RANGE);
                    (0..=ListedLight::CURVE_STEPS)
                        .map(|step| {
                            let share = step as f32 / ListedLight::CURVE_STEPS as f32;
                            curve.get_value(share * RANGE, Some(&range))
                        })
                        .collect()
                })
                .clone()
        })
    }
}
