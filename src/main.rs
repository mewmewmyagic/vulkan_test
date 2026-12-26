mod context;
use context::VkContext;
use context::Swapchain;

mod camera;
use camera::Camera;
use egui::Key;

use std::collections::HashSet;
use std::error::Error;
use std::path::Path;
use std::fs;
use std::io::Cursor;
use std::mem::offset_of;
use std::time;

use glam::{Vec2, Vec3};

use ash::{khr, vk, Device};

use winit::application::ApplicationHandler;
use winit::dpi;
use winit::event::{KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle
};
use winit::window::{Window, WindowId};
use winit::event::{ElementState};
use winit::keyboard::{KeyCode, PhysicalKey};

static mut wire_frame_mode: bool = false;

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

const MAX_FRAMES_IN_FLIGHT: usize = 2;
const BG_COLOR: [u8; 3] = [10, 52, 99];

const VERTICES: [Vertex; 8] = [
    Vertex { pos: Vec3::new( -0.5, -0.5, 0.0), color: Vec3::new(1.0, 0.0, 0.0) },
    Vertex { pos: Vec3::new( 0.5,  -0.5, 0.0), color: Vec3::new(0.0, 1.0, 0.0) },
    Vertex { pos: Vec3::new( 0.5, 0.5, 0.0), color: Vec3::new(0.0, 0.0, 1.0) },
    Vertex { pos: Vec3::new(-0.5,  0.5, 0.0), color: Vec3::new(0.0, 0.0, 0.0) },
    Vertex { pos: Vec3::new( -0.5, -0.5, 1.0), color: Vec3::new(1.0, 0.0, 0.0) },
    Vertex { pos: Vec3::new( 0.5,  -0.5, 1.0), color: Vec3::new(0.0, 1.0, 0.0) },
    Vertex { pos: Vec3::new( 0.5, 0.5, 1.0), color: Vec3::new(0.0, 0.0, 1.0) },
    Vertex { pos: Vec3::new(-0.5,  0.5, 1.0), color: Vec3::new(0.0, 0.0, 0.0) },
];

const INDICES: [u16; 36] = [
    // Front (z = 0)
    0, 1, 2,
    2, 3, 0,

    // Back (z = 0.5)
    4, 6, 5,
    6, 4, 7,

    // Bottom (y = -0.5)
    0, 4, 5,
    5, 1, 0,

    // Top (y = 0.5)
    3, 2, 6,
    6, 7, 3,

    // Left (x = -0.5)
    0, 3, 7,
    7, 4, 0,

    // Right (x = 0.5)
    1, 5, 6,
    6, 2, 1,
];

struct GraphicsPipeline
{
    device: Device,
    descriptor_set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl GraphicsPipeline
{
    fn new(device: &Device, color_format: vk::Format, shader_path: impl AsRef<Path>) -> Result<Self, Box<dyn Error>>
    {
        let shader_code = read_spirv(shader_path)?;
        let module = unsafe { device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&shader_code), None)? };

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(module)
                .name(c"vertMain"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(module)
                .name(c"fragMain"),
        ];

        let binding_descriptions = [Vertex::get_binding_description()];
        let attribute_descriptions = Vertex::get_attribute_descriptions();
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);

        let viewport_state = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::BACK)
            .front_face(vk::FrontFace::CLOCKWISE)
            .depth_bias_enable(false)
            .line_width(1.0);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1)
            .sample_shading_enable(false);

        let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .logic_op(vk::LogicOp::COPY)
            .attachments(&blend_attachments);

        let ubo_layout_binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX)];
        let ubo_layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&ubo_layout_binding);
        let ubo_set_layout = [unsafe {device.create_descriptor_set_layout(&ubo_layout_info, None)?}];

        let pipeline_layout_info = vk::PipelineLayoutCreateInfo::default().set_layouts(&ubo_set_layout);
        let layout = unsafe { device.create_pipeline_layout(&pipeline_layout_info, None)? };

        // Dynamic rendering: no render pass, the attachment formats go here instead.
        let color_formats = [color_format];
        let mut rendering_info = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&color_formats);

        let create_info = vk::GraphicsPipelineCreateInfo::default()
            .push_next(&mut rendering_info)
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state)
            .layout(layout)
            .render_pass(vk::RenderPass::null());

        let result = unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[create_info], None) };

        // The module is only needed while the pipeline is being created.
        unsafe { device.destroy_shader_module(module, None) };

        match result
        {
            Ok(pipelines) => Ok(Self { device: device.clone(), descriptor_set_layout: ubo_set_layout[0], layout, pipeline: pipelines[0] }),
            Err((_, err)) =>
            {
                unsafe { device.destroy_pipeline_layout(layout, None) };
                Err(err.into())
            }
        }
    }
}

