//! Native nextyOS DRM/GBM compositor bootstrap.
//!
//! The initial runtime owns one DRM output. Connector selection, refresh-rate
//! selection, KMS modesetting, GLES rendering and input-driven redraw scheduling
//! are backed by Smithay 0.7.0. Wayland client protocol integration and dynamic
//! multi-output hotplug are deliberately separate follow-up work.

use std::{env, error::Error, path::PathBuf};

use smithay::{
    backend::{
        allocator::{
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
            DrmDevice, DrmDeviceFd, DrmEvent, DrmNode,
        },
        egl::{context::ContextPriority, EGLDevice, EGLDisplay},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            element::{
                solid::{SolidColorBuffer, SolidColorRenderElement},
                Kind,
            },
            gles::GlesRenderer,
            multigpu::{gbm::GbmGlesBackend, GpuManager, MultiRenderer},
        },
        session::{
            libseat::LibSeatSession,
            Event as SessionEvent,
            Session,
        },
        udev::{UdevBackend, UdevEvent},
    },
    output::{Mode as WaylandMode, Output, PhysicalProperties},
    reexports::{
        calloop::EventLoop,
        drm::control::ModeTypeFlags,
        input::Libinput,
        rustix::fs::OFlags,
        wayland_server::Display,
    },
    utils::DeviceFd,
};

type GlesApi = GbmGlesBackend<GlesRenderer, DrmDeviceFd>;
type GlesGpuManager = GpuManager<GlesApi>;
type OutputManager = DrmOutputManager<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    (),
    DrmDeviceFd,
>;
type NativeOutput = DrmOutput<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    (),
    DrmDeviceFd,
>;
type NativeRenderer<'a> = MultiRenderer<'a, 'a, GlesApi, GlesApi>;

struct Runtime {
    _session: LibSeatSession,
    _display: Display<()>,
    gpus: GlesGpuManager,
    render_node: DrmNode,
    output: NativeOutput,
    width: i32,
    height: i32,
    dirty: bool,
}

impl Runtime {
    fn redraw_if_dirty(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }

        let mut renderer = match self.gpus.single_renderer(&self.render_node) {
            Ok(renderer) => renderer,
            Err(error) => {
                eprintln!("nexty-compositor: renderer unavailable: {error}");
                return;
            }
        };

        // This full-output element proves the complete GLES -> GBM -> KMS
        // frame path. Redraws are event-triggered; there is no frame timer.
        let background =
            SolidColorBuffer::new((self.width, self.height), [0.035, 0.045, 0.065, 1.0]);
        let element = SolidColorRenderElement::from_buffer(
            &background,
            (0, 0),
            1.0,
            1.0,
            Kind::Unspecified,
        );

        match self.output.render_frame(
            &mut renderer,
            &[element],
            [0.0, 0.0, 0.0, 1.0],
            FrameFlags::empty(),
        ) {
            Ok(_) => {
                if let Err(error) = self.output.queue_frame(()) {
                    eprintln!("nexty-compositor: KMS queue failed: {error}");
                    self.dirty = true;
                }
            }
            Err(error) => {
                eprintln!("nexty-compositor: GLES frame failed: {error}");
                self.dirty = true;
            }
        }
    }

    fn frame_finished(&mut self) {
        if let Err(error) = self.output.frame_submitted() {
            eprintln!("nexty-compositor: DRM frame completion failed: {error}");
        }
    }
}

