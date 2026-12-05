use std::error::Error;
use std::ffi::{c_char, CStr};

use ash::{Device, Entry, Instance, khr, vk};

use winit::application::ApplicationHandler;
use winit::dpi;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle};
use winit::window::{Window, WindowId};

const ENABLE_VALIDATION_LAYERS: bool = cfg!(debug_assertions);
const VALIDATION_LAYERS: [&CStr; 1] = [c"VK_LAYER_KHRONOS_validation"];
const REQUIRED_DEVICE_EXTENSIONS: [&CStr; 1] = [ash::khr::swapchain::NAME];

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

struct HelloTriangleApplication
{
    window: Window,
    entry: Entry,
    instance: Instance,
    surface_loader: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical_device: vk::PhysicalDevice,
    logical_device: Device,
    graphics_queue: vk::Queue,
}

impl HelloTriangleApplication
{
    fn new(event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn Error>>
    {
        let window = event_loop.create_window(
            Window::default_attributes()
            .with_inner_size(dpi::LogicalSize::new(WIDTH, HEIGHT)))?;
        let display_handle = event_loop.display_handle()?.as_raw();

        let entry = unsafe {Entry::load()?};
        let instance = Self::create_instance(&entry, display_handle)?;

        let surface = unsafe {
            ash_window::create_surface(&entry, &instance, display_handle, window.window_handle()?.as_raw(), None)?
        };
        let surface_loader = khr::surface::Instance::new(&entry, &instance);

        let physical_device = Self::pick_physical_device(&instance, &surface, &surface_loader, &REQUIRED_DEVICE_EXTENSIONS)?;
        let (logical_device, graphics_queue) = Self::create_logical_device(&instance, physical_device, &surface, &surface_loader)?;

        return Ok(Self{window, entry, instance, surface_loader, surface, physical_device, logical_device, graphics_queue})
    }

    fn create_instance(entry: &Entry, display_handle: RawDisplayHandle) -> Result<Instance, Box<dyn Error>>
    {
        let app_info = vk::ApplicationInfo::default()
            .application_name(c"Hello Triangle")
            .application_version(vk::make_api_version(0, 1, 0, 0 ))
            .engine_name(c"No engine")
            .engine_version(vk::make_api_version(0, 1, 0, 0))
            .api_version(vk::API_VERSION_1_3);

        let required_extensions = ash_window::enumerate_required_extensions(display_handle)?;
        let extension_properties = unsafe {entry.enumerate_instance_extension_properties(None)?};
        for &required in required_extensions
        {
            let required = unsafe {CStr::from_ptr(required)};
            let supported = extension_properties
                .iter()
                .any(|p| p.extension_name_as_c_str().is_ok_and(|name| name == required));

            if !supported
            {
                return Err(format!("Required extension not supported: {required:?}").into());
            }
        }

        let required_layers: &[&CStr] = if ENABLE_VALIDATION_LAYERS {&VALIDATION_LAYERS} else {&[]};
        let layer_properties = unsafe {entry.enumerate_instance_layer_properties()?};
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

        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_layer_names(&layer_ptrs)
            .enabled_extension_names(required_extensions);

        return Ok(unsafe {entry.create_instance(&create_info, None)?});
    }

    fn is_device_suitable(instance: &Instance, physical_device: vk::PhysicalDevice, surface: &vk::SurfaceKHR, surface_loader: &khr::surface::Instance, required_extensions: &[&CStr]) -> bool
    {
        let supports_1_3 = unsafe { instance.get_physical_device_properties(physical_device) }.api_version >= vk::API_VERSION_1_3;

        let supports_graphics_and_present = unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
            .iter()
            .enumerate()
            .any(|(qfp_index, q)| q.queue_flags.contains(vk::QueueFlags::GRAPHICS) && unsafe {surface_loader.get_physical_device_surface_support(physical_device, qfp_index as u32, *surface)}.unwrap_or(false));

        let available = unsafe { instance.enumerate_device_extension_properties(physical_device) }.unwrap_or_default();

        let supports_extensions = required_extensions.iter().all(|&req| {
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
            && eds.extended_dynamic_state == vk::TRUE;

        return supports_1_3 && supports_graphics_and_present && supports_extensions && supports_features;
    }

    fn pick_physical_device(instance: &Instance, surface: &vk::SurfaceKHR, surface_loader: &khr::surface::Instance, required_extensions: &[&CStr]) -> Result<vk::PhysicalDevice, Box<dyn Error>>
    {
        return unsafe {instance.enumerate_physical_devices()?}
            .into_iter()
            .find(|&pd| Self::is_device_suitable(instance, pd, surface, surface_loader, required_extensions))
            .ok_or_else(|| "No suitable GPU found (needs Vulkan 1.3, graphics queue, swapchain, and the required features)".into())
                
    }

    fn create_logical_device(instance: &Instance, physical_device: vk::PhysicalDevice, surface: &vk::SurfaceKHR, surface_loader: &khr::surface::Instance) -> Result<(Device, vk::Queue), vk::Result>
    {
        let queue_family_properties = unsafe {instance.get_physical_device_queue_family_properties(physical_device)};
        let queue_index = queue_family_properties
                                .iter()
                                .enumerate()
                                .position(|(qfp_index, qfp)| qfp.queue_flags.contains(vk::QueueFlags::GRAPHICS) && unsafe {surface_loader.get_physical_device_surface_support(physical_device, qfp_index as u32, *surface)}.unwrap_or(false))
                                .expect("No graphics family found") as u32;
        
        let mut vulkan11_features = vk::PhysicalDeviceVulkan11Features::default().shader_draw_parameters(true);
        let mut vulkan13_features = vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true);
        let mut extended_dynamic_state_features = vk::PhysicalDeviceExtendedDynamicStateFeaturesEXT::default().extended_dynamic_state(true);

        let mut features2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut vulkan11_features).push_next(&mut vulkan13_features).push_next(&mut extended_dynamic_state_features);

        let queue_priority = [0.5 as f32];
        let device_queue_create_info = [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_index).queue_priorities(&queue_priority)];

        let extension_names: Vec<*const c_char> = REQUIRED_DEVICE_EXTENSIONS.iter().map(|e| e.as_ptr()).collect();

        let device_create_info = vk::DeviceCreateInfo::default().push_next(&mut features2).queue_create_infos(&device_queue_create_info).enabled_extension_names(&extension_names);

        let device = unsafe {instance.create_device(physical_device, &device_create_info, None)?};
        let graphics_queue = unsafe { device.get_device_queue(queue_index, 0) };

        return Ok((device, graphics_queue))
    }
}

impl Drop for HelloTriangleApplication 
{
    fn drop(&mut self) 
    {
        unsafe
        {
            self.logical_device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}

struct App
{
    vk: Option<HelloTriangleApplication>,
}

impl ApplicationHandler for App 
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop)
    {
        if self.vk.is_none()
        {
            self.vk = Some(HelloTriangleApplication::new(event_loop).unwrap());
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
                if let Some(vk) = &self.vk
                {
                    vk.window.request_redraw();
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
    let mut app = App { vk: None };
    event_loop.run_app(&mut app)?;

    return Ok(());
}