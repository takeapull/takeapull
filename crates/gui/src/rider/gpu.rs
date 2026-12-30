//! Buffers, textures and pipelines, without knowing what is drawn with them.
use super::looks::Table;
use wgpu::{util::DeviceExt, *};

pub const COLOR: TextureFormat = TextureFormat::Rgba8Unorm;
pub const DEPTH: TextureFormat = TextureFormat::Depth24Plus;
pub const SAMPLES: u32 = 4;

pub fn buffer<T: bytemuck::Pod>(
    device: &Device,
    label: &str,
    usage: BufferUsages,
    contents: &[T],
) -> Buffer {
    device.create_buffer_init(&util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(contents),
        usage,
    })
}

pub fn uniform(device: &Device, label: &str, size: usize) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn extent([width, height]: [u32; 2]) -> Extent3d {
    Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// A texture to be drawn into.
pub fn texture(
    device: &Device,
    label: &str,
    size: [u32; 2],
    format: TextureFormat,
    sample_count: u32,
    usage: TextureUsages,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        format,
        sample_count,
        size: extent(size),
        dimension: TextureDimension::D2,
        mip_level_count: 1,
        usage: usage | TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// The table of poses.
pub fn table(device: &Device, queue: &Queue, table: &Table) -> TextureView {
    let (size, points) = table.texture();
    let texture = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("looks"),
            size: extent(size),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Float,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&points),
    );
    texture.create_view(&Default::default())
}

pub fn shader(device: &Device, label: &str, source: &str) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(source.into()),
    })
}

/// An attachment that is empty when a pass begins.
pub fn cleared(view: &TextureView) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(Color::TRANSPARENT),
            store: StoreOp::Store,
        },
    }
}

pub struct Pass {
    pub pipeline: RenderPipeline,
    pub group: BindGroup,
}

impl Pass {
    /// Draws the triangles of a model, or without a fragment shader only their depth for the light.
    pub fn new(
        device: &Device,
        (module, vertex, fragment): (&ShaderModule, &str, Option<&str>),
        vertices: VertexBufferLayout<'_>,
        entries: &[BindGroupEntry<'_>],
    ) -> Self {
        let targets = [Some(COLOR.into())];
        let light = fragment.is_none();
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(vertex),
            layout: None,
            vertex: VertexState {
                module,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: &[Some(vertices)],
            },
            fragment: fragment.map(|name| FragmentState {
                module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            primitive: PrimitiveState {
                cull_mode: Some(Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Less),
                stencil: Default::default(),
                bias: DepthBiasState {
                    constant: if light { 2 } else { 0 },
                    slope_scale: if light { 1.75 } else { 0. },
                    clamp: 0.,
                },
            }),
            multisample: MultisampleState {
                count: if light { 1 } else { SAMPLES },
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(vertex),
            layout: &pipeline.get_bind_group_layout(0),
            entries,
        });
        Self { pipeline, group }
    }
}

/// A pipeline that goes over the whole picture: `whole` for the vertices, `compose` for the pixels.
pub fn whole(device: &Device, label: &str, source: &str) -> RenderPipeline {
    let module = shader(device, label, source);
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: None,
        vertex: VertexState {
            module: &module,
            entry_point: Some("whole"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(FragmentState {
            module: &module,
            entry_point: Some("compose"),
            compilation_options: Default::default(),
            targets: &[Some(COLOR.into())],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}