impl Drop for GraphicsPipeline
{
    fn drop(&mut self)
    {
        unsafe
        {
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
        }
    }
}

struct WireFramePipeline
{
    device: Device,
    descriptor_set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl WireFramePipeline
{
    fn new(device: &Device, color_format: vk::Format, shader_path: impl AsRef<Path>) -> Result<Self, Box<dyn Error>>
    {
        let shader_code = read_spirv(shader_path)?;
        let module = unsafe { device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&shader_code), None)? };

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(module)
                .name(c"vertMain"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(module)
                .name(c"fragMain"),
        ];

        let binding_descriptions = [Vertex::get_binding_description()];
        let attribute_descriptions = Vertex::get_attribute_descriptions();
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);

        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);

        let viewport_state = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);

        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::LINE)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::CLOCKWISE)
            .depth_bias_enable(false)
            .line_width(1.0);

        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1)
            .sample_shading_enable(false);

        let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .logic_op(vk::LogicOp::COPY)
            .attachments(&blend_attachments);

        let ubo_layout_binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX)];
        let ubo_layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&ubo_layout_binding);
        let ubo_set_layout = [unsafe {device.create_descriptor_set_layout(&ubo_layout_info, None)?}];

        let pipeline_layout_info = vk::PipelineLayoutCreateInfo::default().set_layouts(&ubo_set_layout);
        let layout = unsafe { device.create_pipeline_layout(&pipeline_layout_info, None)? };

        // Dynamic rendering: no render pass, the attachment formats go here instead.
        let color_formats = [color_format];
        let mut rendering_info = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&color_formats);

        let create_info = vk::GraphicsPipelineCreateInfo::default()
            .push_next(&mut rendering_info)
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state)
            .rasterization_state(&rasterizer)
            .multisample_state(&multisampling)
            .color_blend_state(&color_blending)
            .dynamic_state(&dynamic_state)
            .layout(layout)
            .render_pass(vk::RenderPass::null());

        let result = unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[create_info], None) };

        // The module is only needed while the pipeline is being created.
        unsafe { device.destroy_shader_module(module, None) };

        match result
        {
            Ok(pipelines) => Ok(Self { device: device.clone(), descriptor_set_layout: ubo_set_layout[0], layout, pipeline: pipelines[0] }),
            Err((_, err)) =>
            {
                unsafe { device.destroy_pipeline_layout(layout, None) };
                Err(err.into())
            }
        }
    }
}

impl Drop for WireFramePipeline
{
    fn drop(&mut self)
    {
        unsafe
        {
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
        }
    }
}


struct Frames
{
    device: Device,
    command_pool: vk::CommandPool,
    command_buffers: Vec<vk::CommandBuffer>,  
    present_complete: Vec<vk::Semaphore>,     
    in_flight: Vec<vk::Fence>,                 
    current: usize,
}

impl Frames
{
    fn new(device: &Device, queue_family: u32) -> Result<Self, vk::Result>
    {
        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(queue_family);

        let command_pool = unsafe { device.create_command_pool(&pool_info, None)? };

        // Same trick as Swapchain: once the struct exists, Drop handles partial failure.
        let mut frames = Self {
            device: device.clone(),
            command_pool,
            command_buffers: Vec::new(),
            present_complete: Vec::new(),
            in_flight: Vec::new(),
            current: 0,
        };

        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(MAX_FRAMES_IN_FLIGHT as u32);
        frames.command_buffers = unsafe { device.allocate_command_buffers(&alloc_info)? };

        let semaphore_info = vk::SemaphoreCreateInfo::default();
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        for _ in 0..MAX_FRAMES_IN_FLIGHT
        {
            let semaphore = unsafe { device.create_semaphore(&semaphore_info, None)? };
            frames.present_complete.push(semaphore);

            let fence = unsafe { device.create_fence(&fence_info, None)? };
            frames.in_flight.push(fence);
        }

        return Ok(frames);
    }
}

