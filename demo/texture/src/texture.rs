//! 从资源管理器加载图片，上传到 GPU 并使用动态渲染绘制。
//! 修改 shader 后使用 `glslc --target-env=vulkan1.3` 重新生成相邻的 SPIR-V。

use std::{error::Error, io::Cursor};

use ash::{Device, vk};
use gpu_allocator::{
    MemoryLocation,
    vulkan::{Allocation, AllocationCreateDesc, AllocationScheme, Allocator, AllocatorCreateDesc},
};
use magatroid::{
    render::pass::{FrameContext, Pass, PassKind},
    resource::{Handle, Image},
};

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

const VERTEX_SHADER: &[u8] = include_bytes!("shaders/texture.vert.spv");
const FRAGMENT_SHADER: &[u8] = include_bytes!("shaders/texture.frag.spv");

pub struct TexturePass {
    // 管线先于纹理和 descriptor set layout 销毁。
    pipeline: Option<Pipeline>,
    texture: Option<Texture>,
    image: Handle<Image>,
}

impl TexturePass {
    pub fn new(image: Handle<Image>) -> Self {
        Self {
            pipeline: None,
            texture: None,
            image,
        }
    }
}

impl Pass for TexturePass {
    fn name(&self) -> &'static str {
        "texture"
    }

    fn kind(&self) -> PassKind {
        PassKind::Render {
            load: vk::AttachmentLoadOp::LOAD,
            clear_color: [0.0; 4],
        }
    }

    fn execute(&mut self, ctx: &mut FrameContext<'_>) {
        let texture = self.texture.get_or_insert_with(|| {
            Texture::new(ctx, &self.image).unwrap_or_else(|error| panic!("纹理初始化失败：{error}"))
        });
        let pipeline = self.pipeline.get_or_insert_with(|| {
            Pipeline::new(ctx.device, ctx.color_format, texture.descriptor_layout)
                .unwrap_or_else(|error| panic!("纹理管线初始化失败：{error}"))
        });
        // 按图片宽高比居中显示，窗口改变尺寸时不拉伸图片。
        let scale = (ctx.extent.width as f32 / self.image.width() as f32)
            .min(ctx.extent.height as f32 / self.image.height() as f32);
        let width = self.image.width() as f32 * scale;
        let height = self.image.height() as f32 * scale;
        let viewport = vk::Viewport {
            x: (ctx.extent.width as f32 - width) * 0.5,
            y: (ctx.extent.height as f32 - height) * 0.5,
            width,
            height,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let scissor = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: ctx.extent,
        };
        // SAFETY: 当前命令缓冲正在动态渲染中录制；管线、描述符和纹理
        // 在帧执行完成之前保持有效，viewport/scissor 均在附件范围内。
        unsafe {
            ctx.device.cmd_bind_pipeline(
                ctx.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                pipeline.pipeline,
            );
            ctx.device.cmd_bind_descriptor_sets(
                ctx.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                pipeline.layout,
                0,
                &[texture.descriptor_set],
                &[],
            );
            ctx.device
                .cmd_set_viewport(ctx.command_buffer, 0, &[viewport]);
            ctx.device
                .cmd_set_scissor(ctx.command_buffer, 0, &[scissor]);
            ctx.device.cmd_draw(ctx.command_buffer, 6, 1, 0, 0);
        }
    }

    fn on_resize(&mut self, _extent: vk::Extent2D, format: vk::Format) {
        // 渲染器在回调前等待设备空闲；仅附件格式改变时需要重建管线。
        if self
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| pipeline.format != format)
        {
            self.pipeline = None;
        }
    }
}

/// 所有句柄一创建就归此对象持有；初始化中途失败时 Drop 同样清理。
struct Texture {
    device: Device,
    allocator: Allocator,
    image: vk::Image,
    image_memory: Option<Allocation>,
    view: vk::ImageView,
    sampler: vk::Sampler,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    staging: vk::Buffer,
    staging_memory: Option<Allocation>,
    upload_pool: vk::CommandPool,
    upload_fence: vk::Fence,
    upload_submitted: bool,
}

