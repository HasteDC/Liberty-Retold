use std::cell::OnceCell;
use std::rc::Rc;

use liberty_graphics::{ParticleSprites, SpriteCurves, SpriteShape};
use liberty_platform::PrimitiveType;

use super::{
    FxAppearance, FxBatchQueue, FxCardDraws, FxCardParticles, FxGlowSum, FxMath, FxNode,
    FxNodeProperties, FxParticleKind, FxParticleMotion, FxPerpAppearanceProperties,
    FxPooledAppearance, FxRectAppearance, FxSphere, FxTextureInfo, PerpParticle,
};
use glam::{Mat4, Vec2, Vec3};

pub(crate) struct FxPerpAppearance {
    pub pooled: FxPooledAppearance<PerpParticle>,
    texture: OnceCell<FxTextureInfo>,
}

impl FxPerpAppearance {
    pub fn new() -> FxPerpAppearance {
        FxPerpAppearance {
            pooled: FxPooledAppearance::new(),
            texture: OnceCell::new(),
        }
    }

    pub fn create_properties() -> Rc<dyn FxNodeProperties> {
        Rc::new(FxPerpAppearanceProperties::new())
    }

    fn perp_properties(node: &FxNode) -> &FxPerpAppearanceProperties {
        node.properties_as::<FxPerpAppearanceProperties>()
    }

    fn texture(&self, node: &FxNode) -> &FxTextureInfo {
        self.texture
            .get_or_init(|| FxTextureInfo::new(node.renderer().textures.clone()))
    }

    pub fn vertex_count(&self) -> i32 {
        4i32.wrapping_mul(self.pooled.particle_count())
    }

    pub fn index_count(&self) -> i32 {
        6i32.wrapping_mul(self.pooled.particle_count())
    }

    pub fn emit_particle(
        &self,
        node: &FxNode,
        motion: &FxParticleMotion,
        particle_age: f32,
        particle_life_span: f32,
    ) {
        let renderer = node.renderer();
        if let Some(particle) = self.pooled.new_particle(
            node,
            &renderer,
            motion,
            particle_age,
            particle_life_span,
            false,
        ) {
            PerpParticle::pool(&renderer)
                .borrow_mut()
                .particle_mut(particle)
                .data
                .up_direction = PerpParticle::first_up_direction(motion);
        }
    }

    pub fn destroy(&self, node: &FxNode, appearance: &FxAppearance) {
        self.pooled.destroy(node, appearance);
        if let Some(texture) = self.texture.get() {
            texture.release();
        }
    }

    pub fn get_bounding_sphere(&self, node: &FxNode) -> Option<FxSphere> {
        let renderer = node.renderer();
        let properties = Self::perp_properties(node);
        let parameter = node.parameter.get();
        let lod = if self.pooled.has_particles() {
            properties.lod_curve.sample(parameter, node.intensity.get())
        } else {
            0.0
        };
        self.pooled.bound_particles(
            node,
            &renderer,
            |particle| {
                properties
                    .size
                    .sample(parameter, particle.inverse_life_span * particle.age)
                    * lod
            },
            true,
        )
    }

    pub fn update(&self, node: &FxNode, appearance: &FxAppearance, seconds: f32) {
        appearance.start_update(node, seconds, self.pooled.has_particles());
        let properties = Self::perp_properties(node);
        self.texture(node).update_frame(
            properties.texture_crc.get(),
            properties.use_common_texture_frame.get(),
            &properties.common_texture_frame,
            node.parameter.get(),
            node.age.get(),
            seconds,
        );
        self.pooled.move_particles(node, appearance, seconds);
    }

    pub fn draw(&self, node: &FxNode, appearance: &FxAppearance) {
        if !self.pooled.has_particles() {
            return;
        }
        if let Some(card) = self.pooled.on_card() {
            self.draw_on_card(node, card);
        } else {
            appearance.draw_batched(node, FxBatchQueue::Perp);
        }
    }

    fn draw_on_card(&self, node: &FxNode, card: &FxCardParticles) {
        let renderer = node.renderer();
        let properties = Self::perp_properties(node);
        let parameter = node.parameter.get();
        let level = properties.lod_curve.sample(parameter, node.intensity.get());
        if level == 0.0 {
            return;
        }
        let texture = self.texture(node);
        let view_world = renderer.camera().inverse_transform() * node.world.get();
        let curves = {
            let pipeline = &mut *renderer.pipeline.borrow_mut();
            SpriteCurves {
                color: properties.color.card_place(pipeline),
                alpha: properties.alpha.card_place(pipeline),
                frame: properties.particle_texture_frame.card_place(pipeline),
                size: properties.size.card_place(pipeline),
                ..Default::default()
            }
        };
        let sprites = card.make_sprites(
            &renderer,
            &ParticleSprites {
                shape: SpriteShape::Flat {
                    angle_fade: properties.viewing_angle_fade.get(),
                },
                curves,
                parameter,
                level,
                to_view: Mat4::from(view_world),
                camera: node
                    .world
                    .get()
                    .inverse()
                    .transform_point3(renderer.camera().position()),
                frames: &texture.sprite_frames(properties),
            },
        );
        if let Some(sprites) = sprites {
            let cost = self
                .pooled
                .cost(node, card, properties, texture, Self::extent(node));
            renderer.card_draws.borrow_mut().add(
                properties.blend.get(),
                texture.frame().texture(),
                sprites,
                cost,
            );
        }
    }