fn selected_refresh_hz() -> Option<u32> {
    env::var("NEXTY_REFRESH_HZ").ok()?.parse().ok()
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut event_loop = EventLoop::try_new()?;
    let display = Display::<()>::new()?;
    let display_handle = display.handle();

    let (mut session, session_notifier) = LibSeatSession::new()?;
    let seat = session.seat().to_owned();
    let udev = UdevBackend::new(&seat)?;

    let (device_id, device_path) = udev
        .device_list()
        .next()
        .ok_or("libudev found no DRM device for the active seat")?;
    let node = DrmNode::from_dev_id(device_id)?;
    let fd = session.open(
        &PathBuf::from(device_path),
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
    )?;
    let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (drm, drm_notifier) = DrmDevice::new(drm_fd.clone(), true)?;
    let gbm = GbmDevice::new(drm_fd.clone())?;

    // EGL identifies the GPU render node; Smithay's GBM GLES backend owns the
    // EGL context and creates the GlesRenderer used for real output rendering.
    let egl_display = unsafe { EGLDisplay::new(gbm.clone())? };
    let egl_device = EGLDevice::device_for_display(&egl_display)?;
    let render_node = egl_device.try_get_render_node()?.unwrap_or(node);
    let mut api = GbmGlesBackend::<GlesRenderer, DrmDeviceFd>::with_context_priority(
        ContextPriority::High,
    );
    api.add_node(render_node, gbm.clone())?;
    let mut gpus = GpuManager::new(api)?;
    let mut renderer = gpus.single_renderer(&render_node)?;
    let render_formats = renderer
        .as_mut()
        .egl_context()
        .dmabuf_render_formats()
        .iter()
        .copied()
        .collect::<FormatSet>();
    drop(renderer);

    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );
    let exporter = GbmFramebufferExporter::new(gbm.clone(), Some(render_node));
    let mut output_manager = DrmOutputManager::new(
        drm,
        allocator,
        exporter,
        Some(gbm),
        [Fourcc::Argb8888, Fourcc::Abgr8888],
        render_formats,
    );

    // DrmScanner reads the real connector/CRTC topology from this DRM device.
    let mut drm_scanner = smithay_drm_extras::drm_scanner::DrmScanner::<
        smithay_drm_extras::drm_scanner::SimpleCrtcMapper,
    >::new();
    let scan = drm_scanner.scan_connectors(output_manager.device())?;
    let requested_hz = selected_refresh_hz();
    let (connector_info, crtc_handle) = scan
        .into_iter()
        .find_map(|event| match event {
            smithay_drm_extras::drm_scanner::DrmScanEvent::Connected {
                connector,
                crtc: Some(crtc),
            } if !connector.modes().is_empty() => Some((connector, crtc)),
            _ => None,
        })
        .ok_or("no connected desktop connector with an assigned CRTC")?;

    let mode = connector_info
        .modes()
        .iter()
        .copied()
        .filter(|mode| requested_hz.map(|hz| mode.vrefresh() == hz).unwrap_or(true))
        .max_by_key(|mode| {
            (
                mode.mode_type().contains(ModeTypeFlags::PREFERRED),
                mode.vrefresh(),
                mode.size(),
            )
        })
        .or_else(|| {
            requested_hz
                .is_none()
                .then(|| connector_info.modes().first().copied())
                .flatten()
        })
        .ok_or("requested refresh rate is not advertised by the connector")?;

    let mode_hz = mode.vrefresh();
    let wl_mode = WaylandMode::from(mode);
    let (physical_width, physical_height) = connector_info.size().unwrap_or((0, 0));
    let output = Output::new(
        format!("{}-{}", connector_info.interface().as_str(), connector_info.interface_id()),
        PhysicalProperties {
            size: (physical_width as i32, physical_height as i32).into(),
            subpixel: connector_info.subpixel().into(),
            make: "Unknown".into(),
            model: "nextyOS DRM output".into(),
        },
    );
    output.set_preferred(wl_mode);
    output.change_current_state(Some(wl_mode), None, None, Some((0, 0).into()));

    let planes = output_manager.device().planes(&crtc_handle)?;
    let render_elements =
        DrmOutputRenderElements::<NativeRenderer<'_>, SolidColorRenderElement>::default();
    let mut renderer = gpus.single_renderer(&render_node)?;
    let drm_output = output_manager.initialize_output(
        crtc_handle,
        mode,
        &[connector_info.handle()],
        &output,
        Some(planes),
        &mut renderer,
        &render_elements,
    )?;
    drop(renderer);

    let (width, height) = mode.size();
    eprintln!(
        "nexty-compositor: KMS modeset active: {}x{} @ {} Hz",
        width, height, mode_hz
    );

    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput
        .udev_assign_seat(&seat)
        .map_err(|_| "libinput could not assign the active seat")?;
    let input_backend = LibinputInputBackend::new(libinput.clone());

    let mut runtime = Runtime {
        _session: session,
        _display: display,
        gpus,
        render_node,
        output: drm_output,
        width: width as i32,
        height: height as i32,
        dirty: true,
    };

    event_loop.handle().insert_source(
        input_backend,
        |_event: smithay::backend::input::InputEvent<LibinputInputBackend>, _, state: &mut Runtime| {
            state.dirty = true;
        },
    )?;

    event_loop.handle().insert_source(drm_notifier, |event, _, state| {
        match event {
            DrmEvent::VBlank(_) => state.frame_finished(),
            DrmEvent::Error(error) => eprintln!("nexty-compositor: DRM event: {error:?}"),
        }
    })?;

    let mut libinput_for_session = libinput.clone();
    event_loop.handle().insert_source(session_notifier, move |event, _, state| {
        match event {
            SessionEvent::PauseSession => {
                libinput_for_session.suspend();
                state.dirty = false;
            }
            SessionEvent::ActivateSession => {
                if let Err(error) = libinput_for_session.resume() {
                    eprintln!("nexty-compositor: libinput resume failed: {error:?}");
                }
                state.dirty = true;
            }
        }
    })?;

    event_loop.handle().insert_source(udev, |event, _, state| {
        match event {
            UdevEvent::Added { .. } | UdevEvent::Changed { .. } | UdevEvent::Removed { .. } => {
                state.dirty = true;
            }
        }
    })?;

    // The display object is kept alive as the Wayland server endpoint. Client
    // protocol globals/surface dispatch are added with the seat/shell layer.
    let _display_handle = display_handle;
    runtime.redraw_if_dirty();
    loop {
        event_loop.dispatch(None, &mut runtime)?;
        runtime.redraw_if_dirty();
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("nexty-compositor: startup failed: {error}");
        std::process::exit(1);
    }
}