impl Texture {
    fn new(ctx: &FrameContext<'_>, image: &Image) -> Result<Self> {
        let allocator = Allocator::new(&AllocatorCreateDesc {
            instance: ctx.instance.clone(),
            device: ctx.device.clone(),
            physical_device: ctx.physical_device,
            debug_settings: Default::default(),
            buffer_device_address: false,
            allocation_sizes: Default::default(),
        })?;
        let mut texture = Self {
            device: ctx.device.clone(),
            allocator,
            image: vk::Image::null(),
            image_memory: None,
            view: vk::ImageView::null(),
            sampler: vk::Sampler::null(),
            descriptor_layout: vk::DescriptorSetLayout::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            descriptor_set: vk::DescriptorSet::null(),
            staging: vk::Buffer::null(),
            staging_memory: None,
            upload_pool: vk::CommandPool::null(),
            upload_fence: vk::Fence::null(),
            upload_submitted: false,
        };
        texture.initialize(ctx, image)?;
        Ok(texture)
    }

    fn initialize(&mut self, ctx: &FrameContext<'_>, source: &Image) -> Result<()> {
        let extent = vk::Extent3D {
            width: source.width(),
            height: source.height(),
            depth: 1,
        };
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(0)
            .level_count(1)
            .base_array_layer(0)
            .layer_count(1);
        // SAFETY: 所有 Vulkan 对象均属于 ctx 的存活设备，创建后立即记入 self；
        // 分配内存在销毁绑定对象后释放，上传前 CPU 独占 staging 内存。
        unsafe {
            self.image = self.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_SRGB)
                    .extent(extent)
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?;
            let requirements = self.device.get_image_memory_requirements(self.image);
            self.image_memory = Some(self.allocator.allocate(&AllocationCreateDesc {
                name: "纹理图像",
                requirements,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::DedicatedImage(self.image),
            })?);
            let allocation = self.image_memory.as_ref().expect("图像内存已分配");
            self.device
                .bind_image_memory(self.image, allocation.memory(), allocation.offset())?;

            self.staging = self.device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(source.pixels().len() as u64)
                    .usage(vk::BufferUsageFlags::TRANSFER_SRC)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let requirements = self.device.get_buffer_memory_requirements(self.staging);
            // 独立分配使非一致内存的刷新范围可以安全覆盖整个 VkDeviceMemory。
            self.staging_memory = Some(self.allocator.allocate(&AllocationCreateDesc {
                name: "纹理上传缓冲",
                requirements,
                location: MemoryLocation::CpuToGpu,
                linear: true,
                allocation_scheme: AllocationScheme::DedicatedBuffer(self.staging),
            })?);
            let allocation = self.staging_memory.as_mut().expect("暂存内存已分配");
            self.device.bind_buffer_memory(
                self.staging,
                allocation.memory(),
                allocation.offset(),
            )?;
            let mapped = allocation.mapped_slice_mut().ok_or("暂存内存不可映射")?;
            mapped[..source.pixels().len()].copy_from_slice(source.pixels());
            if !allocation
                .memory_properties()
                .contains(vk::MemoryPropertyFlags::HOST_COHERENT)
            {
                let range = vk::MappedMemoryRange::default()
                    .memory(allocation.memory())
                    .offset(0)
                    .size(vk::WHOLE_SIZE);
                self.device.flush_mapped_memory_ranges(&[range])?;
            }

            self.upload_pool = self.device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(ctx.graphics_queue_family_index)
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                None,
            )?;
            let command = self.device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(self.upload_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            self.device.begin_command_buffer(
                command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let to_transfer = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.image)
                .subresource_range(range)
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
            self.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_transfer],
            );
            let region = vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                )
                .image_extent(extent);
            self.device.cmd_copy_buffer_to_image(
                command,
                self.staging,
                self.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[region],
            );
            let to_sample = vk::ImageMemoryBarrier::default()
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.image)
                .subresource_range(range)
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);
            self.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_sample],
            );
            self.device.end_command_buffer(command)?;
            self.upload_fence = self
                .device
                .create_fence(&vk::FenceCreateInfo::default(), None)?;
            let commands = [command];
            let submit = vk::SubmitInfo::default().command_buffers(&commands);
            self.device
                .queue_submit(ctx.graphics_queue, &[submit], self.upload_fence)?;
            self.upload_submitted = true;
            self.device
                .wait_for_fences(&[self.upload_fence], true, u64::MAX)?;
            self.upload_submitted = false;
            self.release_upload();

            self.view = self.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(self.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_SRGB)
                    .subresource_range(range),
                None,
            )?;
            self.sampler = self.device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .max_lod(0.0),
                None,
            )?;
            let binding = vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT);
            self.descriptor_layout = self.device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&[binding]),
                None,
            )?;
            let size = vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1);
            self.descriptor_pool = self.device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&[size]),
                None,
            )?;
            self.descriptor_set = self.device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.descriptor_pool)
                    .set_layouts(&[self.descriptor_layout]),
            )?[0];
            let image_info = vk::DescriptorImageInfo::default()
                .sampler(self.sampler)
                .image_view(self.view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.descriptor_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(std::slice::from_ref(&image_info));
            self.device.update_descriptor_sets(&[write], &[]);
        }
        Ok(())
    }

    fn release_upload(&mut self) {
        // SAFETY: 调用者保证上传提交已完成或从未提交；销毁 buffer 后才释放绑定内存。
        unsafe {
            self.device.destroy_fence(self.upload_fence, None);
            self.upload_fence = vk::Fence::null();
            self.device.destroy_command_pool(self.upload_pool, None);
            self.upload_pool = vk::CommandPool::null();
            self.device.destroy_buffer(self.staging, None);
            self.staging = vk::Buffer::null();
        }
        if let Some(allocation) = self.staging_memory.take() {
            if let Err(error) = self.allocator.free(allocation) {
                eprintln!("释放暂存内存失败：{error}");
            }
        }
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        // SAFETY: 正常销毁时渲染器已等待设备空闲；若上传等待失败，
        // 在销毁上传命令池和图像前先尝试等待设备空闲（设备丢失时亦可清理）。
        unsafe {
            if self.upload_submitted {
                let _ = self.device.device_wait_idle();
            }
            self.device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            self.device
                .destroy_descriptor_set_layout(self.descriptor_layout, None);
            self.device.destroy_sampler(self.sampler, None);
            self.device.destroy_image_view(self.view, None);
            self.device.destroy_image(self.image, None);
        }
        self.release_upload();
        if let Some(allocation) = self.image_memory.take() {
            if let Err(error) = self.allocator.free(allocation) {
                eprintln!("释放图像内存失败：{error}");
            }
        }
    }
}