impl Drop for Frames
{
    fn drop(&mut self)
    {
        unsafe
        {
            for &s in &self.present_complete
            {
                self.device.destroy_semaphore(s, None);
            }
            for &f in &self.in_flight
            {
                self.device.destroy_fence(f, None);
            }
            self.device.destroy_command_pool(self.command_pool, None); // also frees the command buffers
        }
    }
}


struct GenericBuffer
{
    device: Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    size: vk::DeviceSize,
}

impl GenericBuffer
{
    fn create(context: &VkContext, size: vk::DeviceSize, usage: vk::BufferUsageFlags, mem_flags: vk::MemoryPropertyFlags) -> Result<Self, Box<dyn Error>>
    {
        let device = &context.device;

        let buffer_info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);

        let buffer = unsafe { device.create_buffer(&buffer_info, None)? };

        let mut generic_buffer = Self { device: device.clone(), buffer, memory: vk::DeviceMemory::null(), size };

        let mem_requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
        let memory_type_index = context
            .find_memory_type(mem_requirements.memory_type_bits, mem_flags)
            .ok_or("no suitable memory type")?;

        let alloc_info = vk::MemoryAllocateInfo::default()
            .allocation_size(mem_requirements.size)
            .memory_type_index(memory_type_index);

        generic_buffer.memory = unsafe { device.allocate_memory(&alloc_info, None)? };
        unsafe { device.bind_buffer_memory(buffer, generic_buffer.memory, 0)? };

        return Ok(generic_buffer);
    }

    /// Copies `bytes` to the start of the buffer. Only valid for HOST_VISIBLE memory.
    fn write(&self, bytes: &[u8]) -> Result<(), vk::Result>
    {
        assert!(bytes.len() as vk::DeviceSize <= self.size, "write larger than buffer");

        unsafe {
            let data_staging = self.device.map_memory(self.memory, 0, bytes.len() as vk::DeviceSize, vk::MemoryMapFlags::empty())?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data_staging as *mut u8, bytes.len());
            self.device.unmap_memory(self.memory);
        }

        return Ok(());
    }

    fn copy(device: &Device, command_pool: vk::CommandPool, queue: vk::Queue, src: &GenericBuffer, dst: &GenericBuffer, size: vk::DeviceSize) -> Result<(), vk::Result>
    {
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);

        let cmd = unsafe {device.allocate_command_buffers(&alloc_info)?}[0];

        let result: Result<(), vk::Result> = (|| unsafe {
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device.begin_command_buffer(cmd, &begin_info)?;

            let region = vk::BufferCopy::default().src_offset(0).dst_offset(0).size(size);
            device.cmd_copy_buffer(cmd, src.buffer, dst.buffer, &[region]);

            device.end_command_buffer(cmd)?;

            let command_buffers = [cmd];
            let submit_info = vk::SubmitInfo::default().command_buffers(&command_buffers);
            device.queue_submit(queue, &[submit_info], vk::Fence::null())?;
            device.queue_wait_idle(queue)
        })();

        unsafe { device.free_command_buffers(command_pool, &[cmd]) };
        return result;
    }
}

