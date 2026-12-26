use std::error::Error;
use std::ffi::{c_char, c_void, CStr};

use ash::{ext::debug_utils, khr, vk, Device, Entry, Instance};

use winit::raw_window_handle::{
    RawDisplayHandle, RawWindowHandle,
};
use winit::window::{Window};

const ENABLE_VALIDATION_LAYERS: bool = cfg!(debug_assertions);
const VALIDATION_LAYERS: [&CStr; 1] = [c"VK_LAYER_KHRONOS_validation"];
const REQUIRED_DEVICE_EXTENSIONS: [&CStr; 1] = [khr::swapchain::NAME];


pub struct VkContext
{
    _entry: Entry,
    debug_messenger: Option<(debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    pub instance: Instance,
    pub surface_loader: khr::surface::Instance,
    pub surface: vk::SurfaceKHR,
    pub physical_device: vk::PhysicalDevice,
    pub device: Device,
    pub graphics_queue: vk::Queue,
    pub graphics_queue_family: u32,
}

impl VkContext
{
    pub fn new(display_handle: RawDisplayHandle, window_handle: RawWindowHandle) -> Result<Self, Box<dyn Error>>
    {
        let entry = unsafe { Entry::load()? };
        let instance = Self::create_instance(&entry, display_handle)?;
        let debug_messenger = Self::setup_debug_messenger(&entry, &instance)?;

        let surface = unsafe { ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)? };
        let surface_loader = khr::surface::Instance::new(&entry, &instance);

        let (physical_device, graphics_queue_family) = Self::pick_physical_device(&instance, surface, &surface_loader)?;
        let (device, graphics_queue) = Self::create_logical_device(&instance, physical_device, graphics_queue_family)?;

        return Ok(Self
            {
                _entry: entry,
                instance,
                debug_messenger,
                surface_loader,
                surface,
                physical_device,
                device,
                graphics_queue,
                graphics_queue_family,
            });
    }

    /// Index of the first memory type allowed by `type_filter` that has all of `properties`.
    pub fn find_memory_type(&self, type_filter: u32, properties: vk::MemoryPropertyFlags) -> Option<u32>
    {
        let mem_props = unsafe { self.instance.get_physical_device_memory_properties(self.physical_device) };

        return (0..mem_props.memory_type_count).find(|&i| {
            (type_filter & (1 << i)) != 0
                && mem_props.memory_types[i as usize].property_flags.contains(properties)
        });
    }

    fn create_instance(entry: &Entry, display_handle: RawDisplayHandle) -> Result<Instance, Box<dyn Error>>
    {
        let app_info = vk::ApplicationInfo::default()
            .application_name(c"Hello Triangle")
            .application_version(vk::make_api_version(0, 1, 0, 0))
            .engine_name(c"No engine")
            .engine_version(vk::make_api_version(0, 1, 0, 0))
            .api_version(vk::API_VERSION_1_3);

        let required_extensions = ash_window::enumerate_required_extensions(display_handle)?;
        let extension_properties = unsafe { entry.enumerate_instance_extension_properties(None)? };
        for &required in required_extensions
        {
            let required = unsafe { CStr::from_ptr(required) };
            let supported = extension_properties
                .iter()
                .any(|p| p.extension_name_as_c_str().is_ok_and(|name| name == required));

            if !supported
            {
                return Err(format!("Required extension not supported: {required:?}").into());
            }
        }

        let required_layers: &[&CStr] = if ENABLE_VALIDATION_LAYERS { &VALIDATION_LAYERS } else { &[] };
        let layer_properties = unsafe { entry.enumerate_instance_layer_properties()? };
        for &required in required_layers
        {
            let supported = layer_properties
                .iter()
                .any(|p| p.layer_name_as_c_str().is_ok_and(|name| name == required));

            if !supported
            {
                return Err(format!("Required layer not supported: {required:?}").into());
            }
        }
        let layer_ptrs: Vec<*const c_char> = required_layers.iter().map(|l| l.as_ptr()).collect();

        let mut extension_ptrs: Vec<*const c_char> = required_extensions.to_vec();
        if ENABLE_VALIDATION_LAYERS
        {
            extension_ptrs.push(debug_utils::NAME.as_ptr());
        }

        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_layer_names(&layer_ptrs)
            .enabled_extension_names(&extension_ptrs);

        return Ok(unsafe { entry.create_instance(&create_info, None)? });
    }

    fn setup_debug_messenger(entry: &Entry, instance: &Instance) -> Result<Option<(debug_utils::Instance, vk::DebugUtilsMessengerEXT)>, vk::Result>
    {
        if !ENABLE_VALIDATION_LAYERS
        {
            return Ok(None);
        }

        let create_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                    | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION,
            )
            .pfn_user_callback(Some(debug_callback));

