use texturecraft_geom::Mesh;
use texturecraft_geom::glam::Mat4;

use crate::buffer_init::BufferInit;
use crate::prop_pipeline::PropPipeline;
use crate::prop_vertex::PropVertex;

/// An object beside the mesh in the 3D view
pub(crate) struct Prop {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    placement: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    shown: bool,
}

impl Prop {
    pub(crate) fn new(device: &wgpu::Device, pipeline: &PropPipeline, mesh: &Mesh, image: &wgpu::TextureView) -> Prop {
        let vertices: Vec<PropVertex> = mesh
            .positions
            .iter()
            .zip(&mesh.normals)
            .zip(&mesh.uvs)
            .map(|((position, normal), uv)| PropVertex { position: position.to_array(), normal: normal.to_array(), uv: uv.to_array() })
            .collect();
        let buffer = |label, contents: &[u8], usage| device.buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
        let placement =
            buffer("tc_prop_placement", bytemuck::bytes_of(&Mat4::IDENTITY.to_cols_array()), wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);

        Prop {
            vertices: buffer("tc_prop_vertices", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
            indices: buffer("tc_prop_indices", bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX),
            index_count: mesh.indices.len() as u32,
            bind_group: pipeline.bind_group(device, &placement, image),
            placement,
            shown: false,
        }
    }

    /// Put the object somewhere in the space of the mesh, or hide it
    pub(crate) fn place(&mut self, queue: &wgpu::Queue, placement: Option<Mat4>) {
        self.shown = placement.is_some();
        if let Some(placement) = placement {
            queue.write_buffer(&self.placement, 0, bytemuck::bytes_of(&placement.to_cols_array()));
        }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.shown && self.index_count > 0 {
            pass.set_bind_group(1, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);
        }
    }
}
