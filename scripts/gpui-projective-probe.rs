//! Production shader regression: real offscreen Vulkan rendering, synthetic
//! premultiplied image only. Confirms inverse perspective, vertical reflection,
//! clipping and localized source clearing. No claim of player GUI or timing.
use std::sync::mpsc;
use wgpu::{self as w, util::DeviceExt};
const N: u32 = 128;
use gpui::{
    Bounds, ContentMask, Corners, FilterBoundary, LayerProjection, PrimitiveBatch, Quad,
    ScaledPixels, Scene, point, size,
};
fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(w), ScaledPixels(h)),
    }
}
fn projection(angle: f32, flip: bool, fade: bool) -> LayerProjection {
    let (sin_y, cos_y) = angle.to_radians().sin_cos();
    LayerProjection {
        source: b(16., 16., 64., 64.),
        source_center: point(ScaledPixels(48.), ScaledPixels(48.)),
        destination_center: point(ScaledPixels(64.), ScaledPixels(64.)),
        sin_y,
        cos_y,
        distance: 160.,
        flip_y: flip,
        fade_region: if fade { [32., 64., 0.48, 1.] } else { [0.; 4] },
    }
}
fn verify_scene_order() {
    let mut scene = Scene::default();
    let destination = b(0., 0., 100., 100.);
    let source = b(200., 200., 100., 100.);
    scene.push_layer(destination);
    let quad = |bounds| Quad {
        bounds,
        content_mask: ContentMask { bounds },
        ..Default::default()
    };
    scene.insert_primitive(quad(destination));
    let p = LayerProjection {
        source,
        source_center: source.center(),
        destination_center: destination.center(),
        ..projection(28., false, false)
    };
    let start = FilterBoundary {
        order: 0,
        bounds: p.destination_bounds(),
        content_mask: ContentMask {
            bounds: destination,
        },
        corner_radii: Corners::default(),
        filters: Default::default(),
        opacity: 1.,
        projection: Some(p),
        is_start: true,
    };
    scene.insert_primitive(start.clone());
    scene.insert_primitive(quad(source));
    scene.insert_primitive(FilterBoundary {
        is_start: false,
        ..start
    });
    scene.insert_primitive(quad(destination));
    scene.pop_layer();
    scene.finish();
    let order = scene
        .batches()
        .map(|batch| match batch {
            PrimitiveBatch::Quads(_) => "quad",
            PrimitiveBatch::FilterBoundary(i) => {
                if scene.filter_boundaries[i].is_start {
                    "start"
                } else {
                    "end"
                }
            }
            _ => "other",
        })
        .collect::<Vec<_>>();
    assert_eq!(order, ["quad", "start", "quad", "end", "quad"]);
    assert_eq!(p.clear_rect(256, 256), [198, 198, 58, 58]);
}
fn bytes<T>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}
fn main() {
    verify_scene_order();
    let inst = w::Instance::new(w::InstanceDescriptor {
        backends: w::Backends::VULKAN,
        ..w::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(inst.request_adapter(&w::RequestAdapterOptions {
        compatible_surface: None,
        ..Default::default()
    }))
    .expect("Vulkan adapter");
    println!("Adapter: {:?}", adapter.get_info());
    let (dev, q) =
        pollster::block_on(adapter.request_device(&w::DeviceDescriptor::default())).unwrap();
    let code = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let shader = dev.create_shader_module(w::ShaderModuleDescriptor {
        label: Some("production GPUI shaders"),
        source: w::ShaderSource::Wgsl(code.into()),
    });
    let uniform = |binding, visibility| w::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: w::BindingType::Buffer {
            ty: w::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let tex = |binding| w::BindGroupLayoutEntry {
        binding,
        visibility: w::ShaderStages::FRAGMENT,
        ty: w::BindingType::Texture {
            sample_type: w::TextureSampleType::Float { filterable: true },
            view_dimension: w::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let g0layout = dev.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            uniform(0, w::ShaderStages::VERTEX_FRAGMENT),
            uniform(1, w::ShaderStages::FRAGMENT),
        ],
    });
    let g1layout = dev.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            uniform(0, w::ShaderStages::VERTEX_FRAGMENT),
            tex(1),
            w::BindGroupLayoutEntry {
                binding: 2,
                visibility: w::ShaderStages::FRAGMENT,
                ty: w::BindingType::Sampler(w::SamplerBindingType::Filtering),
                count: None,
            },
            tex(3),
        ],
    });
    let layout = dev.create_pipeline_layout(&w::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&g0layout), Some(&g1layout)],
        immediate_size: 0,
    });
    let pipe = |vs, fs, topology| {
        dev.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some(fs),
            layout: Some(&layout),
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some(vs),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                targets: &[Some(w::ColorTargetState {
                    format: w::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: w::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: w::PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    let project = pipe(
        "vs_blur_composite",
        "fs_blur_composite",
        w::PrimitiveTopology::TriangleStrip,
    );
    let clear = pipe(
        "vs_blur_fullscreen",
        "fs_blur_downsample",
        w::PrimitiveTopology::TriangleList,
    );
    let mkbuf = |d: &[u8]| {
        dev.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            contents: d,
            usage: w::BufferUsages::UNIFORM,
        })
    };
    let globals = mkbuf(bytes(&[N as f32, N as f32, 0., 0.]));
    let gamma = mkbuf(bytes(&[0f32; 8]));
    let g0 = dev.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout: &g0layout,
        entries: &[
            w::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            w::BindGroupEntry {
                binding: 1,
                resource: gamma.as_entire_binding(),
            },
        ],
    });
    verify_atmosphere(&dev,&q,&shader,&g0layout,&g0);
    let extent = w::Extent3d {
        width: N,
        height: N,
        depth_or_array_layers: 1,
    };
    let texture = |usage| {
        dev.create_texture(&w::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        })
    };
    let source = texture(w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST);
    let mut raw = vec![0u8; (N * N * 4) as usize];
    // Each premultiplied source pixel encodes X/Y in R/G, an independent
    // asymmetric stripe in B, and an opaque alpha inside the card only.
    for y in 16..80 {
        for x in 16..80 {
            let i = ((y * N + x) * 4) as usize;
            raw[i..i + 4].copy_from_slice(&[
                (x * 2) as u8,
                (y * 2) as u8,
                if y < 48 { 220 } else { 30 },
                255,
            ]);
        }
    }
    q.write_texture(
        w::TexelCopyTextureInfo {
            texture: &source,
            mip_level: 0,
            origin: w::Origin3d::ZERO,
            aspect: w::TextureAspect::All,
        },
        &raw,
        w::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(N * 4),
            rows_per_image: Some(N),
        },
        extent,
    );
    let source_view = source.create_view(&Default::default());
    let sam = dev.create_sampler(&w::SamplerDescriptor {
        mag_filter: w::FilterMode::Linear,
        min_filter: w::FilterMode::Linear,
        ..Default::default()
    });
    let out = texture(w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC);
    let view = out.create_view(&Default::default());
    let run = |params: [f32; 40], is_clear: bool, scissor: Option<[u32; 4]>| {
        let buf = mkbuf(bytes(&params));
        let g1 = dev.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &g1layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::TextureView(&source_view),
                },
                w::BindGroupEntry {
                    binding: 2,
                    resource: w::BindingResource::Sampler(&sam),
                },
                w::BindGroupEntry {
                    binding: 3,
                    resource: w::BindingResource::TextureView(&source_view),
                },
            ],
        });
        let read = dev.create_buffer(&w::BufferDescriptor {
            label: None,
            size: (N * N * 4) as u64,
            usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = dev.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&w::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(if is_clear {
                            w::Color::RED
                        } else {
                            w::Color::TRANSPARENT
                        }),
                        store: w::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(if is_clear { &clear } else { &project });
            pass.set_bind_group(0, &g0, &[]);
            pass.set_bind_group(1, &g1, &[]);
            if let Some([x, y, w, h]) = scissor {
                pass.set_scissor_rect(x, y, w, h);
            }
            pass.draw(0..if is_clear { 3 } else { 4 }, 0..1);
        }
        enc.copy_texture_to_buffer(
            w::TexelCopyTextureInfo {
                texture: &out,
                mip_level: 0,
                origin: w::Origin3d::ZERO,
                aspect: w::TextureAspect::All,
            },
            w::TexelCopyBufferInfo {
                buffer: &read,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(N * 4),
                    rows_per_image: Some(N),
                },
            },
            extent,
        );
        q.submit([enc.finish()]);
        let (tx, rx) = mpsc::channel();
        read.slice(..)
            .map_async(w::MapMode::Read, move |r| tx.send(r).unwrap());
        dev.poll(w::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let result = read.slice(..).get_mapped_range().to_vec();
        read.unmap();
        result
    };
    let pixel = |raw: &[u8], x: u32, y: u32| {
        <[u8; 4]>::try_from(&raw[((y * N + x) * 4) as usize..((y * N + x) * 4 + 4) as usize])
            .unwrap()
    };
    let params = |angle: f32, flip: bool, clip: [f32; 4], fade: bool| {
        let mut a = [0f32; 40];
        let p = projection(angle, flip, fade);
        let target = p.destination_bounds();
        a[0..4].copy_from_slice(&[
            target.origin.x.0,
            target.origin.y.0,
            target.size.width.0,
            target.size.height.0,
        ]);
        a[4..8].copy_from_slice(&clip);
        a[15] = 1.;
        a[24..28].copy_from_slice(&p.coefficients());
        a[28..32].copy_from_slice(&p.centers());
        a[32..36].copy_from_slice(&p.source_rect());
        a[36..40].copy_from_slice(&p.fade_region);
        a
    };
    let mut checked = 0;
    for angle in [-28f32, 28., 0.] {
        let clip = [20., 20., 90., 90.];
        let data = run(params(angle, false, clip, false), false, None);
        let (s, c) = angle.to_radians().sin_cos();
        for y in 0..N {
            for x in 0..N {
                let dx = x as f32 + 0.5 - 64.;
                let dy = y as f32 + 0.5 - 64.;
                let sx = dx * 160. / (160. * c - dx * s);
                let sy = dy * (160. + sx * s) / 160.;
                let u = sx + 48.;
                let v = sy + 48.;
                let p = pixel(&data, x, y);
                if x >= 20
                    && x < 110
                    && y >= 20
                    && y < 110
                    && u > 17.
                    && u < 79.
                    && v > 17.
                    && v < 79.
                {
                    assert_eq!(p[3], 255, "inside {angle} {x},{y}: {p:?}");
                    assert!(
                        (p[0] as f32 - (u - 0.5) * 2.).abs() < 3.
                            && (p[1] as f32 - (v - 0.5) * 2.).abs() < 3.,
                        "inverse mapping {angle} {x},{y}: {p:?} expected {u},{v}"
                    );
                    checked += 1;
                } else if x < 20
                    || x >= 110
                    || y < 20
                    || y >= 110
                    || u < 15.
                    || u > 81.
                    || v < 15.
                    || v > 81.
                {
                    assert_eq!(p, [0; 4], "clip {angle} {x},{y}");
                }
            }
        }
    }
    // The original lyric/comment door reaches the near-edge-on face swap.
    // Verify the existing actual projective shader at the additional angles
    // now accepted by the dedicated paint-only flip wrapper.
    let coverage=|data:&[u8]|data.chunks_exact(4).filter(|p|p[3]>0).count();
    let flat=coverage(&run(params(0.,false,[20.,20.,90.,90.],false),false,None));
    for angle in [-86f32,86.] {
        let narrow=run(params(angle,false,[20.,20.,90.,90.],false),false,None);
        let count=coverage(&narrow);assert!(count>0&&count<flat/8,"near-edge projection {angle}: {count}/{flat}");
        assert_eq!(pixel(&narrow,32,64),[0;4]);assert_eq!(pixel(&narrow,96,64),[0;4]);
        let edge=run(params(angle.signum()*89.5,false,[20.,20.,90.,90.],false),false,None);
        assert!(coverage(&edge)<=count,"edge-on projection did not narrow");
    }
    println!("Real projective shader near-edge lyric/comment door face swap passed.");
    let reflected = run(params(0., true, [32., 32., 64., 64.], true), false, None);
    let top = pixel(&reflected, 64, 35);
    let bottom = pixel(&reflected, 64, 90);
    assert!(
        top[3] > 210 && top[2] < 35 && bottom[3] < 25 && bottom[2] > bottom[3] / 2,
        "vertical reflection/fade {top:?} {bottom:?}"
    );
    assert_eq!(pixel(&reflected, 64, 30), [0; 4]);
    let mut clear_params = [0.; 40];
    clear_params[27] = 2.;
    let cleared = run(clear_params, true, Some([12, 14, 24, 18]));
    assert_eq!(pixel(&cleared, 15, 20), [0; 4]);
    assert_eq!(pixel(&cleared, 11, 20), [255, 0, 0, 255]);
    assert_eq!(pixel(&cleared, 36, 20), [255, 0, 0, 255]);
    println!(
        "Verified {checked} interior GPU samples against inverse projection, stage clipping, vertical flip/fade and region-only clear."
    );
}

