//! The map as one window shows it.

use crate::gpu::Gpu;
use crate::map::{HEIGHT, Map, Painter};
use crate::options::Options;
use bytemuck::{Pod, Zeroable};

/// The time between frames, in seconds. A map does not need more.
pub const STEP: f32 = 1.0 / 30.0;
/// How long the picture takes to fade once its time is up.
const FADE_OUT: f32 = 20.0;
/// How much the sheet is enlarged, so that creeping never shows an edge.
const ZOOM: f32 = 1.012;
/// The most rows of pixels a map is drawn with; the screen stretches it from there.
const MOST_ROWS: u32 = 1440;
/// The fewest: a small preview is drawn larger and shrunk, so that it stays legible.
const FEWEST_ROWS: u32 = 540;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    offset: [f32; 2],
    fade: f32,
    zoom: f32,
}

/// With MAP_LONG_NIGHT set, every world gets its Long Night straight away, to be looked at.
fn summon_if_asked(map: &mut Map) {
    if std::env::var_os("MAP_LONG_NIGHT").is_some() {
        map.summon_night();
    }
}

/// 1 while the picture shows, falling to 0 once it has had `dark_after` seconds, so that nothing
/// burns into the display. None means that it never goes dark.
pub fn brightness(seconds: f32, dark_after: Option<f32>) -> f32 {
    dark_after.map_or(1.0, |end| ((end - seconds) / FADE_OUT).clamp(0.0, 1.0))
}

/// The texture the drawn map is copied into, and what binds it to the shader.
struct Sheet {
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
}

pub struct Scene {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    map: Map,
    painter: Option<(Painter, Sheet)>,
    /// How far the map has been moved on, in seconds.
    moved: f32,
    /// The height in pixels that the painter was made for.
    rows: u32,
}

impl Scene {
    /// `aspect` is the screen's width over its height.
    pub fn new(
        gpu: &Gpu,
        options: &Options,
        format: wgpu::TextureFormat,
        aspect: f32,
        seed: u64,
    ) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("blit.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let corner = (seed / 7 % 4) as usize;
        let mut map = Map::new(options.rules(), aspect, seed as u32, corner);
        summon_if_asked(&mut map);
        Self {
            pipeline,
            layout,
            sampler,
            uniforms,
            map,
            painter: None,
            moved: 0.0,
            rows: 0,
        }
    }

    fn sheet(&self, gpu: &Gpu, width: u32, height: u32) -> Sheet {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Sheet { texture, group }
    }

    /// Moves the map on to `time`, and replaces it with another once it has had its turn.
    fn advance(&mut self, time: f32) {
        // A long stall is skipped over, not caught up with.
        self.moved = self.moved.max(time - 0.25);
        while self.moved + STEP / 2.0 < time {
            self.map.step(f64::from(STEP));
            self.moved += STEP;
        }
        if self.map.over() {
            let corner = self.map.next_corner();
            let seed = (self.map.year as u32).wrapping_mul(2_654_435_761) ^ time.to_bits();
            let aspect = self.map.width / HEIGHT;
            self.map = Map::new(self.map.rules, aspect, seed, corner);
            summon_if_asked(&mut self.map);
            if let Some((painter, _)) = &mut self.painter {
                painter.renew(&self.map);
            }
        }
    }

    /// Draws the map as it is `time` seconds in, at a brightness from 0 to 1, into a target
    /// `height` pixels high.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        target: &wgpu::TextureView,
        (_, height): (u32, u32),
        time: f32,
        brightness: f32,
    ) -> Result<(), String> {
        let mut fade = 0.0;
        // Once dark, the cleared black frame is all that is needed.
        if brightness > 0.0 {
            self.advance(time);
            let rows = height.clamp(FEWEST_ROWS, MOST_ROWS);
            if self.rows != rows {
                let painter = Painter::new(&self.map, rows)?;
                let sheet = self.sheet(gpu, painter.frame.width(), painter.frame.height());
                self.painter = Some((painter, sheet));
                self.rows = rows;
            }
            fade = brightness * self.map.shown();
        }
        let offset = match &mut self.painter {
            Some((painter, sheet)) if fade > 0.0 => {
                painter.paint(&self.map);
                let (width, height) = (painter.frame.width(), painter.frame.height());
                gpu.queue.write_texture(
                    sheet.texture.as_image_copy(),
                    painter.frame.data(),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: None,
                    },
                    sheet.texture.size(),
                );
                // The sheet creeps a few pixels, so that no line stays on one spot for long.
                [
                    (time / 47.0).sin() * 4.0 / width as f32,
                    (time / 61.0).cos() * 3.0 / height as f32,
                ]
            }
            _ => [0.0, 0.0],
        };
        let uniforms = Uniforms {
            offset,
            fade,
            zoom: ZOOM,
        };
        gpu.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some((_, sheet)) = &self.painter
                && fade > 0.0
            {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &sheet.group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_dark_only_when_asked() {
        assert_eq!(brightness(0.0, Some(900.0)), 1.0);
        assert_eq!(brightness(890.0, Some(900.0)), 0.5);
        assert_eq!(brightness(1000.0, Some(900.0)), 0.0);
        assert_eq!(brightness(1e6, None), 1.0);
    }
}
