use crate::flight::AsteroidFields;
use crate::flight::ClientGameObject;
use crate::flight::NearObjects;
use glam::Vec3;
use liberty_engine::cameras::IRenderCamera;
use liberty_game::common::ObjectType;
use liberty_graphics::{ShadowQuality, ShadowSettings};
use liberty_rendering::interop::RenderHost;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static SUN_SHADOWS_SETTINGS: Cell<ShadowSettings> = Cell::default();
}

/** Has the ships, stations and asteroids around the player throw shadows in the light of the sun. They do so apart from the view of
the player, so that the shadow of something behind them does not vanish. */
pub struct SunShadows;

impl SunShadows {
    /** The value of the option is the place of a quality in ShadowQuality::ALL. */
    pub fn set_quality(value: f32) {
        let quality = ShadowQuality::ALL.get(value.round() as usize);
        Self::change(|settings| settings.quality = quality.copied().unwrap_or_default());
    }

    pub fn set_distance(kilometers: f32) {
        Self::change(|settings| settings.distance = f64::from(kilometers) * 1024.0);
    }

    pub fn set_asteroids(shown: bool) {
        Self::change(|settings| settings.short = shown);
    }

    fn change(change: impl FnOnce(&mut ShadowSettings)) {
        let mut settings = SUN_SHADOWS_SETTINGS.get();
        change(&mut settings);
        SUN_SHADOWS_SETTINGS.set(settings);
        RenderHost::pipeline().borrow_mut().set_shadows(settings);
    }

    pub fn throw(camera: &Rc<dyn IRenderCamera>) {
        let solars = NearObjects::solars(camera);
        let planets = Self::planets(&solars, camera);
        let fields = AsteroidFields::throwing_shadows(camera.position());
        // There is one kind of short shadows at a time, that of the first field.
        let short = fields.first().map(|field| field.shadows.get());
        if !RenderHost::pipeline()
            .borrow_mut()
            .begin_shadows(&planets, short)
        {
            return;
        }
        for field in &fields {
            field.throw_shadows(camera);
        }
        for object in &solars {
            Self::throw_object(object, camera);
        }
        for object in NearObjects::ships() {
            Self::throw_object(&object, camera);
        }
        RenderHost::pipeline().borrow_mut().end_shadows();
    }

    /** Where the planets are, the nearest first, and how large. Their shadow is worked out, and not drawn. */
    fn planets(
        solars: &[Rc<dyn ClientGameObject>],
        camera: &Rc<dyn IRenderCamera>,
    ) -> Vec<(Vec3, f32)> {
        let to_camera = camera.inverse_transform();
        let mut planets: Vec<(Vec3, f32)> = solars
            .iter()
            .filter(|object| matches!(Self::type_of(object), ObjectType::Planet | ObjectType::Moon))
            .map(|object| {
                let radius = object.get_radius(&mut Vec3::default());
                (to_camera.transform_point3(object.get_position()), radius)
            })
            .collect();
        planets.sort_by(|(one, radius), (other, other_radius)| {
            (one.length() - radius).total_cmp(&(other.length() - other_radius))
        });
        planets
    }

    fn throw_object(object: &Rc<dyn ClientGameObject>, camera: &Rc<dyn IRenderCamera>) {
        /** The sphere of the game is quick to find, but leaves out up to half of what is drawn. */
        const LEFT_OUT: f32 = 2.5;
        let mut middle = Vec3::default();
        let radius = object.get_radius(&mut middle) * LEFT_OUT;
        let place = camera.inverse_transform().transform_point3(middle);
        let is_near = RenderHost::pipeline()
            .borrow_mut()
            .shadow_reach(place, radius)
            .is_some();
        if is_near && Self::is_solid(object) {
            RenderHost::renderer().throw_shadow(&**camera, object.get_instance().as_ref());
        }
    }

    fn type_of(object: &Rc<dyn ClientGameObject>) -> ObjectType {
        let mut r#type = ObjectType::None;
        object.query_object_type(&mut r#type);
        r#type
    }

    fn is_solid(object: &Rc<dyn ClientGameObject>) -> bool {
        let r#type = Self::type_of(object);
        !r#type.is_planetary()
            && !matches!(
                r#type,
                ObjectType::BlackHole | ObjectType::JumpHole | ObjectType::Waypoint
            )
            && NearObjects::is_shown(object)
    }
}
