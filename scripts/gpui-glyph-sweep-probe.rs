// Validate the actual committed WGPU shader module and scene ABI on a
// headless Vulkan target. A synthetic white atlas tile is enough to verify
// coverage; this does not claim full player screenshots or hardware timing.
use std::sync::mpsc;
use wgpu::{self as w, util::DeviceExt};
include!(env!("LISTENFREE_SWEEP_PACK_SOURCE"));

#[repr(C)]
#[derive(Clone, Copy)]
struct Mono {
    order: u32,
    pad: u32,
    bounds: [f32; 4],
    clip: [f32; 4],
    color: [f32; 4],
    tile: [u32; 8],
    transform: [f32; 6],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Poly {
    order: u32,
    rotation: f32,
    gray: u32,
    opacity: f32,
    bounds: [f32; 4],
    clip: [f32; 4],
    corners: [f32; 4],
    tile: [u32; 8],
}
fn bytes<T>(data: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data)) }
}
fn pipeline(
    device: &w::Device,
    shader: &w::ShaderModule,
    vs: &str,
    fs: &str,
    subpixel: bool,
) -> w::RenderPipeline {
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
    let globals = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            uniform(0, w::ShaderStages::VERTEX_FRAGMENT),
            uniform(1, w::ShaderStages::FRAGMENT),
        ],
    });
    let instances = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            w::BindGroupLayoutEntry {
                binding: 0,
                visibility: w::ShaderStages::VERTEX_FRAGMENT,
                ty: w::BindingType::Buffer {
                    ty: w::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            w::BindGroupLayoutEntry {
                binding: 1,
                visibility: w::ShaderStages::VERTEX_FRAGMENT,
                ty: w::BindingType::Texture {
                    sample_type: w::TextureSampleType::Float { filterable: true },
                    view_dimension: w::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            w::BindGroupLayoutEntry {
                binding: 2,
                visibility: w::ShaderStages::VERTEX_FRAGMENT,
                ty: w::BindingType::Sampler(w::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let layout = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&globals), Some(&instances)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(&layout),
        vertex: w::VertexState {
            module: shader,
            entry_point: Some(vs),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(w::FragmentState {
            module: shader,
            entry_point: Some(fs),
            targets: &[Some(w::ColorTargetState {
                format: w::TextureFormat::Rgba8Unorm,
                blend: subpixel.then_some(w::BlendState {
                    color: w::BlendComponent {
                        src_factor: w::BlendFactor::Src1,
                        dst_factor: w::BlendFactor::OneMinusSrc1,
                        operation: w::BlendOperation::Add,
                    },
                    alpha: w::BlendComponent {
                        src_factor: w::BlendFactor::One,
                        dst_factor: w::BlendFactor::OneMinusSrcAlpha,
                        operation: w::BlendOperation::Add,
                    },
                }),
                write_mask: if subpixel {
                    w::ColorWrites::COLOR
                } else {
                    w::ColorWrites::ALL
                },
            })],
            compilation_options: Default::default(),
        }),
        primitive: w::PrimitiveState {
            topology: w::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}
fn groups(
    device: &w::Device,
    pipe: &w::RenderPipeline,
    global: &w::Buffer,
    gamma: &w::Buffer,
    inst: &w::Buffer,
    atlas: &w::TextureView,
    sampler: &w::Sampler,
    _mono: bool,
) -> (w::BindGroup, w::BindGroup) {
    let mut global_entries = vec![w::BindGroupEntry {
        binding: 0,
        resource: global.as_entire_binding(),
    }];
    global_entries.push(w::BindGroupEntry {
        binding: 1,
        resource: gamma.as_entire_binding(),
    });
    let g0 = device.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(0),
        entries: &global_entries,
    });
    let g1 = device.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(1),
        entries: &[
            w::BindGroupEntry {
                binding: 0,
                resource: inst.as_entire_binding(),
            },
            w::BindGroupEntry {
                binding: 1,
                resource: w::BindingResource::TextureView(atlas),
            },
            w::BindGroupEntry {
                binding: 2,
                resource: w::BindingResource::Sampler(sampler),
            },
        ],
    });
    (g0, g1)
}
fn main() {
    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;
    assert_eq!(std::mem::size_of::<Mono>(), 112);
    assert_eq!(std::mem::size_of::<Poly>(), 96);
    let source = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let extra = std::fs::read_to_string(std::env::args().nth(2).unwrap()).unwrap();
    let combined = format!("enable dual_source_blending;\n{source}\n{extra}");
    for text in [&source,&combined] {
        let module=w::naga::front::wgsl::parse_str(text).unwrap_or_else(|e|panic!("{}",e.emit_to_string(text)));
        w::naga::valid::Validator::new(w::naga::valid::ValidationFlags::all(),w::naga::valid::Capabilities::all())
            .validate(&module).unwrap_or_else(|e|panic!("{}",e.emit_to_string(text)));
    }
    println!("Production WGSL modules parsed and validated by Naga (not GPU execution).");
    if std::env::var_os("LISTENFREE_SHADER_VALIDATE_ONLY").is_some() {return;}
    let instance = w::Instance::new(w::InstanceDescriptor {
        backends: w::Backends::VULKAN,
        ..w::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&w::RequestAdapterOptions {
        power_preference: w::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: None,
    }))
    .expect("headless Vulkan adapter");
    println!("Adapter: {:?}", adapter.get_info());
    let dual = adapter
        .features()
        .contains(w::Features::DUAL_SOURCE_BLENDING);
    let required_features = if dual {
        w::Features::DUAL_SOURCE_BLENDING
    } else {
        w::Features::empty()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&w::DeviceDescriptor {
        required_features,
        ..Default::default()
    }))
    .unwrap();
    let shader = device.create_shader_module(w::ShaderModuleDescriptor {
        label: Some("actual GPUI WGPU shader"),
        source: w::ShaderSource::Wgsl(source.clone().into()),
    });
    let mono = pipeline(&device, &shader, "vs_mono_sprite", "fs_mono_sprite", false);
    let poly = pipeline(&device, &shader, "vs_poly_sprite", "fs_poly_sprite", false);
    let subpixel = dual.then(|| {
        let submodule = device.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("actual GPUI dual-source shader"),
            source: w::ShaderSource::Wgsl(combined.into()),
        });
        pipeline(
            &device,
            &submodule,
            "vs_subpixel_sprite",
            "fs_subpixel_sprite",
            true,
        )
    });
    let mkbuf = |contents: &[u8], usage| {
        device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            contents,
            usage,
        })
    };
    let global = mkbuf(
        bytes(&[
            f32::to_bits(WIDTH as f32),
            f32::to_bits(HEIGHT as f32),
            0u32,
            0,
        ]),
        w::BufferUsages::UNIFORM,
    );
    let gamma = mkbuf(bytes(&[0u32; 8]), w::BufferUsages::UNIFORM);
    let tile = [0, 0, 0, 0, 0, 0, 1, 1];
    let clip = [0.0, 0.0, WIDTH as f32, HEIGHT as f32];
    let sweep = GlyphAlphaSweep {
        head: 32.0,
        half_width: 8.0,
        sung: 1.0,
        unsung_ratio: 0.4,
    };
    let (packed, alpha) = sweep.pack(0.0, 64.0);
    assert_ne!(packed, 0);
    let m0 = Mono {
        order: 0,
        pad: packed,
        bounds: [0., 0., 64., 8.],
        clip,
        color: [0., 0., 1., alpha],
        tile,
        transform: [1., 0., 0., 1., 0., 0.],
    };
    let m1 = Mono {
        pad: 0,
        bounds: [0., 8., 64., 8.],
        ..m0
    };
    let (p2, a2) = sweep.pack(16., 48.);
    let m2 = Mono {
        pad: p2,
        bounds: [16., 16., 48., 8.],
        color: [0., 0., 1., a2],
        ..m0
    };
    let m3 = Mono {
        bounds: [0., 40., 64., 8.],
        ..m0
    };
    let mono_instances = mkbuf(bytes(&[m0, m1, m2, m3]), w::BufferUsages::STORAGE);
    let p0 = Poly {
        order: 0,
        rotation: 0.,
        gray: 0,
        opacity: 1.,
        bounds: [0., 24., 64., 8.],
        clip,
        corners: [-1., 32., 8., 0.4],
        tile,
    };
    let p1 = Poly {
        bounds: [0., 32., 64., 8.],
        corners: [0.; 4],
        ..p0
    };
    let p2 = Poly { bounds: [0.,48.,64.,8.], corners: [-2.,1.,0.,0.], ..p0 };
    let p3 = Poly { bounds: [0.,56.,64.,8.], corners: [-2.,0.5,0.,0.], ..p0 };
    let poly_instances = mkbuf(bytes(&[p0, p1,p2,p3]), w::BufferUsages::STORAGE);
    let atlas = device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        w::TexelCopyTextureInfo {
            texture: &atlas,
            mip_level: 0,
            origin: w::Origin3d::ZERO,
            aspect: w::TextureAspect::All,
        },
        &[255u8; 4],
        w::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        w::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let atlas_view = atlas.create_view(&Default::default());
    let sampler = device.create_sampler(&w::SamplerDescriptor {
        mag_filter: w::FilterMode::Linear,
        min_filter: w::FilterMode::Linear,
        ..Default::default()
    });
    let (g0, g1) = groups(
        &device,
        &mono,
        &global,
        &gamma,
        &mono_instances,
        &atlas_view,
        &sampler,
        true,
    );
    let (p_g0, p_g1) = groups(
        &device,
        &poly,
        &global,
        &gamma,
        &poly_instances,
        &atlas_view,
        &sampler,
        false,
    );
    let subgroups = subpixel.as_ref().map(|pipe| {
        groups(
            &device,
            pipe,
            &global,
            &gamma,
            &mono_instances,
            &atlas_view,
            &sampler,
            true,
        )
    });
    let output = device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = output.create_view(&Default::default());
    let read = device.create_buffer(&w::BufferDescriptor {
        label: None,
        size: (WIDTH * HEIGHT * 4) as u64,
        usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some("real glyph shader regression"),
            color_attachments: &[Some(w::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: w::Operations {
                    load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                    store: w::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&mono);
        pass.set_bind_group(0, &g0, &[]);
        pass.set_bind_group(1, &g1, &[]);
        pass.draw(0..4, 0..3);
        pass.set_pipeline(&poly);
        pass.set_bind_group(0, &p_g0, &[]);
        pass.set_bind_group(1, &p_g1, &[]);
        pass.draw(0..4, 0..4);
        if let (Some(pipe), Some((sg0, sg1))) = (&subpixel, &subgroups) {
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, sg0, &[]);
            pass.set_bind_group(1, sg1, &[]);
            pass.draw(0..4, 3..4);
        }
    }
    encoder.copy_texture_to_buffer(
        w::TexelCopyTextureInfo {
            texture: &output,
            mip_level: 0,
            origin: w::Origin3d::ZERO,
            aspect: w::TextureAspect::All,
        },
        w::TexelCopyBufferInfo {
            buffer: &read,
            layout: w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
        },
        w::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    read.slice(..)
        .map_async(w::MapMode::Read, move |r| tx.send(r).unwrap());
    device.poll(w::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = read.slice(..).get_mapped_range();
    let alpha = |x: u32, y: u32| data[((y * WIDTH + x) * 4 + 3) as usize] as i32;
    for y in [4, 20, 28] {
        let (l, c, r) = (alpha(18, y), alpha(31, y), alpha(48, y));
        println!("row {y}: left={l} center={c} right={r}");
        assert!(l >= 253 && (c - 184).abs() < 9 && (r - 102).abs() <= 2);
        for x in 25..40 {
            assert!(
                alpha(x, y) >= alpha(x + 1, y),
                "nonmonotonic at x={x} y={y}"
            );
        }
    }
    for y in [12, 36] {
        assert!(alpha(18, y) >= 253 && alpha(48, y) >= 253);
    }
    // Original 0.6 → 0.8 → 1 cover mask and half-strength morph share
    // the same atlas sprite. Verify actual render output, not only CPU math.
    assert!(alpha(30,52)>=253 && (alpha(51,52)-167).abs()<7 && alpha(63,52)<9);
    assert!(alpha(30,60)>=253 && (alpha(63,60)-130).abs()<7);
    for x in 38..63 { assert!(alpha(x,52)>=alpha(x+1,52)); }
    println!("Overflow artwork GPU alpha ramp, morph strength and ordinary sprites passed.");
    // Monochrome and color glyphs have the same continuous alpha samples.
    for x in 16..64 {
        assert!((alpha(x, 4) - alpha(x, 28)).abs() <= 2);
        assert!((alpha(x, 4) - alpha(x, 20)).abs() <= 2);
    }
    println!(
        "Actual WGPU mono and color-glyph sweep, shifted origins and unchanged ordinary sprites passed."
    );
    if dual {
        let red = |x: u32, y: u32| data[((y * WIDTH + x) * 4) as usize] as i32;
        println!(
            "dual source subpixel: left={} center={} right={}",
            red(18, 44),
            red(31, 44),
            red(48, 44)
        );
        for x in 0..64 {
            assert!((red(x, 44) - alpha(x, 4)).abs() <= 2);
        }
    } else {
        println!(
            "Dual-source backend unsupported by this adapter; subpixel runtime not exercised."
        );
    }
    drop(data);
    read.unmap();
    // Article camera: real monochrome quarter-turn and a rectangular color
    // glyph with differently colored ends. The shared UV transform must
    // rotate the atlas, not merely exchange the sprite's width and height.
    let rotated_m = Mono{pad:0,bounds:[0.,0.,16.,6.],transform:[0.,-1.5,1.5,0.,24.,8.],color:[0.,0.,1.,1.],..m0};
    let angle=std::f32::consts::FRAC_PI_6;let(sn,cs)=angle.sin_cos();
    let arbitrary_m=Mono{pad:0,bounds:[0.,0.,16.,6.],transform:[cs,-sn,sn,cs,12.,42.],color:[0.,0.,1.,1.],..m0};
    let affine_m=Mono{pad:0,bounds:[0.,0.,8.,4.],transform:[1.,0.35,0.,0.7,4.,55.],color:[0.,0.,1.,1.],..m0};
    let rotated_m_buf=mkbuf(bytes(&[rotated_m,arbitrary_m,affine_m]),w::BufferUsages::STORAGE);
    let (rm0,rm1)=groups(&device,&mono,&global,&gamma,&rotated_m_buf,&atlas_view,&sampler,true);
    let color_atlas=device.create_texture(&w::TextureDescriptor{label:None,size:w::Extent3d{width:2,height:3,depth_or_array_layers:1},mip_level_count:1,sample_count:1,dimension:w::TextureDimension::D2,format:w::TextureFormat::Rgba8Unorm,usage:w::TextureUsages::TEXTURE_BINDING|w::TextureUsages::COPY_DST,view_formats:&[]});
    let colors=[255u8,0,0,255, 0,255,0,255,  0,0,255,255, 255,255,255,255, 255,255,0,255, 255,0,255,255];
    queue.write_texture(w::TexelCopyTextureInfo{texture:&color_atlas,mip_level:0,origin:w::Origin3d::ZERO,aspect:w::TextureAspect::All},&colors,w::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(8),rows_per_image:Some(3)},w::Extent3d{width:2,height:3,depth_or_array_layers:1});
    let rotated_p=Poly{rotation:std::f32::consts::FRAC_PI_2,bounds:[32.,8.,18.,12.],corners:[0.;4],tile:[0,0,0,0,0,0,2,3],..p0};
    let aw=12.*cs+18.*sn;let ah=12.*sn+18.*cs;
    let arbitrary_p=Poly{rotation:angle,bounds:[41.-aw/2.,44.-ah/2.,aw,ah],corners:[-3.,12.,18.,0.],..rotated_p};
    let affine_p=Poly{rotation:(1./0.7)/18.,bounds:[43.-(12.+0.35*18.)/2.,57.-(0.7*18.)/2.,12.+0.35*18.,0.7*18.],corners:[-4.,1./12.,-0.5/12.,0.],..rotated_p};
    let rotated_p_buf=mkbuf(bytes(&[rotated_p,arbitrary_p,affine_p]),w::BufferUsages::STORAGE);let color_view=color_atlas.create_view(&Default::default());
    let (rp0,rp1)=groups(&device,&poly,&global,&gamma,&rotated_p_buf,&color_view,&sampler,false);
    let mut enc=device.create_command_encoder(&Default::default());{let mut pass=enc.begin_render_pass(&w::RenderPassDescriptor{label:None,color_attachments:&[Some(w::RenderPassColorAttachment{view:&view,resolve_target:None,depth_slice:None,ops:w::Operations{load:w::LoadOp::Clear(w::Color::TRANSPARENT),store:w::StoreOp::Store}})],..Default::default()});pass.set_pipeline(&mono);pass.set_bind_group(0,&rm0,&[]);pass.set_bind_group(1,&rm1,&[]);pass.draw(0..4,0..3);pass.set_pipeline(&poly);pass.set_bind_group(0,&rp0,&[]);pass.set_bind_group(1,&rp1,&[]);pass.draw(0..4,0..3);}
    enc.copy_texture_to_buffer(w::TexelCopyTextureInfo{texture:&output,mip_level:0,origin:w::Origin3d::ZERO,aspect:w::TextureAspect::All},w::TexelCopyBufferInfo{buffer:&read,layout:w::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(WIDTH*4),rows_per_image:Some(HEIGHT)}},w::Extent3d{width:WIDTH,height:HEIGHT,depth_or_array_layers:1});queue.submit([enc.finish()]);let(tx,rx)=mpsc::channel();read.slice(..).map_async(w::MapMode::Read,move|r|tx.send(r).unwrap());device.poll(w::PollType::wait_indefinitely()).unwrap();rx.recv().unwrap().unwrap();let data=read.slice(..).get_mapped_range();
    let pixel=|x:u32,y:u32|{let i=((y*WIDTH+x)*4)as usize;[data[i],data[i+1],data[i+2],data[i+3]]};
    assert!(pixel(19,20)[3]>250);assert_eq!(pixel(14,20),[0;4]);assert_eq!(pixel(25,20),[0;4]);assert_eq!(pixel(19,33),[0;4]);
    let left=pixel(35,10);let right=pixel(47,10);let lower_left=pixel(35,18);let lower_right=pixel(47,18);
    assert!(left[0]>210&&left[1]>210&&left[2]<70&&right[0]>210&&right[1]<70&&right[2]<70,"article color rotation top: {left:?} {right:?}");
    assert!(lower_left[0]>210&&lower_left[2]>210&&lower_left[1]<70&&lower_right[1]>210&&lower_right[0]<70&&lower_right[2]<70,"article color rotation bottom: {lower_left:?} {lower_right:?}");
    assert!(pixel(17,48)[3]>250);assert_eq!(pixel(12,54),[0;4]);
    let red=pixel(41,37);let green=pixel(46,40);let yellow=pixel(35,47);let magenta=pixel(40,50);
    println!("Arbitrary 30deg non-square glyph: red {red:?}, green {green:?}, yellow {yellow:?}, magenta {magenta:?}, outside {:?}",pixel(32,34));
    assert!(red[0]>190&&red[1]<75&&red[2]<75&&green[1]>190&&green[0]<75&&green[2]<75);
    assert!(yellow[0]>190&&yellow[1]>190&&yellow[2]<75&&magenta[0]>190&&magenta[2]>190&&magenta[1]<75);
    assert_eq!(pixel(32,34)[3],0);
    assert!(pixel(8,56)[3]>250);assert_eq!(pixel(4,58)[3],0);
    let r=pixel(37,52);let g=pixel(43,52);let y=pixel(42,61);let m=pixel(48,61);
    println!("Projected nonuniform emoji matrix: red {r:?}, green {g:?}, yellow {y:?}, magenta {m:?}");
    assert!(r[0]>180&&r[1]<90&&r[2]<90&&g[1]>180&&g[0]<90&&g[2]<90);
    assert!(y[0]>180&&y[1]>180&&y[2]<90&&m[0]>180&&m[2]>180&&m[1]<90);
    assert_eq!(pixel(34,62)[3],0);
    drop(data);read.unmap();println!("Actual article quarter-turn and arbitrary-angle monochrome/color glyph atlas coverage verified.");
    // Exercise the production halo with real neighboring atlas pixels; a
    // defensively clipped sample may never pick up another glyph's coverage.
    let tile = [0, 0, 0, 0, 4, 4, 8, 8];
    let make_halo = |left: f32, top: f32, complete: bool| {
        let (pad, support) = GlyphHalo {
            head: left + 2.,
            half_width: 1.,
            radius: 3.,
            opacity: 0.75,
            complete,
        }
        .pack(left, 8.)
        .unwrap();
        assert_eq!(pad & 0xc0000000, 0x40000000);
        Mono {
            order: 0,
            pad,
            bounds: [
                left - support,
                top - support,
                8. + 2. * support,
                8. + 2. * support,
            ],
            clip,
            color: [0., 0., 1., 0.75],
            tile,
            transform: [1., 0., 0., 1., 0., 0.],
        }
    };
    let halos = mkbuf(
        bytes(&[
            make_halo(12., 8., true),
            make_halo(44., 8., false),
            make_halo(12., 32., true),
            // Existing atlas tile, 1.125x paint-only scale about (44,36)
            // and (3,-1) position shift; no new glyph layout or raster.
            Mono {
                order: 0,
                pad: 0,
                bounds: [40., 32., 8., 8.],
                clip,
                color: [0., 0., 1., 1.],
                tile,
                transform: [1.125, 0., 0., 1.125, -2.5, -5.5],
            },
            // Equivalent dual-source instance, thirteen pixels left.
            Mono {
                order: 0,
                pad: 0,
                bounds: [27., 32., 8., 8.],
                clip,
                color: [0., 0., 1., 1.],
                tile,
                transform: [1.125, 0., 0., 1.125, -0.875, -5.5],
            },
            Mono {
                order:0, pad:24, bounds:[6.,46.,20.,20.],clip,
                color:[0.,0.,1.,1.],tile,transform:[1.,0.,0.,1.,0.,0.],
            },
            Mono {
                order:0, pad:0x20000000 | (2048+4*8) | ((3*8)<<12),
                bounds:[40.,52.,8.,8.],clip,
                color:[0.,0.,0.45,1.],tile,transform:[1.,0.,0.,1.,0.,0.],
            },
        ]),
        w::BufferUsages::STORAGE,
    );
    let mut rendered = Vec::new();
    for neighbor in [0u8, 255] {
        let mut pixels = vec![neighbor; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let a = if (6..10).contains(&x) && (6..10).contains(&y) {
                    255
                } else {
                    0
                };
                pixels[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4].fill(a);
            }
        }
        let atlas = device.create_texture(&w::TextureDescriptor {
            label: None,
            size: w::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rgba8Unorm,
            usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            w::TexelCopyTextureInfo {
                texture: &atlas,
                mip_level: 0,
                origin: w::Origin3d::ZERO,
                aspect: w::TextureAspect::All,
            },
            &pixels,
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(64),
                rows_per_image: Some(16),
            },
            w::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
        );
        let av = atlas.create_view(&Default::default());
        let (mg0, mg1) = groups(&device, &mono, &global, &gamma, &halos, &av, &sampler, true);
        let sg = subpixel
            .as_ref()
            .map(|pipe| groups(&device, pipe, &global, &gamma, &halos, &av, &sampler, true));
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("real glyph halo regression"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&mono);
            pass.set_bind_group(0, &mg0, &[]);
            pass.set_bind_group(1, &mg1, &[]);
            pass.draw(0..4, 0..2);
            pass.draw(0..4, 3..4);
            pass.draw(0..4, 5..7);
            if let (Some(pipe), Some((g0, g1))) = (&subpixel, &sg) {
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, g0, &[]);
                pass.set_bind_group(1, g1, &[]);
                pass.draw(0..4, 2..3);
                pass.draw(0..4, 4..5);
            }
        }
        enc.copy_texture_to_buffer(
            w::TexelCopyTextureInfo {
                texture: &output,
                mip_level: 0,
                origin: w::Origin3d::ZERO,
                aspect: w::TextureAspect::All,
            },
            w::TexelCopyBufferInfo {
                buffer: &read,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(WIDTH * 4),
                    rows_per_image: Some(HEIGHT),
                },
            },
            w::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let (tx, rx) = mpsc::channel();
        read.slice(..)
            .map_async(w::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(w::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let bytes = read.slice(..).get_mapped_range();
        rendered.push(bytes.to_vec());
        drop(bytes);
        read.unmap();
    }
    assert!(
        rendered[0] == rendered[1],
        "glyph or halo leaked from neighboring atlas tile"
    );
    let pixels = &rendered[0];
    let a = |x: u32, y: u32, c: u32| pixels[((y * WIDTH + x) * 4 + c) as usize] as i32;
    println!(
        "halo pixels: outside {}, outer {}, inner {}, center {}, unrevealed {}",
        a(6, 12, 3),
        a(11, 12, 3),
        a(13, 12, 3),
        a(16, 12, 3),
        a(50, 12, 3)
    );
    assert_eq!(a(6, 12, 3), 0);
    assert!(a(11, 12, 3) > 0 && a(13, 12, 3) > a(11, 12, 3) && a(16, 12, 3) == 0);
    assert_eq!(a(50, 12, 3), 0, "unsung area gained halo");
    assert!(a(43, 12, 3) > 0, "revealed area must have soft halo");
    if dual {
        for y in 2..22 {
            for x in 6..26 {
                assert!((a(x, y, 3) - a(x, y + 24, 0)).abs() <= 2);
            }
        }
    }
    println!(
        "Actual local atlas halo: smooth exterior, revealed-only coverage, isolated adjacent tile, mono/subpixel parity."
    );
    println!(
        "Transformed glyph: outside {}, center {}, right edge {}",
        a(41, 35, 3),
        a(47, 35, 3),
        a(51, 35, 3)
    );
    assert_eq!(a(41, 35, 3), 0);
    assert!(a(47, 35, 3) >= 250);
    assert_eq!(a(51, 35, 3), 0);
    if dual {
        for y in 30..40 {
            for x in 41..52 {
                assert!((a(x, y, 3) - a(x - 13, y, 0)).abs() <= 2);
            }
        }
        println!("Transformed mono and dual-source glyph coverage matched.");
    }
    println!("full defocus outside {}, outer {}, center {}; shimmer edge {}, center {}",a(5,56,3),a(11,56,3),a(16,56,3),a(42,56,0),a(44,56,0));
    assert_eq!(a(5,56,3),0);
    assert!(a(16,56,3)>a(11,56,3) && a(11,56,3)>0);
    assert!(a(44,56,0)>a(42,56,0) && a(44,56,3)>=250 && a(42,56,3)>=250);
    probe_glass_lighting(&device, &queue, &shader);
    probe_diorama_particles(&device,&queue,&shader);
}