        let loader = debug_utils::Instance::new(entry, instance);
        let messenger = unsafe { loader.create_debug_utils_messenger(&create_info, None)? };

        return Ok(Some((loader, messenger)));
    }

    /// Index of the first queue family that supports both graphics and presentation to `surface`.
    fn find_queue_family(instance: &Instance, surface: vk::SurfaceKHR, surface_loader: &khr::surface::Instance, physical_device: vk::PhysicalDevice) -> Option<u32>
    {
        return unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
            .iter()
            .enumerate()
            .find(|(index, family)| {
                family.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && unsafe { surface_loader.get_physical_device_surface_support(physical_device, *index as u32, surface) }.unwrap_or(false)
            })
            .map(|(index, _)| index as u32);
    }

    fn is_device_suitable(instance: &Instance, surface: vk::SurfaceKHR, surface_loader: &khr::surface::Instance, physical_device: vk::PhysicalDevice) -> bool
    {
        let supports_1_3 = unsafe { instance.get_physical_device_properties(physical_device) }.api_version >= vk::API_VERSION_1_3;

        let supports_graphics_and_present = Self::find_queue_family(instance, surface, surface_loader, physical_device).is_some();

        let available = unsafe { instance.enumerate_device_extension_properties(physical_device) }.unwrap_or_default();
        let supports_extensions = REQUIRED_DEVICE_EXTENSIONS.iter().all(|&req| {
            available
                .iter()
                .any(|p| p.extension_name_as_c_str().is_ok_and(|name| name == req))
        });

        let mut f11 = vk::PhysicalDeviceVulkan11Features::default();
        let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut eds = vk::PhysicalDeviceExtendedDynamicStateFeaturesEXT::default();
        let mut f2 = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut f11)
            .push_next(&mut f13)
            .push_next(&mut eds);

        unsafe { instance.get_physical_device_features2(physical_device, &mut f2) };

        let supports_features = f11.shader_draw_parameters == vk::TRUE
            && f13.dynamic_rendering == vk::TRUE
            && f13.synchronization2 == vk::TRUE
            && eds.extended_dynamic_state == vk::TRUE;

        return supports_1_3 && supports_graphics_and_present && supports_extensions && supports_features;
    }

    fn pick_physical_device(instance: &Instance, surface: vk::SurfaceKHR, surface_loader: &khr::surface::Instance) -> Result<(vk::PhysicalDevice, u32), Box<dyn Error>>
    {
        return unsafe { instance.enumerate_physical_devices()? }
            .into_iter()
            .find_map(
                |pd|
                {
                    if !Self::is_device_suitable(instance, surface, surface_loader, pd)
                    {
                        return None;
                    }
                    let family = Self::find_queue_family(instance, surface, surface_loader, pd)?;
                    return Some((pd, family));
                })
            .ok_or_else(|| "No suitable GPU found (needs Vulkan 1.3, graphics queue, swapchain, and the required features)".into());
    }

    fn create_logical_device(instance: &Instance, physical_device: vk::PhysicalDevice, queue_family: u32) -> Result<(Device, vk::Queue), vk::Result>
    {
        let core_features = vk::PhysicalDeviceFeatures::default().fill_mode_non_solid(true);
        let mut vulkan11_features = vk::PhysicalDeviceVulkan11Features::default().shader_draw_parameters(true);
        let mut vulkan13_features = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let mut extended_dynamic_state_features = vk::PhysicalDeviceExtendedDynamicStateFeaturesEXT::default().extended_dynamic_state(true);

        let mut features2 = vk::PhysicalDeviceFeatures2::default()
            .features(core_features)
            .push_next(&mut vulkan11_features)
            .push_next(&mut vulkan13_features)
            .push_next(&mut extended_dynamic_state_features);

        let queue_priority = [0.5 as f32];
        let queue_create_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&queue_priority)];

        let extension_names: Vec<*const c_char> = REQUIRED_DEVICE_EXTENSIONS.iter().map(|e| e.as_ptr()).collect();

        let device_create_info = vk::DeviceCreateInfo::default()
            .push_next(&mut features2)
            .queue_create_infos(&queue_create_infos)
            .enabled_extension_names(&extension_names);

        let device = unsafe { instance.create_device(physical_device, &device_create_info, None)? };
        let graphics_queue = unsafe { device.get_device_queue(queue_family, 0) };

        return Ok((device, graphics_queue));
    }
}