impl Drop for GenericBuffer
{
    fn drop(&mut self)
    {
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

struct Renderer
{
    start_time: time::Instant,
    descriptor_sets: Vec<vk::DescriptorSet>,
    descriptor_pool: vk::DescriptorPool,
    uniform_buffers: Vec<GenericBuffer>,
    vertex_buffer: GenericBuffer,
    index_buffer: GenericBuffer,
    frames: Frames,
    pipeline: GraphicsPipeline,
    pipeline2: WireFramePipeline,
    swapchain: Swapchain,
    camera: Camera,
    context: VkContext,
}

impl Renderer
{
    fn new(window: &Window) -> Result<Self, Box<dyn Error>>
    {
        let context = VkContext::new(
            window.display_handle()?.as_raw(),
            window.window_handle()?.as_raw(),
        )?;

        let camera = Camera::new();

        let swapchain = Swapchain::new(&context, window, vk::SwapchainKHR::null())?;
        let pipeline = GraphicsPipeline::new(&context.device, swapchain.format, "shaders/slang.spv")?;
        let pipeline2 = WireFramePipeline::new(&context.device, swapchain.format, "shaders/slang.spv")?;
        let frames = Frames::new(&context.device, context.graphics_queue_family)?;

        let vertex_data: &[u8] = bytemuck::cast_slice(&VERTICES);
        let vertex_buffer = Self::create_generic_buffer(&context, frames.command_pool, vertex_data, vk::BufferUsageFlags::VERTEX_BUFFER)?;

        let index_data: &[u8] = bytemuck::cast_slice(&INDICES);
        let index_buffer = Self::create_generic_buffer(&context, frames.command_pool, index_data, vk::BufferUsageFlags::INDEX_BUFFER)?;

        let ubo_size = size_of::<UniformBufferObject>() as vk::DeviceSize;
        let mut uniform_buffers = Vec::new();
        for _ in 0..MAX_FRAMES_IN_FLIGHT
        {
            uniform_buffers.push(GenericBuffer::create(
                &context,
                ubo_size,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?);
        }

        let desc_pool_size = [vk::DescriptorPoolSize::default().ty(vk::DescriptorType::UNIFORM_BUFFER).descriptor_count(MAX_FRAMES_IN_FLIGHT as u32)];
        let desc_pool_info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(MAX_FRAMES_IN_FLIGHT as u32)
            .pool_sizes(&desc_pool_size);
        let descriptor_pool = unsafe { context.device.create_descriptor_pool(&desc_pool_info, None)? };

        let layouts = [pipeline.descriptor_set_layout; MAX_FRAMES_IN_FLIGHT];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(descriptor_pool)
            .set_layouts(&layouts);
        let descriptor_sets = unsafe { context.device.allocate_descriptor_sets(&alloc_info)? };

        for i in 0..MAX_FRAMES_IN_FLIGHT
        {
            let buffer_info = [vk::DescriptorBufferInfo::default()
                .buffer(uniform_buffers[i].buffer)
                .offset(0)
                .range(ubo_size)];

            let write = vk::WriteDescriptorSet::default()
                .dst_set(descriptor_sets[i])
                .dst_binding(0)
                .dst_array_element(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .buffer_info(&buffer_info);

            unsafe { context.device.update_descriptor_sets(&[write], &[]) };
        }

        let start_time = time::Instant::now();

        return Ok(Self { start_time, descriptor_sets, descriptor_pool, uniform_buffers, vertex_buffer, index_buffer, frames, pipeline, pipeline2, swapchain, camera, context });
    }

    fn record_command_buffer(&self, cmd: vk::CommandBuffer, image_index: usize) -> Result<(), vk::Result>
    {
        //fucking boulerplate
        let device = &self.context.device;
        let image = self.swapchain.images[image_index];
        let view = self.swapchain.image_views[image_index];
        let extent = self.swapchain.extent;

        unsafe { device.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default())? };

        // UNDEFINED -> COLOR_ATTACHMENT_OPTIMAL
        Self::transition_image(
            device, cmd, image,
            vk::ImageLayout::UNDEFINED, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            (vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::empty()),
            (vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE),
        );

        //retarded color bullshit that doesnt matter
        let color = normalize_rgb(&BG_COLOR);
        let color_attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: [color[0], color[1], color[2], 1.0] } })];


