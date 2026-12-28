use liberty_graphics::{BlendFactor, PipelineTexture, RenderPipelineRef, Softness, SpriteRange};

use super::FxBlendPair;
use crate::PipelineExtensions;
use glam::Affine3;

/** Sprites with the same texture and blending. */
struct Group {
    blend: FxBlendPair,
    texture: PipelineTexture,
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
}

impl FxCardDraws {
    /** How many groups are looked through for one that sprites can join. */
    const LOOKED_THROUGH: usize = 64;
    /** Over which share of its size a sprite fades out inside a hull that it goes into. */
    const SOFTNESS: f32 = 0.15;

    /** Whether what is behind sprites with this blending only gets brighter by them. */
    pub fn only_adds(blend: FxBlendPair) -> bool {
        blend.destination == BlendFactor::One
            && matches!(
                blend.source,
                BlendFactor::One | BlendFactor::SourceAlpha | BlendFactor::SourceColor
            )
    }

    pub fn add(&mut self, blend: FxBlendPair, texture: PipelineTexture, sprites: SpriteRange) {
        let adds = Self::only_adds(blend);
        for group in self.groups.iter_mut().rev().take(Self::LOOKED_THROUGH) {
            if group.blend == blend && group.texture == texture {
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
        let mut pipeline = pipeline.borrow_mut();
        pipeline.set_model_view_transform(&Affine3::IDENTITY);
        for group in self.groups.drain(..) {
            pipeline.states().source_blend = group.blend.source;
            pipeline.states().destination_blend = group.blend.destination;
            pipeline.set_texture(0, &group.texture);
            pipeline.states().softness = Softness::SpriteShare(Self::SOFTNESS);
            pipeline.draw_sprites(&group.sprites);
        }
        pipeline.states().softness = Softness::Hard;
    }
}