// A regression of the actual production optical compositor. Change only the
// packed light direction; the shape, backdrop and foreground are unchanged.
fn probe_glass_lighting(
    device: &w::Device,
    queue: &w::Queue,
    shader: &w::ShaderModule,
) {
    const W: u32 = 64;
    const H: u32 = 48;
    // Independent viewport: the sprite test gained rows for the Overflow
    // ramp, so its global buffer must not be reused for this 64x48 target.
    let global=device.create_buffer_init(&w::util::BufferInitDescriptor {
        label:Some("glass probe viewport"),contents:bytes(&[f32::to_bits(W as f32),f32::to_bits(H as f32),0u32,0]),
        usage:w::BufferUsages::UNIFORM,
    });
    let pipe = device.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some("production glass light"),
        layout: None,
        vertex: w::VertexState {
            module: shader,
            entry_point: Some("vs_blur_composite"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(w::FragmentState {
            module: shader,
            entry_point: Some("fs_blur_composite"),
            targets: &[Some(w::ColorTargetState {
                format: w::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: w::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: w::PrimitiveState {
            topology: w::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let bg = device.create_bind_group(&w::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(0),
        entries: &[w::BindGroupEntry {
            binding: 0,
            resource: global.as_entire_binding(),
        }],
    });
    let source_extent = w::Extent3d {
        width: W / 2,
        height: H / 2,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&w::TextureDescriptor {
        label: Some("synthetic captured opaque backdrop"),
        size: source_extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut scene = Vec::new();
    for y in 0..H / 2 {
        for x in 0..W / 2 {
            // Distinct but smooth colors verify that the optical light
            // does not displace or repaint the central sampled scene.
            scene.extend_from_slice(&[96 + (x % 7) as u8, 112 + (y % 5) as u8, 128, 255]);
        }
    }
    queue.write_texture(
        w::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: w::Origin3d::ZERO,
            aspect: w::TextureAspect::All,
        },
        &scene,
        w::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(W * 2),
            rows_per_image: Some(H / 2),
        },
        source_extent,
    );
    let source = texture.create_view(&Default::default());
    let sampler = device.create_sampler(&w::SamplerDescriptor {
        mag_filter: w::FilterMode::Linear,
        min_filter: w::FilterMode::Linear,
        ..Default::default()
    });
    let output = device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Rgba8Unorm,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = output.create_view(&Default::default());
    let read = device.create_buffer(&w::BufferDescriptor {
        label: None,
        size: (W * H * 4) as u64,
        usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut images = Vec::new();
    for light_x in [-0.78, 0.78] {
        // Current production BlurParams is 40 f32 / 160 bytes. The four
        // projective vectors were added for album flow and must be zeroed
        // for an ordinary glass composite (no projection).
        let params: [f32; 40] = [
            4.,
            8.,
            56.,
            32.,
            0.,
            0.,
            W as f32,
            H as f32,
            14.,
            14.,
            14.,
            14.,
            0.,
            0.,
            3.,
            1.,
            0.,
            0.,
            1.,
            0.,
            9.,
            20.,
            0.84,
            2. + light_x,
            0.,0.,0.,0., // projection
            0.,0.,0.,0., // projection centers
            0.,0.,0.,0., // projection source
            0.,0.,0.,0., // projection fade
        ];
        let uniform = device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            contents: bytes(&params),
            usage: w::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(1),
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::TextureView(&source),
                },
                w::BindGroupEntry {
                    binding: 2,
                    resource: w::BindingResource::Sampler(&sampler),
                },
                w::BindGroupEntry {
                    binding: 3,
                    resource: w::BindingResource::TextureView(&source),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("optical bevel direction"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &bg, &[]);
            pass.set_bind_group(1, &group, &[]);
            pass.draw(0..4, 0..1);
        }
        encoder.copy_texture_to_buffer(
            w::TexelCopyTextureInfo {
                texture: &output,
                mip_level: 0,
                origin: w::Origin3d::ZERO,
                aspect: w::TextureAspect::All,
            },
            w::TexelCopyBufferInfo {
                buffer: &read,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(W * 4),
                    rows_per_image: Some(H),
                },
            },
            w::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        read.slice(..)
            .map_async(w::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(w::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = read.slice(..).get_mapped_range();
        images.push(mapped.to_vec());
        drop(mapped);
        read.unmap();
    }
    let pixel = |i: usize, x: u32, y: u32| {
        let index = ((y * W + x) * 4) as usize;
        &images[i][index..index + 4]
    };
    // Identical coverage and center; only the convex optical edge reacts.
    assert!(
        images[0]
            .chunks_exact(4)
            .zip(images[1].chunks_exact(4))
            .all(|(a, b)| a[3] == b[3])
    );
    for y in 18..30 {
        for x in 20..44 {
            assert_eq!(pixel(0, x, y), pixel(1, x, y));
        }
    }
    assert_eq!(pixel(0, 0, 0), &[0, 0, 0, 0]);
    let intensity = |i, x, y| {
        pixel(i, x, y)[..3]
            .iter()
            .map(|v| i32::from(*v))
            .sum::<i32>()
    };
    let left = [intensity(0, 5, 24), intensity(1, 5, 24)];
    let right = [intensity(0, 58, 24), intensity(1, 58, 24)];
    println!(
        "Optical light RGB sum: left {:?}, right {:?}; center and alpha unchanged.",
        left, right
    );
    assert!(
        left[0] > left[1] + 5 && right[1] > right[0] + 5,
        "light did not follow upper bevel direction"
    );
}

// Actual shader projection, focus clearance, time/energy and clip evidence
// from the new production GPU particle entry points. Synthetic geometry.
fn probe_diorama_particles(device:&w::Device,queue:&w::Queue,shader:&w::ShaderModule){
    #[repr(C)] #[derive(Clone,Copy)] struct Particle{offset:[f32;4],anchor:[f32;4]}
    #[repr(C)] #[derive(Clone,Copy)] struct Params{camera:[[f32;4];3],viewport:[f32;4],controls:[f32;4],accent:[f32;4],focus_rect:[f32;4],origin:[f32;4],clip:[f32;4]}
    assert_eq!(std::mem::size_of::<Particle>(),32);assert_eq!(std::mem::size_of::<Params>(),144);
    let buf=|data:&[u8],usage|device.create_buffer_init(&w::util::BufferInitDescriptor{label:None,contents:data,usage});
    let global=buf(bytes(&[64f32,64.,0.,0.]),w::BufferUsages::UNIFORM);let gamma=buf(bytes(&[0u32;8]),w::BufferUsages::UNIFORM);
    let uniform=|binding|w::BindGroupLayoutEntry{binding,visibility:w::ShaderStages::VERTEX_FRAGMENT,ty:w::BindingType::Buffer{ty:w::BufferBindingType::Uniform,has_dynamic_offset:false,min_binding_size:None},count:None};
    let globals=device.create_bind_group_layout(&w::BindGroupLayoutDescriptor{label:None,entries:&[uniform(0),uniform(1)]});
    let data=device.create_bind_group_layout(&w::BindGroupLayoutDescriptor{label:None,entries:&[w::BindGroupLayoutEntry{binding:0,visibility:w::ShaderStages::VERTEX_FRAGMENT,ty:w::BindingType::Buffer{ty:w::BufferBindingType::Storage{read_only:true},has_dynamic_offset:false,min_binding_size:None},count:None},uniform(1)]});
    let layout=device.create_pipeline_layout(&w::PipelineLayoutDescriptor{label:None,bind_group_layouts:&[Some(&globals),Some(&data)],immediate_size:0});
    let pipeline=device.create_render_pipeline(&w::RenderPipelineDescriptor{label:Some("actual GPU particle pipeline"),layout:Some(&layout),
        vertex:w::VertexState{module:shader,entry_point:Some("vs_diorama_particle"),buffers:&[],compilation_options:Default::default()},
        fragment:Some(w::FragmentState{module:shader,entry_point:Some("fs_diorama_particle"),targets:&[Some(w::ColorTargetState{format:w::TextureFormat::Rgba8Unorm,blend:None,write_mask:w::ColorWrites::ALL})],compilation_options:Default::default()}),
        primitive:w::PrimitiveState{topology:w::PrimitiveTopology::TriangleStrip,..Default::default()},depth_stencil:None,multisample:Default::default(),multiview_mask:None,cache:None});
    let global_binding=device.create_bind_group(&w::BindGroupDescriptor{label:None,layout:&globals,entries:&[w::BindGroupEntry{binding:0,resource:global.as_entire_binding()},w::BindGroupEntry{binding:1,resource:gamma.as_entire_binding()}]});
    let storage=buf(bytes(&[Particle{offset:[0.08,0.,0.2,1.],anchor:[-0.08,0.,4.8,0.5]}]),w::BufferUsages::STORAGE);
    let render=|params:Params|{
        let uniform=buf(bytes(&[params]),w::BufferUsages::UNIFORM);
        let binding=device.create_bind_group(&w::BindGroupDescriptor{label:None,layout:&data,entries:&[w::BindGroupEntry{binding:0,resource:storage.as_entire_binding()},w::BindGroupEntry{binding:1,resource:uniform.as_entire_binding()}]});
        let target=device.create_texture(&w::TextureDescriptor{label:None,size:w::Extent3d{width:64,height:64,depth_or_array_layers:1},mip_level_count:1,sample_count:1,dimension:w::TextureDimension::D2,format:w::TextureFormat::Rgba8Unorm,usage:w::TextureUsages::RENDER_ATTACHMENT|w::TextureUsages::COPY_SRC,view_formats:&[]});
        let view=target.create_view(&Default::default());
        let read=device.create_buffer(&w::BufferDescriptor{label:None,size:64*64*4,usage:w::BufferUsages::COPY_DST|w::BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut enc=device.create_command_encoder(&Default::default());
        {let mut pass=enc.begin_render_pass(&w::RenderPassDescriptor{label:None,color_attachments:&[Some(w::RenderPassColorAttachment{view:&view,resolve_target:None,depth_slice:None,ops:w::Operations{load:w::LoadOp::Clear(w::Color::TRANSPARENT),store:w::StoreOp::Store}})],..Default::default()});
         pass.set_pipeline(&pipeline);pass.set_bind_group(0,&global_binding,&[]);pass.set_bind_group(1,&binding,&[]);pass.draw(0..4,0..1);}
        enc.copy_texture_to_buffer(w::TexelCopyTextureInfo{texture:&target,mip_level:0,origin:w::Origin3d::ZERO,aspect:w::TextureAspect::All},w::TexelCopyBufferInfo{buffer:&read,layout:w::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(256),rows_per_image:Some(64)}},w::Extent3d{width:64,height:64,depth_or_array_layers:1});
        queue.submit([enc.finish()]);let(tx,rx)=mpsc::channel();read.slice(..).map_async(w::MapMode::Read,move|r|tx.send(r).unwrap());device.poll(w::PollType::wait_indefinitely()).unwrap();rx.recv().unwrap().unwrap();
        let mapped=read.slice(..).get_mapped_range();let v=mapped.to_vec();drop(mapped);read.unmap();v
    };
    let base=Params{camera:[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.]],viewport:[64.,64.,768.,0.],controls:[0.,0.,5.,1.],accent:[1.,0.2,0.1,1.],focus_rect:[-10000.,-10000.,1.,1.],origin:[0.;4],clip:[0.,0.,64.,64.]};
    let initial=render(base);let focused=render(Params{focus_rect:[32.,30.08,10.,10.],..base});
    let clipped=render(Params{clip:[0.,0.,28.,64.],..base});
    let moving=render(Params{viewport:[64.,64.,768.,3.],controls:[0.8,1.,5.,1.],..base});
    let alpha=|img:&Vec<u8>,x:usize,y:usize|img[(y*64+x)*4+3];
    let peak=|img:&Vec<u8>|img.chunks_exact(4).map(|p|p[3]).max().unwrap();
    println!("Diorama actual GPU alpha: center {}, focus cleared {}, moving peak {}, clipped {}",alpha(&initial,32,30),alpha(&focused,32,30),peak(&moving),alpha(&clipped,32,30));
    assert!(alpha(&initial,32,30)>140&&alpha(&focused,32,30)<alpha(&initial,32,30)/5);
    assert_eq!(alpha(&clipped,32,30),0);assert!(moving!=initial&&peak(&moving)>50);
}