        //makes the background
        let rendering_info = vk::RenderingInfo::default()
            .render_area(vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent })
            //dont set this shit to not 1 you mongoloid
            .layer_count(1)
            .color_attachments(&color_attachments);

        unsafe
        {
            device.cmd_begin_rendering(cmd, &rendering_info);

            if (!wire_frame_mode)
            {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline.pipeline);
            }
            else
            {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline2.pipeline);
            }

            device.cmd_bind_vertex_buffers(cmd, 0, &[self.vertex_buffer.buffer], &[0]);
            device.cmd_bind_index_buffer(cmd, self.index_buffer.buffer, 0, vk::IndexType::UINT16);

            device.cmd_set_viewport(cmd, 0, &[vk::Viewport {
                x: 0.0,
                y: extent.height as f32,
                width: extent.width as f32,
                height: -(extent.height as f32),
                min_depth: 0.0,
                max_depth: 1.0,
            }]);
            device.cmd_set_scissor(cmd, 0, &[vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent }]);

            device.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline.layout, 0, &[self.descriptor_sets[self.frames.current]], &[]);
            device.cmd_draw_indexed(cmd, INDICES.len() as u32, 1, 0, 0, 0);

            device.cmd_end_rendering(cmd);

            // COLOR_ATTACHMENT_OPTIMAL -> PRESENT_SRC_KHR
            Self::transition_image(
                device, cmd, image,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::ImageLayout::PRESENT_SRC_KHR,
                (vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE),
                (vk::PipelineStageFlags2::BOTTOM_OF_PIPE, vk::AccessFlags2::empty()),
            );
        }

        return unsafe { device.end_command_buffer(cmd) };
    }

    fn draw_frame(&mut self) -> Result<(), Box<dyn Error>>
    {
        let device = &self.context.device;
        let queue = self.context.graphics_queue;
        let frame = self.frames.current;

        let fence = self.frames.in_flight[frame];
        let image_available = self.frames.present_complete[frame];
        let cmd = self.frames.command_buffers[frame];

        let image_index: u32 = unsafe
        {
            // Wait until the GPU is done with the last use of this frame's resources.
            device.wait_for_fences(&[fence], true, u64::MAX)?;

            let (image_index, _suboptimal) = self.swapchain.loader.acquire_next_image(
                self.swapchain.handle, u64::MAX, image_available, vk::Fence::null())?;

            // Only reset the fence once we know we're actually going to submit.
            device.reset_fences(&[fence])?;
            device.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())?;

            image_index
        };

        self.record_command_buffer(cmd, image_index as usize)?;

        let render_finished = self.swapchain.render_finished[image_index as usize];
        let wait_semaphores = [image_available];
        let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let command_buffers = [cmd];
        let signal_semaphores = [render_finished];

        let time = self.start_time.elapsed().as_secs_f32();
        //creates ubo
        let ubo = UniformBufferObject
        {
            model: glam::Mat4::from_rotation_z(time * 90f32.to_radians()),
            view: self.camera.get_view_matrix(),
            proj: glam::camera::rh::proj::directx::perspective(
                45f32.to_radians(),
                self.swapchain.extent.width as f32 / self.swapchain.extent.height as f32,
                0.1,
                100.0,
            ),
        };
        //copies ubo into our ubo
        self.uniform_buffers[frame].write(bytemuck::bytes_of(&ubo))?;

        let submit_info = vk::SubmitInfo::default()
            .wait_semaphores(&wait_semaphores)
            .wait_dst_stage_mask(&wait_stages)
            .command_buffers(&command_buffers)
            .signal_semaphores(&signal_semaphores);

        let swapchains = [self.swapchain.handle];
        let image_indices = [image_index];
        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal_semaphores)
            .swapchains(&swapchains)
            .image_indices(&image_indices);

        unsafe
        {
            device.queue_submit(queue, &[submit_info], fence)?;
            self.swapchain.loader.queue_present(queue, &present_info)?;
        }

        self.frames.current = (frame + 1) % MAX_FRAMES_IN_FLIGHT;
        return Ok(());
    }

    //creates the staging buffer and copies it into the one used in the gpu or something
    fn create_generic_buffer(context: &VkContext, command_pool: vk::CommandPool, bytes: &[u8], usage_flag: vk::BufferUsageFlags) -> Result<GenericBuffer, Box<dyn Error>>
    {
        let size = bytes.len() as vk::DeviceSize;

        let staging = GenericBuffer::create(
            context,
            size,
            vk::BufferUsageFlags::TRANSFER_SRC,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        staging.write(bytes)?;

        let buffer = GenericBuffer::create(
            context,
            size,
            usage_flag | vk::BufferUsageFlags::TRANSFER_DST,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;

        GenericBuffer::copy(
            &context.device,
            command_pool,
            context.graphics_queue,
            &staging,
            &buffer,
            size,
        )?;

        return Ok(buffer);

    }

    fn transition_image(
        device: &Device,
        cmd: vk::CommandBuffer,
        image: vk::Image,
        old_layout: vk::ImageLayout,
        new_layout: vk::ImageLayout,
        (src_stage, src_access): (vk::PipelineStageFlags2, vk::AccessFlags2),
        (dst_stage, dst_access): (vk::PipelineStageFlags2, vk::AccessFlags2),
    )
    {
        let barriers = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(src_stage)
            .src_access_mask(src_access)
            .dst_stage_mask(dst_stage)
            .dst_access_mask(dst_access)
            .old_layout(old_layout)
            .new_layout(new_layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            })];

        let dependency_info = vk::DependencyInfo::default().image_memory_barriers(&barriers);
        unsafe { device.cmd_pipeline_barrier2(cmd, &dependency_info) };
    }

    fn recreate_swapchain(&mut self, window: &Window) -> Result<(), Box<dyn Error>>
    {
        let size = window.inner_size();
        if size.height == 0 || size.width == 0
        {
            return Ok(());
        }

        unsafe { self.context.device.device_wait_idle()? };

        self.swapchain = Swapchain::new(&self.context, window, self.swapchain.handle)?;
        return Ok(());
    }
}

