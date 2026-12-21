// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

//! The high dynamic range of the high quality: the globe renders into a texture that holds light
//! brighter than the screen shows, and that light spills over what's around it.

use glam::Vec2;
use slint::wgpu_31::wgpu;

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// How often the bloom is halved in size, the first time from the frame's.
/// The more, the wider the widest glow.
const LEVELS: u32 = 7;

/// A step of the bloom: a pipeline that draws from its bind group into a level.
struct Step {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    level: u32,
    /// Adds to what the level holds.
    adds: bool,
}

pub struct Bloom {
    size: (u32, u32),
    scene: wgpu::TextureView,
    levels: Vec<wgpu::TextureView>,
    steps: Vec<Step>,
    combine: (wgpu::RenderPipeline, wgpu::BindGroup),
}

/// The size of the texture for frames up to `largest`,
/// a multiple of the last level's pixels, so that a frame covers the same part of each level.
fn texture_size(largest: Vec2) -> (u32, u32) {
    let whole = |length: f32| (length as u32).max(1).next_multiple_of(1 << LEVELS);
    (whole(largest.x), whole(largest.y))
}

impl Bloom {
    /// For frames up to `largest`, combined into a target of `format`.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        globals: &wgpu::Buffer,
        largest: Vec2,
    ) -> Self {
        let size = texture_size(largest);
        let texture = |label, shift: u32, mip_level_count| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.0 >> shift,
                    height: size.1 >> shift,
                    depth_or_array_layers: 1,
                },
                mip_level_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let scene = texture("globe scene", 0, 1).create_view(&Default::default());
        let blurred = texture("globe bloom", 1, LEVELS);
        let levels: Vec<_> = (0..LEVELS)
            .map(|level| {
                blurred.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let texture_entry = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globe bloom"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(3, wgpu::ShaderStages::VERTEX_FRAGMENT),
            ],
        });
        let bind_group = |source: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("globe bloom"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&scene),
                    },
                ],
            })
        };
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("globe bloom"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::include_wgsl!("bloom.wgsl"));
        let pipeline = |entry_point, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("globe bloom"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_pass"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let one = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let down = pipeline("fs_down", FORMAT, None);
        let up = pipeline("fs_up", FORMAT, Some(wgpu::BlendState { color: one, alpha: one }));
        let mut steps = vec![Step {
            pipeline: pipeline("fs_bright", FORMAT, None),
            bind_group: bind_group(&scene),
            level: 0,
            adds: false,
        }];
        steps.extend((1..LEVELS).map(|level| Step {
            pipeline: down.clone(),
            bind_group: bind_group(&levels[level as usize - 1]),
            level,
            adds: false,
        }));
        steps.extend((0..LEVELS - 1).rev().map(|level| Step {
            pipeline: up.clone(),
            bind_group: bind_group(&levels[level as usize + 1]),
            level,
            adds: true,
        }));
        let combine = (pipeline("fs_combine", format, None), bind_group(&levels[0]));
        Self { size, scene, levels, steps, combine }
    }

    /// Whether the textures are right for frames up to `largest`.
    pub fn fits(&self, largest: Vec2) -> bool {
        self.size == texture_size(largest)
    }

    /// What the globe renders into.
    pub fn scene(&self) -> &wgpu::TextureView {
        &self.scene
    }

    /// Draws the scene with its bloom into the top left of `target`, as large as `viewport`.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        viewport: Vec2,
    ) {
        let mut draw = |view, size: Vec2, adds, pipeline, bind_group: &wgpu::BindGroup| {
            let load = if adds {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("globe bloom"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_viewport(0.0, 0.0, size.x, size.y, 0.0, 1.0);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        };
        for step in &self.steps {
            let size = viewport / (2u32 << step.level) as f32;
            let view = &self.levels[step.level as usize];
            draw(view, size, step.adds, &step.pipeline, &step.bind_group);
        }
        draw(target, viewport, false, &self.combine.0, &self.combine.1);
    }
}
