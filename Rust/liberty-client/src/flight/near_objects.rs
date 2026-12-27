use crate::flight::ClientGameObject;
use crate::flight::GameCameraBase;
use crate::flight::LargeObjects;
use crate::flight::ObjectDatabase;
use crate::flight::ObjectKind;
use crate::flight::Space;
use crate::flight::client_game_object::ClientObjectCast;
use liberty_engine::cameras::IRenderCamera;
use liberty_game::common::GeometrySphere;
use liberty_game::common::ObjectTypeSet;
use liberty_game::common::ReadOnlySpaceObject;
use liberty_game::common::SpatialPartitionQueryResult;
use std::rc::Rc;

/** What is around the player, whether they look at it or not. */
pub struct NearObjects;

impl NearObjects {
    /** The stations and planets that are near or large. */
    pub fn solars(camera: &Rc<dyn IRenderCamera>) -> Vec<Rc<dyn ClientGameObject>> {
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

    pub fn ships() -> impl Iterator<Item = Rc<dyn ClientGameObject>> {
        std::iter::successors(ObjectDatabase::first(ObjectKind::Ship), |object| {
            object.client_game_object_base().next.borrow().clone()
        })
    }

    /** Whether an object is seen when the player looks at it. The ship around them is not, and neither is a cloaked one. */
    pub fn is_shown(object: &Rc<dyn ClientGameObject>) -> bool {
        let is_cloaked = ReadOnlySpaceObject::get_common_object(&**object)
            .and_then(|common| common.as_equipped_object())
            .is_some_and(|equipped| equipped.equipped_object_base().cloak_percentage.get() > 0.0);
        !is_cloaked
            && !object.is_vanished()
            && !(Space::is_inside() && Space::is_player_ship(object.get_id()))
    }
}
