use crate::flight::ClientGameObject;
use crate::flight::GameCameraBase;
use crate::flight::LargeObjects;
use crate::flight::ObjectDatabase;
use crate::flight::ObjectKind;
use crate::flight::Space;
use crate::flight::client_game_object::ClientObjectCast;
use glam::Vec3;
use liberty_engine::cameras::IRenderCamera;
use liberty_game::common::GeometrySphere;
use liberty_game::common::ObjectType;
use liberty_game::common::ObjectTypeSet;
use liberty_game::common::ReadOnlySpaceObject;
use liberty_game::common::SpatialPartitionQueryResult;
use liberty_rendering::interop::RenderHost;
use std::rc::Rc;

/** Has the ships and stations around the player throw shadows in the light of the sun. They do so apart from the view of
the player, so that the shadow of something behind them does not vanish. */
pub struct SunShadows;

impl SunShadows {
    pub fn throw(camera: &Rc<dyn IRenderCamera>) {
        let solars = Self::solars(camera);
        let planets = Self::planets(&solars, camera);
        let ship = Space::get_player()
            .filter(|_| !Space::is_inside())
            .and_then(|ship| Self::sphere(&ship, camera));
        if !RenderHost::pipeline()
            .borrow_mut()
            .begin_shadows(ship, &planets)
        {
            return;
        }
        for object in &solars {
            Self::throw_object(object, camera);
        }
        let mut next = ObjectDatabase::first(ObjectKind::Ship);
        while let Some(object) = next {
            Self::throw_object(&object, camera);
            next = object.client_game_object_base().next.borrow().clone();
        }
        RenderHost::pipeline().borrow_mut().end_shadows();
    }

    /** The stations and planets that are near or large. */
    fn solars(camera: &Rc<dyn IRenderCamera>) -> Vec<Rc<dyn ClientGameObject>> {
        let mut solars = Vec::new();
        let large = LargeObjects::new();
        let mut next = large.first();
        while let Some(object) = next {
            solars.push(object);
            next = large.next();
        }
        if let Some(spatial) = ObjectDatabase::instance().get_spatial(ObjectTypeSet::solars()) {
            let near = SpatialPartitionQueryResult::new();
            let sphere = GeometrySphere::new_sphere_center_sphere_radius(
                camera.position(),
                GameCameraBase::OBJECT_RANGE,
            );
            spatial.query(sphere, &near);
            solars.extend(
                (0..near.count.get())
                    .filter_map(|index| near.get(index)?.as_client_game_object())
                    .filter(|object| !ObjectDatabase::is_large_object(Some(object))),
            );
        }
        solars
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

    /** What holds all that is drawn of an object: the middle, seen from the camera, and the radius. */
    fn sphere(
        object: &Rc<dyn ClientGameObject>,
        camera: &Rc<dyn IRenderCamera>,
    ) -> Option<(Vec3, f32)> {
        let instance = object.get_instance()?;
        let (radius, middle) = instance.get_bounding_sphere(true);
        let to_camera = camera.inverse_transform() * instance.transform();
        Some((to_camera.transform_point3(middle), radius))
    }

    fn type_of(object: &Rc<dyn ClientGameObject>) -> ObjectType {
        let mut r#type = ObjectType::None;
        object.query_object_type(&mut r#type);
        r#type
    }

    /** The ship around the player is not seen, and neither is a cloaked one. */
    fn is_solid(object: &Rc<dyn ClientGameObject>) -> bool {
        let r#type = Self::type_of(object);
        let is_cloaked = ReadOnlySpaceObject::get_common_object(&**object)
            .and_then(|common| common.as_equipped_object())
            .is_some_and(|equipped| equipped.equipped_object_base().cloak_percentage.get() > 0.0);
        !r#type.is_planetary()
            && !matches!(
                r#type,
                ObjectType::BlackHole | ObjectType::JumpHole | ObjectType::Waypoint
            )
            && !is_cloaked
            && !object.is_vanished()
            && !(Space::is_inside() && Space::is_player_ship(object.get_id()))
    }
}
