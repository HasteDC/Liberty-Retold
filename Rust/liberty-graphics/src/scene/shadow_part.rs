use liberty_platform::PrimitiveType;

use crate::{PipelineIndexBuffer, PipelineTexture, PipelineVertexBuffer};

/** The triangles of something that throws a shadow. */
pub struct ShadowPart<'a> {
    pub primitives: PrimitiveType,
    pub vertices: &'a PipelineVertexBuffer,
    pub indices: &'a PipelineIndexBuffer,
    pub base_vertex: u32,
    pub first: u32,
    pub count: u32,
    /** A texture that is not solid everywhere. */
    pub holes: Option<&'a PipelineTexture>,
}