    /** Adds the light of the sprites. */
    pub fn add_glow(&self, node: &FxNode, sum: &mut FxGlowSum) {
        let properties = Self::perp_properties(node);
        if !self.pooled.has_particles() || !FxCardDraws::only_adds(properties.blend.get()) {
            return;
        }
        self.pooled.add_glow(
            node,
            properties,
            self.texture(node),
            Self::extent(node),
            sum,
        );
    }

    /** How wide and high a sprite is by the age of its particle. It is seen from the front as often as from an edge. */
    fn extent(node: &FxNode) -> impl Fn(f32) -> Vec2 {
        let properties = Self::perp_properties(node);
        let parameter = node.parameter.get();
        let level = properties.lod_curve.sample(parameter, node.intensity.get());
        move |age| {
            let size = properties.size.sample(parameter, age) * level;
            Vec2::new(size, size * 0.5)
        }
    }

    pub fn begin_batch(&self, node: &FxNode, vertex_count: i32, index_count: i32) -> bool {
        node.renderer().perp_batch.borrow_mut().begin(
            PrimitiveType::TriangleList,
            vertex_count,
            index_count,
        )
    }

    pub fn submit_batch(&self, node: &FxNode) {
        let renderer = node.renderer();
        if renderer.perp_batch.borrow_mut().end() != 0 {
            FxAppearance::set_batch_state(
                node,
                Self::perp_properties(node).blend.get(),
                &self.texture(node).frame(),
                &(renderer.camera().inverse_transform() * node.world.get()),
            );
            renderer.perp_batch.borrow().draw();
        }
    }

    pub fn append_to_batch(&self, node: &FxNode) {
        let renderer = node.renderer();
        let properties = Self::perp_properties(node);
        let mut batch = renderer.perp_batch.borrow_mut();
        let texture = self.texture(node);
        let per_particle_frame =
            texture.frame_count() != 1 && !properties.use_common_texture_frame.get();
        let angle_fade = properties.viewing_angle_fade.get();

        let world_to_appearance = node.world.get().inverse();
        let mut frame = texture.frame();
        let mut shown_frame = -1;
        FxAppearance::flip_frame(&mut frame, properties);
        let camera = renderer.camera().position();
        let parameter = node.parameter.get();
        let lod = properties.lod_curve.sample(parameter, node.intensity.get());
        let mut pool = PerpParticle::pool(&renderer).borrow_mut();
        let mut next = self.pooled.particles.head();
        while let Some(slot) = next {
            let particle = pool.particle_mut(slot);
            next = particle.next;
            let age_fraction = particle.inverse_life_span * particle.age;
            let mut alpha = properties.alpha.sample(parameter, age_fraction);
            let half_size = properties.size.sample(parameter, age_fraction) * lod * 0.5;
            if half_size <= 0.000001 || alpha <= 0.000001 {
                continue;
            }
            let mut direction = particle.motion.velocity;
            let previous_up = particle.data.up_direction;
            let speed = direction.length();
            if speed <= 0.000001 {
                direction = Vec3::Y;
                if Vec3::Y.abs_diff_eq(previous_up, 0.0001) {
                    direction = Vec3::X;
                }
            } else {
                direction /= speed;
            }
            let position = particle.motion.position;
            if angle_fade {
                let mut to_camera = world_to_appearance.transform_point3(camera) - position;
                let distance = to_camera.length();
                to_camera = if distance <= 0.000001 {
                    Vec3::Y
                } else {
                    to_camera / distance
                };

                let edge_on = 1.0 - direction.dot(to_camera).abs();
                if edge_on > FxRectAppearance::FADE_END {
                    continue;
                }
                if edge_on > FxRectAppearance::FADE_START {
                    let fade =
                        (FxRectAppearance::FADE_END - edge_on) * FxRectAppearance::FADE_SCALE;
                    alpha *= fade;
                    alpha *= fade;
                }
                if alpha <= 0.000001 {
                    continue;
                }
            }
            let color =
                properties.color.sample_packed(parameter, age_fraction) | FxMath::alpha_bits(alpha);
            if per_particle_frame {
                let frame_number = FxMath::frame_number(
                    texture.frame_count(),
                    properties
                        .particle_texture_frame
                        .sample(parameter, age_fraction),
                );
                if frame_number != shown_frame {
                    shown_frame = frame_number;
                    texture.get_frame(frame_number as u32, &mut frame);
                    FxAppearance::flip_frame(&mut frame, properties);
                }
            }
            let mut across = previous_up.cross(direction).normalize();
            let mut new_up = direction.cross(across);
            particle.data.up_direction = new_up;
            across *= half_size;
            new_up *= half_size;
            let sum = new_up + across;
            let difference = new_up - across;

            let corner3 =
                batch.add_vertex(position + difference, color, Vec2::new(frame.u1, frame.v0));
            let corner2 = batch.add_vertex(position - sum, color, Vec2::new(frame.u0, frame.v0));
            let corner1 = batch.add_vertex(position + sum, color, Vec2::new(frame.u1, frame.v1));
            let corner0 =
                batch.add_vertex(position - difference, color, Vec2::new(frame.u0, frame.v1));
            batch.add_quad(corner0, corner1, corner2, corner3);
        }
    }
}
