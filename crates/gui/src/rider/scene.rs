//! Draws a rider with bike and trainer into a texture with a transparent background.
//!
//! Three passes: the depth of everything as the key light sees it, the surfaces with four samples a pixel, and the
//! contours, which are found in those samples. `gpu.rs` has what the graphics card needs for them.
use super::{
    gpu::{self, COLOR, DEPTH, SAMPLES, buffer, texture},
    looks::Shares,
    model::{MAX_SLOTS, Mesh, Rig, Vertex},
    style,
    view::{self, View},
};
use wgpu::*;

/// Pixels of the shadow map to each side.
const SHADOW: u32 = 1024;

/// `Frame` in `surface.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Frame {
    camera: [[f32; 4]; 4],
    sun: [[f32; 4]; 4],
    /// Towards the camera, then metres of a pixel.
    eye: [f32; 4],
    light: [f32; 4],
    looks: Shares,
    skin: [[[f32; 4]; 4]; MAX_SLOTS],
}

/// Its size. Slint asks for a device with the limits of WebGL 2, which bind at most 16 kB.
const FRAME: BufferSize = BufferSize::new(size_of::<Frame>() as u64).unwrap();
const _: () = assert!(FRAME.get() <= 16_384);

/// The picture of the rider and what is needed to draw it.
pub struct Picture {
    pub color: Texture,
    /// Buffers that go to the graphics card and come back: a new one for every frame would cost more than what is in it.
    belt: util::StagingBelt,
    resolve: TextureView,
    samples: TextureView,
    depth: TextureView,
    contours: BindGroup,
}

pub struct Scene {
    vertices: Buffer,
    indices: Buffer,
    index_count: u32,
    frame: Buffer,
    numbers: Buffer,
    shadow_map: TextureView,
    shadow: gpu::Pass,
    surfaces: gpu::Pass,
    contours: RenderPipeline,
}

impl Scene {
    pub fn new(device: &Device, queue: &Queue, mesh: &Mesh) -> Self {
        let vertex = VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4,3=>Unorm8x4,4=>Uint16x4,5=>Float32x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4,9=>Uint16x2],
        };
        let frame = gpu::uniform(device, "frame", size_of::<Frame>());
        let numbers = gpu::uniform(device, "style", size_of::<style::Uniform>());
        let shadow_map = texture(
            device,
            "shadow map",
            [SHADOW, SHADOW],
            DEPTH,
            1,
            TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let table = gpu::table(device, queue, &mesh.table);
        let shader = gpu::shader(device, "surfaces", include_str!("shaders/surface.wgsl"));
        let entry = |binding, resource| BindGroupEntry { binding, resource };
        let shadow = gpu::Pass::new(
            device,
            (&shader, "shadow", None),
            vertex.clone(),
            &[
                entry(0, frame.as_entire_binding()),
                entry(3, BindingResource::TextureView(&table)),
            ],
        );
        let surfaces = gpu::Pass::new(
            device,
            (&shader, "place", Some("draw")),
            vertex,
            &[
                entry(0, frame.as_entire_binding()),
                entry(1, BindingResource::TextureView(&shadow_map)),
                entry(2, BindingResource::Sampler(&sampler)),
                entry(3, BindingResource::TextureView(&table)),
            ],
        );
        Self {
            vertices: buffer(device, "vertices", BufferUsages::VERTEX, &mesh.vertices),
            indices: buffer(device, "triangles", BufferUsages::INDEX, &mesh.indices),
            index_count: mesh.indices.len() as u32,
            contours: gpu::whole(device, "contours", include_str!("shaders/contour.wgsl")),
            frame,
            numbers,
            shadow_map,
            shadow,
            surfaces,
        }
    }

    pub fn picture(&self, device: &Device, queue: &Queue, view: View) -> Picture {
        let size = view.frame().size;
        let numbers = style::Uniform::new(view.scale, View::depth());
        queue.write_buffer(&self.numbers, 0, bytemuck::bytes_of(&numbers));
        let color = texture(
            device,
            "rider",
            size,
            COLOR,
            1,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        );
        let attachment = |name, format| {
            let usage = TextureUsages::TEXTURE_BINDING;
            texture(device, name, size, format, SAMPLES, usage).create_view(&Default::default())
        };
        let (samples, depth) = (attachment("samples", COLOR), attachment("depth", DEPTH));
        let entry = |binding, resource| BindGroupEntry { binding, resource };
        let contours = device.create_bind_group(&BindGroupDescriptor {
            label: Some("contours"),
            layout: &self.contours.get_bind_group_layout(0),
            entries: &[
                entry(0, self.numbers.as_entire_binding()),
                entry(1, BindingResource::TextureView(&samples)),
                entry(2, BindingResource::TextureView(&depth)),
            ],
        });
        Picture {
            belt: util::StagingBelt::new(device.clone(), FRAME.get()),
            resolve: color.create_view(&Default::default()),
            color,
            samples,
            depth,
            contours,
        }
    }

    pub fn draw(&self, device: &Device, queue: &Queue, rig: &Rig, view: View, out: &mut Picture) {
        let palette = rig.palette();
        let frame = Frame {
            camera: view.camera().to_cols_array_2d(),
            sun: view::sun().to_cols_array_2d(),
            eye: view.eye().extend(1. / view.scale).to_array(),
            light: view::light().extend(0.).to_array(),
            looks: rig.looks(),
            skin: std::array::from_fn(|i| palette[i].to_cols_array_2d()),
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        out.belt
            .write_buffer(&mut encoder, &self.frame, 0, FRAME)
            .copy_from_slice(bytemuck::bytes_of(&frame));
        out.belt.finish();
        let samples = [Some(gpu::cleared(&out.samples))];
        for (stage, depth, colors) in [
            (&self.shadow, &self.shadow_map, &[][..]),
            (&self.surfaces, &out.depth, &samples[..]),
        ] {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: colors,
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&stage.pipeline);
            pass.set_bind_group(0, &stage.group, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..self.index_count, 0, 0..1);
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("contours"),
            color_attachments: &[Some(gpu::cleared(&out.resolve))],
            ..Default::default()
        });
        pass.set_pipeline(&self.contours);
        pass.set_bind_group(0, &out.contours, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        queue.submit([encoder.finish()]);
        out.belt.recall();
    }
}
