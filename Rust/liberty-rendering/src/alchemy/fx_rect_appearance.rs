use std::cell::OnceCell;
use std::rc::Rc;

use liberty_graphics::{ParticleSprites, SpriteCurves, SpriteShape};
use liberty_platform::PrimitiveType;

use super::{
    FxAppearance, FxBatchQueue, FxCardDraws, FxCardParticles, FxGlowSum, FxMath, FxNode,
    FxNodeProperties, FxParticleKind, FxParticleMotion, FxPooledAppearance,
    FxRectAppearanceProperties, FxSphere, FxTextureInfo, RectParticle,
};
use glam::{Mat4, Vec2, Vec3};

const BLUR_TIME: f32 = 0.03333;

pub(crate) struct FxRectAppearance {
    pub pooled: FxPooledAppearance<RectParticle>,
    texture: OnceCell<FxTextureInfo>,
}

impl FxRectAppearance {
    pub const FADE_START: f32 = 0.866_025_4;

    pub const FADE_END: f32 = 0.984_807_7;

    pub const FADE_SCALE: f32 = 8.418_759;

    pub fn new() -> FxRectAppearance {
        FxRectAppearance {
            pooled: FxPooledAppearance::new(),
            texture: OnceCell::new(),
        }
    }

    pub fn create_properties() -> Rc<dyn FxNodeProperties> {
        Rc::new(FxRectAppearanceProperties::new())
    }

    fn rect_properties(node: &FxNode) -> &FxRectAppearanceProperties {
        node.properties_as::<FxRectAppearanceProperties>()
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
        self.pooled.new_particle(
            node,
            &renderer,
            motion,
            particle_age,
            particle_life_span,
            false,
        );
    }

    pub fn destroy(&self, node: &FxNode, appearance: &FxAppearance) {
        self.pooled.destroy(node, appearance);
        if let Some(texture) = self.texture.get() {
            texture.release();
        }
    }

    fn particle_size(node: &FxNode, age_fraction: f32) -> f32 {
        let properties = Self::rect_properties(node);
        let length = properties.length.sample(node.parameter.get(), age_fraction);
        let width = properties.width.sample(node.parameter.get(), age_fraction);
        if length > width { length } else { width }
    }