/// 初始化时以空句柄构造，保证 shader 或管线创建失败也能清理。
struct Pipeline {
    device: Device,
    format: vk::Format,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    vertex: vk::ShaderModule,
    fragment: vk::ShaderModule,
}

impl Pipeline {
    fn new(
        device: &Device,
        format: vk::Format,
        descriptor_layout: vk::DescriptorSetLayout,
    ) -> Result<Self> {
        let vertex_code = ash::util::read_spv(&mut Cursor::new(VERTEX_SHADER))?;
        let fragment_code = ash::util::read_spv(&mut Cursor::new(FRAGMENT_SHADER))?;
        let mut result = Self {
            device: device.clone(),
            format,
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            vertex: vk::ShaderModule::null(),
            fragment: vk::ShaderModule::null(),
        };
        // SAFETY: 所有创建对象都由 result 持有，失败时由 Drop 释放；shader、
        // descriptor layout 和动态渲染格式与管线使用的接口一致。
        unsafe {
            result.vertex = device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&vertex_code),
                None,
            )?;
            result.fragment = device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&fragment_code),
                None,
            )?;
            result.layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&[descriptor_layout]),
                None,
            )?;
            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(result.vertex)
                    .name(c"main"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(result.fragment)
                    .name(c"main"),
            ];
            let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
            let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let viewport = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);
            let raster = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.0);
            let multisample = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(vk::ColorComponentFlags::RGBA);
            let blend = vk::PipelineColorBlendStateCreateInfo::default()
                .attachments(std::slice::from_ref(&attachment));
            let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
            let formats = [format];
            let mut rendering =
                vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&vertex_input)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .rasterization_state(&raster)
                .multisample_state(&multisample)
                .color_blend_state(&blend)
                .dynamic_state(&dynamic)
                .layout(result.layout)
                .push_next(&mut rendering);
            result.pipeline =
                match device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) {
                    Ok(pipelines) => pipelines[0],
                    Err((pipelines, error)) => {
                        for pipeline in pipelines {
                            device.destroy_pipeline(pipeline, None);
                        }
                        return Err(error.into());
                    }
                };
        }
        Ok(result)
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // SAFETY: 渲染器在销毁 pass 或 resize 回调之前等待设备空闲。
        unsafe {
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device.destroy_shader_module(self.fragment, None);
            self.device.destroy_shader_module(self.vertex, None);
        }
    }
}
