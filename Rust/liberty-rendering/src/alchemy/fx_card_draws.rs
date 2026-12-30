use liberty_graphics::{
    BlendFactor, PipelineTexture, RenderPipeline, RenderPipelineRef, Softness, SpriteRange,
};

use super::{FxBlendPair, FxShrinkPlan, FxShrinkWork, FxSpriteCost};
use crate::PipelineExtensions;
use glam::Affine3;

/** Sprites with the same texture and blending. */
struct Group {
    blend: FxBlendPair,
    texture: PipelineTexture,
    /** How many times the image is halved that they go into. */
    step: u32,
    sprites: Vec<SpriteRange>,
}

impl Group {
    fn only_adds(&self) -> bool {
        FxCardDraws::only_adds(self.blend)
    }
}

/** Sprites the graphics card has made, waiting to be drawn. Those with the same texture and blending are put
together, as long as the picture stays the same: what only adds light can be drawn in any order. */
#[derive(Default)]
pub(crate) struct FxCardDraws {
    groups: Vec<Group>,
    /** Whether so much is drawn that smaller images save more than they cost. */
    shrinks: bool,
    /** The pixels they save in this world, how often they are laid over it, and how many worlds were drawn before it. */
    saved: f32,
    laid: u32,
    world: u64,
}

impl FxCardDraws {
    /** How many groups are looked through for one that sprites can join. */
    const LOOKED_THROUGH: usize = 64;
    /** Over which share of its size a sprite fades out inside a hull that it goes into. */
    const SOFTNESS: f32 = 0.15;
    /** What the depth for smaller images and laying one of them over the world cost, compared with drawing the whole frame. */
    const PREPARING: f32 = 0.4;
    const LAYING: f32 = 0.4;

    /** Whether what is behind sprites with this blending only gets brighter by them. */
    pub fn only_adds(blend: FxBlendPair) -> bool {
        blend.destination == BlendFactor::One
            && matches!(
                blend.source,
                BlendFactor::One | BlendFactor::SourceAlpha | BlendFactor::SourceColor
            )
    }

    /** Whether sprites with this blending can go into an image of their own, and be laid over the world later. */
    pub fn can_shrink(blend: FxBlendPair) -> bool {
        Self::only_adds(blend)
            || blend.destination == BlendFactor::InverseSourceAlpha
                && matches!(blend.source, BlendFactor::One | BlendFactor::SourceAlpha)
    }

    /** Begins to draw effects into the world with this number, in a frame with so many pixels. */
    pub fn begin(&mut self, world: u64, pixels: f32) {
        if std::mem::replace(&mut self.world, world) == world {
            return;
        }
        // What is close to not worth it stays as it is.
        let least = if self.shrinks { 0.8 } else { 1.2 };
        let cost = Self::PREPARING + Self::LAYING * std::mem::take(&mut self.laid) as f32;
        self.shrinks = std::mem::take(&mut self.saved) > cost * least * pixels;
    }

    pub fn add(
        &mut self,
        blend: FxBlendPair,
        texture: PipelineTexture,
        sprites: SpriteRange,
        cost: FxSpriteCost,
    ) {
        self.saved += cost.pixels * (1.0 - 0.25f32.powi(cost.step as i32));
        let step = cost.step;
        let adds = Self::only_adds(blend);
        for group in self.groups.iter_mut().rev().take(Self::LOOKED_THROUGH) {
            if group.blend == blend && group.texture == texture && group.step == step {
                group.sprites.push(sprites);
                return;
            }
            if !adds || !group.only_adds() {
                break;
            }
        }
        self.groups.push(Group {
            blend,
            texture,
            step,
            sprites: vec![sprites],
        });
    }

    /** Whether something with this blending can be drawn before the sprites that wait. */
    pub fn can_wait(&self, blend: Option<FxBlendPair>) -> bool {
        self.groups.is_empty()
            || (blend.is_some_and(Self::only_adds) && self.groups.iter().all(Group::only_adds))
    }

    pub fn draw(&mut self, pipeline: &RenderPipelineRef) {
        if self.groups.is_empty() {
            return;
        }
        let pipeline = &mut *pipeline.borrow_mut();
        pipeline.set_model_view_transform(&Affine3::IDENTITY);
        let groups = std::mem::take(&mut self.groups);
        let kinds = groups.iter().map(|group| (group.step, group.only_adds()));
        let plan = FxShrinkPlan::new(kinds, self.laid);
        self.laid += plan.laid();
        if self.shrinks {
            for work in plan.works {
                match work {
                    FxShrinkWork::Draw { group, step } => {
                        Self::draw_group(pipeline, &groups[group], step)
                    }
                    FxShrinkWork::Lay { step } => pipeline.lay_effects(step),
                }
            }
            pipeline.draw_effects_into(0);
        } else {
            for group in &groups {
                Self::draw_group(pipeline, group, 0);
            }
        }
        pipeline.states().softness = Softness::Hard;
    }

    fn draw_group(pipeline: &mut RenderPipeline, group: &Group, step: u32) {
        pipeline.draw_effects_into(step);
        pipeline.states().source_blend = group.blend.source;
        pipeline.states().destination_blend = group.blend.destination;
        pipeline.set_texture(0, &group.texture);
        pipeline.states().softness = Softness::SpriteShare(Self::SOFTNESS);
        pipeline.draw_sprites(&group.sprites);
    }
}