    pub fn get_bounding_sphere(&self, node: &FxNode) -> Option<FxSphere> {
        let renderer = node.renderer();
        let properties = Self::rect_properties(node);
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
                let age_fraction = particle.inverse_life_span * particle.age;
                let size = Self::particle_size(node, age_fraction);
                size * (properties.scale.sample(parameter, age_fraction) * lod)
            },
            true,
        )
    }

    pub fn update(&self, node: &FxNode, appearance: &FxAppearance, seconds: f32) {
        appearance.start_update(node, seconds, self.pooled.has_particles());
        let properties = Self::rect_properties(node);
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
            appearance.draw_batched(node, FxBatchQueue::Rect);
        }
    }

    fn draw_on_card(&self, node: &FxNode, card: &FxCardParticles) {
        let renderer = node.renderer();
        let properties = Self::rect_properties(node);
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
                size: properties.scale.card_place(pipeline),
                second: properties.length.card_place(pipeline),
                third: properties.width.card_place(pipeline),
            }
        };
        let sprites = card.make_sprites(
            &renderer,
            &ParticleSprites {
                shape: SpriteShape::Streak {
                    motion_blur: properties.motion_blur.get(),
                    centered: properties.center_on_position.get(),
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
        let properties = Self::rect_properties(node);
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

    /** How wide and long a sprite is by the age of its particle. It is seen from the side as often as from an end. */
    fn extent(node: &FxNode) -> impl Fn(f32) -> Vec2 {
        let properties = Self::rect_properties(node);
        let parameter = node.parameter.get();
        let level = properties.lod_curve.sample(parameter, node.intensity.get());
        move |age| {
            let scale = properties.scale.sample(parameter, age) * level;
            let length = properties.length.sample(parameter, age) * scale;
            Vec2::new(
                properties.width.sample(parameter, age) * scale,
                length * 0.5,
            )
        }
    }

    pub fn begin_batch(&self, node: &FxNode, vertex_count: i32, index_count: i32) -> bool {
        node.renderer().rect_batch.borrow_mut().begin(
            PrimitiveType::TriangleList,
            vertex_count,
            index_count,
        )
    }

    pub fn submit_batch(&self, node: &FxNode) {
        let renderer = node.renderer();
        if renderer.rect_batch.borrow_mut().end() != 0 {
            FxAppearance::set_batch_state(
                node,
                Self::rect_properties(node).blend.get(),
                &self.texture(node).frame(),
                &(renderer.camera().inverse_transform() * node.world.get()),
            );
            renderer.rect_batch.borrow().draw();
        }
    }

    pub fn append_to_batch(&self, node: &FxNode) {
        let renderer = node.renderer();
        let properties = Self::rect_properties(node);
        let mut batch = renderer.rect_batch.borrow_mut();
        let texture = self.texture(node);
        let per_particle_frame =
            texture.frame_count() != 1 && !properties.use_common_texture_frame.get();
        let motion_blur = properties.motion_blur.get();
        let centered = properties.center_on_position.get();
        let angle_fade = properties.viewing_angle_fade.get();

        let world_to_appearance = node.world.get().inverse();
        let mut shown_frame = -1;
        let mut frame = texture.frame();
        FxAppearance::flip_frame(&mut frame, properties);
        let camera = world_to_appearance.transform_point3(renderer.camera().position());
        let parameter = node.parameter.get();
        let lod = properties.lod_curve.sample(parameter, node.intensity.get());
        let pool = RectParticle::pool(&renderer).borrow();
        let mut next = self.pooled.particles.head();
        while let Some(slot) = next {
            let particle = pool.particle(slot);
            next = particle.next;
            let age_fraction = particle.inverse_life_span * particle.age;
            let mut alpha = properties.alpha.sample(parameter, age_fraction);
            let scale = properties.scale.sample(parameter, age_fraction) * lod;
            let length = properties.length.sample(parameter, age_fraction) * scale;
            let half_width = properties.width.sample(parameter, age_fraction) * scale * 0.5;
            if length <= 0.000001 || half_width <= 0.000001 || alpha <= 0.0001 {
                continue;
            }
            let position = particle.motion.position;
            let mut direction = particle.motion.velocity;
            let speed = direction.length();
            direction = if speed <= 0.000001 {
                Vec3::Y
            } else {
                direction / speed
            };
            let mut to_eye = position - camera;
            if angle_fade {
                let eye_distance = to_eye.length();
                to_eye = if eye_distance <= 0.000001 {
                    Vec3::Y
                } else {
                    to_eye / eye_distance
                };
                let alignment = to_eye.dot(direction).abs();
                if alignment > Self::FADE_END {
                    continue;
                }
                if alignment > Self::FADE_START {
                    let fade = (Self::FADE_END - alignment) * Self::FADE_SCALE;
                    alpha *= fade;
                    alpha *= fade;
                }
                if alpha <= 0.0001 {
                    continue;
                }
            }
            let color =
                FxMath::alpha_bits(alpha) | properties.color.sample_packed(parameter, age_fraction);
            if per_particle_frame {
                let frame_number = FxMath::frame_number(
                    texture.frame_count(),
                    properties
                        .particle_texture_frame
                        .sample(parameter, age_fraction),
                );
                if frame_number != shown_frame {
                    shown_frame = frame_number;
                    texture.get_frame(shown_frame as u32, &mut frame);
                    FxAppearance::flip_frame(&mut frame, properties);
                }
            }
            let reach = if motion_blur {
                speed * BLUR_TIME + length
            } else {
                length
            };
            let (start, tip) = if centered {
                let offset = direction * (reach * 0.5);
                (position - offset, offset + position)
            } else {
                (position, direction * reach + position)
            };

            let mut side = direction.cross(to_eye);
            let side_length = side.length();
            if side_length <= 0.000001 {
                continue;
            }
            side *= half_width / side_length;

            let corner3 = batch.add_vertex(tip - side, color, Vec2::new(frame.u1, frame.v0));
            let corner2 = batch.add_vertex(tip + side, color, Vec2::new(frame.u0, frame.v0));
            let corner1 = batch.add_vertex(start - side, color, Vec2::new(frame.u1, frame.v1));
            let corner0 = batch.add_vertex(start + side, color, Vec2::new(frame.u0, frame.v1));
            batch.add_quad(corner0, corner1, corner2, corner3);
        }
    }
}