impl Drop for Renderer
{
    fn drop(&mut self)
    {
        unsafe 
        { 
            self.context.device.device_wait_idle().ok();
            self.context.device.destroy_descriptor_pool(self.descriptor_pool, None);
        };
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct UniformBufferObject
{
    model: glam::Mat4,
    view: glam::Mat4,
    proj: glam::Mat4
}


#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex
{
    pos: glam::Vec3,
    color: glam::Vec3
}

impl Vertex
{
    fn get_binding_description() -> vk::VertexInputBindingDescription
    {
        return vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(size_of::<Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX);
    }

    fn get_attribute_descriptions() -> [vk::VertexInputAttributeDescription; 2]
    {
        return
        [
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(offset_of!(Vertex, pos) as u32),

            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(1)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(offset_of!(Vertex, color) as u32),
        ]
    }
}

fn read_spirv(path: impl AsRef<Path>) -> Result<Vec<u32>, Box<dyn Error>>
{
    let path = path.as_ref();
    let bytes = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    return ash::util::read_spv(&mut Cursor::new(bytes))
        .map_err(|e| format!("invalid SPIR-V in {}: {e}", path.display()).into());
}

fn normalize_rgb(val: &[u8; 3]) -> [f32; 3]
{
    let val = *val;
    return val.map(|x| x as f32 / 255.0);
}


struct App
{
    renderer: Option<Renderer>,
    window: Option<Window>,
    keys: HashSet<KeyCode>,
    last_frame: time::Instant
}

impl ApplicationHandler for App
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop)
    {
        if self.renderer.is_none()
        {
            let window = event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Hello Triangle")
                        .with_inner_size(dpi::LogicalSize::new(WIDTH, HEIGHT)))
                .unwrap();

            let renderer = Renderer::new(&window).unwrap();
            window.request_redraw();

            self.window = Some(window);
            self.renderer = Some(renderer);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent)
    {
        match event
        {
            WindowEvent::CloseRequested =>
            {
                println!("The close button was pressed; stopping");
                event_loop.exit();
            },
            WindowEvent::RedrawRequested =>
            {
                let dt = self.last_frame.elapsed().as_secs_f32();
                self.last_frame = time::Instant::now();

                if let (Some(renderer), Some(window)) = (&mut self.renderer, &self.window)
                {
                    for (key) in [KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD]
                    {
                        if self.keys.contains(&key)
                        {
                            renderer.camera.process_keyboard(key, dt);
                        }
                    }

                    if let Err(e) = renderer.draw_frame()
                    {
                        eprintln!("draw_frame failed: {e}");
                        event_loop.exit();
                        return;
                    }

                    window.request_redraw();
                }
            },
            WindowEvent::KeyboardInput { event: KeyEvent { physical_key: PhysicalKey::Code(code), state, repeat, .. }, .. } =>
            {
                if state == ElementState::Pressed
                {
                    self.keys.insert(code);

                    if code == KeyCode::Space && !repeat
                    {
                        unsafe { wire_frame_mode = !wire_frame_mode };
                    }
                }
                else
                {
                    self.keys.remove(&code);
                }
            }
            WindowEvent::Resized(_) =>
            {
                if let (Some(renderer), Some(window)) = (&mut self.renderer, &self.window)
                {
                    if let Err(e) = renderer.recreate_swapchain(window)
                    {
                        eprintln!("swapchain recreation failed: {e}");
                        event_loop.exit();
                    }
                }
            },
            _ => (),
        }
    }
}

fn main() -> Result<(), Box<dyn Error>>
{
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { renderer: None, window: None, keys: HashSet::new(), last_frame: time::Instant::now()};
    event_loop.run_app(&mut app)?;

    return Ok(())
}