fn verify_atmosphere(dev:&w::Device,q:&w::Queue,shader:&w::ShaderModule,g0layout:&w::BindGroupLayout,g0:&w::BindGroup) {
    let instances=dev.create_bind_group_layout(&w::BindGroupLayoutDescriptor{label:None,entries:&[w::BindGroupLayoutEntry{binding:0,visibility:w::ShaderStages::VERTEX_FRAGMENT,ty:w::BindingType::Buffer{ty:w::BufferBindingType::Storage{read_only:true},has_dynamic_offset:false,min_binding_size:None},count:None}]});
    let layout=dev.create_pipeline_layout(&w::PipelineLayoutDescriptor{label:None,bind_group_layouts:&[Some(g0layout),Some(&instances)],immediate_size:0});
    let pipe=dev.create_render_pipeline(&w::RenderPipelineDescriptor{label:Some("actual article atmosphere quads"),layout:Some(&layout),vertex:w::VertexState{module:shader,entry_point:Some("vs_quad"),buffers:&[],compilation_options:Default::default()},fragment:Some(w::FragmentState{module:shader,entry_point:Some("fs_quad"),targets:&[Some(w::ColorTargetState{format:w::TextureFormat::Rgba8Unorm,blend:None,write_mask:w::ColorWrites::ALL})],compilation_options:Default::default()}),primitive:w::PrimitiveState{topology:w::PrimitiveTopology::TriangleStrip,..Default::default()},depth_stencil:None,multisample:Default::default(),multiview_mask:None,cache:None});
    let extent=w::Extent3d{width:N,height:N,depth_or_array_layers:1};
    let texture=dev.create_texture(&w::TextureDescriptor{label:None,size:extent,mip_level_count:1,sample_count:1,dimension:w::TextureDimension::D2,format:w::TextureFormat::Rgba8Unorm,usage:w::TextureUsages::RENDER_ATTACHMENT|w::TextureUsages::COPY_SRC,view_formats:&[]});let view=texture.create_view(&Default::default());
    let render=|background:gpui::Background|{
        let bounds=b(0.,0.,N as f32,N as f32);let quad=Quad{bounds,content_mask:ContentMask{bounds},background,..Default::default()};
        let storage=dev.create_buffer_init(&w::util::BufferInitDescriptor{label:None,contents:bytes(&[quad]),usage:w::BufferUsages::STORAGE});let g1=dev.create_bind_group(&w::BindGroupDescriptor{label:None,layout:&instances,entries:&[w::BindGroupEntry{binding:0,resource:storage.as_entire_binding()}]});
        let read=dev.create_buffer(&w::BufferDescriptor{label:None,size:(N*N*4)as u64,usage:w::BufferUsages::COPY_DST|w::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut enc=dev.create_command_encoder(&Default::default());{let mut pass=enc.begin_render_pass(&w::RenderPassDescriptor{label:None,color_attachments:&[Some(w::RenderPassColorAttachment{view:&view,resolve_target:None,depth_slice:None,ops:w::Operations{load:w::LoadOp::Clear(w::Color::TRANSPARENT),store:w::StoreOp::Store}})],depth_stencil_attachment:None,..Default::default()});pass.set_pipeline(&pipe);pass.set_bind_group(0,g0,&[]);pass.set_bind_group(1,&g1,&[]);pass.draw(0..4,0..1);}
        enc.copy_texture_to_buffer(w::TexelCopyTextureInfo{texture:&texture,mip_level:0,origin:w::Origin3d::ZERO,aspect:w::TextureAspect::All},w::TexelCopyBufferInfo{buffer:&read,layout:w::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(N*4),rows_per_image:Some(N)}},extent);q.submit([enc.finish()]);let slice=read.slice(..);let (tx,rx)=mpsc::channel();slice.map_async(w::MapMode::Read,move|r|tx.send(r).unwrap());dev.poll(w::PollType::wait_indefinitely()).unwrap();rx.recv().unwrap().unwrap();let out=slice.get_mapped_range().to_vec();read.unmap();out
    };
    let alpha=|data:&[u8],x:u32,y:u32|data[((y*N+x)*4+3)as usize];
    let band=[0.9,0.45,0.1];let a=render(gpui::immersive_rim(band,1.));let a2=render(gpui::immersive_rim(band,2.));let quiet=render(gpui::immersive_rim([0.;3],1.));assert!(alpha(&a,0,64)>alpha(&quiet,0,64));assert_eq!(alpha(&a,12,64),0);assert_eq!(alpha(&a2,24,64),0);assert!(alpha(&a2,12,64)>0);assert_eq!(alpha(&a,64,64),0);
    for y in 12..N-12{for x in 12..N-12{assert_eq!(alpha(&a,x,y),0);}}
    let p=render(gpui::article_fog(0.));let p2=render(gpui::article_fog(2.));let max=p.chunks_exact(4).map(|v|v[3]).max().unwrap();assert!(max>0&&max<32);assert_ne!(p,p2);println!("Actual GPU immersive rim: 12 logical px cutoff at DPR 1 and 2; native article fog phase and bounded alpha verified.");
}