impl Drop for VkContext
{
    fn drop(&mut self)
    {
        unsafe
        {
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            if let Some((loader, messenger)) = self.debug_messenger.take()
            {
                loader.destroy_debug_utils_messenger(messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

unsafe extern "system"
fn debug_callback(severity: vk::DebugUtilsMessageSeverityFlagsEXT, msg_type: vk::DebugUtilsMessageTypeFlagsEXT, p_callback_data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>, _p_user_data: *mut c_void) -> vk::Bool32
{
    if severity == vk::DebugUtilsMessageSeverityFlagsEXT::ERROR || severity == vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
    {
        let message = unsafe { CStr::from_ptr((*p_callback_data).p_message) }.to_string_lossy();
        eprintln!("Validation layer\nType: {:?}\nMessage: {}", msg_type, message);
    }

    return vk::FALSE;
}


pub struct Swapchain
{
    device: Device,
    pub loader: khr::swapchain::Device,
    pub handle: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
    pub image_views: Vec<vk::ImageView>,
    pub render_finished: Vec<vk::Semaphore>
}

impl Swapchain
{
    pub fn new(context: &VkContext, window: &Window, old_swapchain: vk::SwapchainKHR) -> Result<Self, Box<dyn Error>>
    {
        let surface_capabilities = unsafe { context.surface_loader.get_physical_device_surface_capabilities(context.physical_device, context.surface)? };
        let extent = Self::choose_swap_extent(&surface_capabilities, window);
        let min_image_count: u32 = Self::choose_swap_min_image_count(&surface_capabilities);

        let available_formats = unsafe { context.surface_loader.get_physical_device_surface_formats(context.physical_device, context.surface)? };
        let surface_format = Self::choose_swap_surface_format(&available_formats);

        let available_present_modes = unsafe { context.surface_loader.get_physical_device_surface_present_modes(context.physical_device, context.surface)? };
        let present_mode = Self::choose_swap_present_mode(&available_present_modes);

        let create_info = vk::SwapchainCreateInfoKHR::default()
            .surface(context.surface)
            .min_image_count(min_image_count)
            .image_format(surface_format.format)
            .image_color_space(surface_format.color_space)
            .image_extent(extent)
            .image_array_layers(1   )
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(surface_capabilities.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(present_mode)
            .clipped(true)
            .old_swapchain(old_swapchain);

        let loader = khr::swapchain::Device::new(&context.instance, &context.device);
        let handle = unsafe { loader.create_swapchain(&create_info, None)? };

        let mut swapchain = Self
        {
            device: context.device.clone(),
            loader,
            handle,
            images: Vec::new(),
            format: surface_format.format,
            extent,
            image_views: Vec::new(),
            render_finished: Vec::new(),
        };

        swapchain.images = unsafe { swapchain.loader.get_swapchain_images(handle)? };

        for &image in &swapchain.images
        {
            let info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(surface_format.format)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            let view = unsafe { context.device.create_image_view(&info, None)? };
            swapchain.image_views.push(view);
        }

        let semaphore_info = vk::SemaphoreCreateInfo::default();
        for _ in 0..swapchain.images.len()
        {
            let semaphore = unsafe { context.device.create_semaphore(&semaphore_info, None)? };
            swapchain.render_finished.push(semaphore);
        }

        return Ok(swapchain);
    }

    fn choose_swap_extent(capabilities: &vk::SurfaceCapabilitiesKHR, window: &Window) -> vk::Extent2D
    {
        if capabilities.current_extent.width != u32::MAX
        {
            return capabilities.current_extent;
        }

        let size = window.inner_size();
        return vk::Extent2D {
            width: size.width.clamp(capabilities.min_image_extent.width, capabilities.max_image_extent.width),
            height: size.height.clamp(capabilities.min_image_extent.height, capabilities.max_image_extent.height)
        }
    }

    fn choose_swap_surface_format(available_formats: &[vk::SurfaceFormatKHR]) -> vk::SurfaceFormatKHR
    {
        return available_formats
            .iter()
            .copied()
            .find(|f| f.format == vk::Format::B8G8R8A8_SRGB && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR)
            .unwrap_or(available_formats[0]);
    }

    fn choose_swap_present_mode(available_present_modes: &[vk::PresentModeKHR]) -> vk::PresentModeKHR
    {
        return if available_present_modes.contains(&vk::PresentModeKHR::MAILBOX) {vk::PresentModeKHR::MAILBOX} else {vk::PresentModeKHR::FIFO};
    }

    fn choose_swap_min_image_count(surface_capabilities: &vk::SurfaceCapabilitiesKHR) -> u32
    {
        let mut min_img_count: u32 = 3.max(surface_capabilities.min_image_count);
        if (surface_capabilities.max_image_count > 0) && (min_img_count > surface_capabilities.max_image_count)
        {
            min_img_count = surface_capabilities.max_image_count;
        }

        return min_img_count;
    }
}

impl Drop for Swapchain
{
    fn drop(&mut self)
    {
        unsafe
        {
            for &s in &self.render_finished
            {
                self.device.destroy_semaphore(s, None);
            }
            for &view in &self.image_views
            {
                self.device.destroy_image_view(view, None);
            }
            self.loader.destroy_swapchain(self.handle, None);
        }
    }
}