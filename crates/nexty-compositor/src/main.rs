//! Native nextyOS DRM/GBM + Wayland compositor runtime (Smithay 0.7.0).

use std::{
    env,
    error::Error,
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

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
        input::{
            AbsolutePositionEvent, ButtonState, Event, InputEvent, KeyboardKeyEvent,
            PointerButtonEvent, PointerMotionEvent,
        },
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            element::surface::WaylandSurfaceRenderElement,
            gles::GlesRenderer,
            multigpu::{gbm::GbmGlesBackend, GpuManager, MultiRenderer},
            utils::on_commit_buffer_handler,
        },
        session::{
            libseat::LibSeatSession,
            Event as SessionEvent,
            Session,
        },
        udev::{UdevBackend, UdevEvent},
    },
    desktop::{PopupKind, PopupManager, Space, Window, WindowSurfaceType},
    input::{
        keyboard::FilterResult,
        pointer::{ButtonEvent, MotionEvent},
        Seat, SeatHandler, SeatState,
    },
    output::{Mode as WaylandMode, Output, PhysicalProperties},
    reexports::{
        calloop::{
            generic::Generic,
            EventLoop, Interest, Mode, PostAction,
        },
        drm::control::ModeTypeFlags,
        input::Libinput,
        rustix::fs::OFlags,
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_buffer, wl_seat, wl_surface::WlSurface},
            Client, Display, DisplayHandle,
        },
    },
    utils::{DeviceFd, Logical, Point, SERIAL_COUNTER},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, with_states, CompositorClientState, CompositorHandler,
            CompositorState,
        },
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
        output::OutputHandler,
        shm::{ShmHandler, ShmState},
        socket::ListeningSocketSource,
    },
    delegate_compositor, delegate_output, delegate_seat, delegate_shm, delegate_xdg_shell,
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
type NativeSurfaceElement<'a> = WaylandSurfaceRenderElement<NativeRenderer<'a>>;
type NativeSpaceElement<'a> =
    smithay::desktop::space::SpaceRenderElements<NativeRenderer<'a>, NativeSurfaceElement<'a>>;

#[derive(Default)]
struct ClientState {
    compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

struct Runtime {
    _session: LibSeatSession,
    display_handle: DisplayHandle,
    gpus: GlesGpuManager,
    render_node: DrmNode,
    output_manager: OutputManager,
    drm_scanner: smithay_drm_extras::drm_scanner::DrmScanner<
        smithay_drm_extras::drm_scanner::SimpleCrtcMapper,
    >,
    output: NativeOutput,
    wl_output: Output,
    space: Space<Window>,
    compositor_state: CompositorState,
    xdg_shell_state: XdgShellState,
    shm_state: ShmState,
    seat_state: SeatState<Runtime>,
    seat: Seat<Runtime>,
    popups: PopupManager,
    start_time: std::time::Instant,
    dirty: bool,
}

impl Runtime {
    fn new(
        session: LibSeatSession,
        display_handle: DisplayHandle,
        gpus: GlesGpuManager,
        render_node: DrmNode,
        output_manager: OutputManager,
        drm_scanner: smithay_drm_extras::drm_scanner::DrmScanner<
            smithay_drm_extras::drm_scanner::SimpleCrtcMapper,
        >,
        output: NativeOutput,
        wl_output: Output,
    ) -> Self {
        let compositor_state = CompositorState::new::<Self>(&display_handle);
        let xdg_shell_state = XdgShellState::new::<Self>(&display_handle);
        let shm_state = ShmState::new::<Self>(&display_handle, vec![]);
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&display_handle, "nexty");
        seat.add_keyboard(Default::default(), 200, 25)
            .expect("failed to create Wayland keyboard");
        seat.add_pointer();

        let mut space = Space::default();
        space.map_output(&wl_output, (0, 0));

        Self {
            _session: session,
            display_handle,
            gpus,
            render_node,
            output_manager,
            drm_scanner,
            output,
            wl_output,
            space,
            compositor_state,
            xdg_shell_state,
            shm_state,
            seat_state,
            seat,
            popups: PopupManager::default(),
            start_time: std::time::Instant::now(),
            dirty: true,
        }
    }

    fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.space.element_under(pos).and_then(|(window, location)| {
            window
                .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, point)| (surface, (point + location).to_f64()))
        })
    }

    fn process_input_event(&mut self, event: InputEvent<LibinputInputBackend>) {
        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                self.seat.get_keyboard().unwrap().input::<(), _>(
                    self,
                    event.key_code(),
                    event.state(),
                    serial,
                    Event::time_msec(&event),
                    |_, _, _| FilterResult::Forward,
                );
                self.dirty = true;
            }
            InputEvent::PointerMotion { event, .. } => {
                if let Some(pointer) = self.seat.get_pointer() {
                    let pos = pointer.current_location() + event.delta();
                    let serial = SERIAL_COUNTER.next_serial();
                    let under = self.surface_under(pos);
                    pointer.motion(
                        self,
                        under,
                        &MotionEvent {
                            location: pos,
                            serial,
                            time: event.time_msec(),
                        },
                    );
                    pointer.frame(self);
                    self.dirty = true;
                }
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                if let Some(output_geometry) = self.space.output_geometry(&self.wl_output) {
                    let pos = event.position_transformed(output_geometry.size)
                        + output_geometry.loc.to_f64();
                    let serial = SERIAL_COUNTER.next_serial();
                    let under = self.surface_under(pos);
                    if let Some(pointer) = self.seat.get_pointer() {
                        pointer.motion(
                            self,
                            under,
                            &MotionEvent {
                                location: pos,
                                serial,
                                time: event.time_msec(),
                            },
                        );
                        pointer.frame(self);
                    }
                    self.dirty = true;
                }
            }
            InputEvent::PointerButton { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                if let Some(pointer) = self.seat.get_pointer() {
                    if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                        if let Some((window, _)) =
                            self.space.element_under(pointer.current_location())
                        {
                            if let Some(toplevel) = window.toplevel() {
                                self.seat
                                    .get_keyboard()
                                    .unwrap()
                                    .set_focus(self, Some(toplevel.wl_surface().clone()), serial);
                            }
                        }
                    }
                    pointer.button(
                        self,
                        &ButtonEvent {
                            button: event.button_code(),
                            state: event.state(),
                            serial,
                            time: event.time_msec(),
                        },
                    );
                    pointer.frame(self);
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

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

        let elements: Vec<NativeSpaceElement<'_>> =
            match self.space.render_elements_for_output(&mut renderer, &self.wl_output, 1.0) {
                Ok(elements) => elements,
                Err(error) => {
                    eprintln!("nexty-compositor: Wayland space render failed: {error}");
                    Vec::new()
                }
            };

        match self.output.render_frame(
            &mut renderer,
            &elements,
            [0.035, 0.045, 0.065, 1.0],
            FrameFlags::empty(),
        ) {
            Ok(_) => {
                if let Err(error) = self.output.queue_frame(()) {
                    eprintln!("nexty-compositor: KMS queue failed: {error}");
                    self.dirty = true;
                } else {
                    self.space.elements().for_each(|window| {
                        window.send_frame(
                            &self.wl_output,
                            self.start_time.elapsed(),
                            Some(Duration::ZERO),
                            |_, _| Some(self.wl_output.clone()),
                        );
                    });
                    self.space.refresh();
                    self.popups.cleanup();
                    let _ = self.display_handle.flush_clients();
                }
            }
            Err(error) => {
                eprintln!("nexty-compositor: GLES frame failed: {error}");
                self.dirty = true;
            }
        }
    }

    fn rescan_connectors(&mut self) {
        match self.drm_scanner.scan_connectors(self.output_manager.device()) {
            Ok(events) => {
                for event in events {
                    match event {
                        smithay_drm_extras::drm_scanner::DrmScanEvent::Connected {
                            connector,
                            crtc,
                        } => eprintln!(
                            "nexty-compositor: udev rescan connected {}-{} (CRTC: {crtc:?})",
                            connector.interface().as_str(),
                            connector.interface_id()
                        ),
                        smithay_drm_extras::drm_scanner::DrmScanEvent::Disconnected {
                            connector,
                            crtc,
                        } => eprintln!(
                            "nexty-compositor: udev rescan disconnected {}-{} (CRTC: {crtc:?})",
                            connector.interface().as_str(),
                            connector.interface_id()
                        ),
                    }
                }
                self.dirty = true;
            }
            Err(error) => eprintln!("nexty-compositor: DRM hotplug rescan failed: {error}"),
        }
    }

    fn frame_finished(&mut self) {
        if let Err(error) = self.output.frame_submitted() {
            eprintln!("nexty-compositor: DRM frame completion failed: {error}");
        }
    }
}

impl CompositorHandler for Runtime {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self
                .space
                .elements()
                .find(|window| window.toplevel().unwrap().wl_surface() == &root)
            {
                window.on_commit();
            }
        }
        if let Some(window) = self
            .space
            .elements()
            .find(|window| window.toplevel().unwrap().wl_surface() == surface)
            .cloned()
        {
            let initial_configure_sent = with_states(surface, |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .initial_configure_sent
            });
            if !initial_configure_sent {
                window.toplevel().unwrap().send_configure();
            }
        }
        self.popups.commit(surface);
        if let Some(popup) = self.popups.find_popup(surface) {
            if let PopupKind::Xdg(xdg) = popup {
                if !xdg.is_initial_configure_sent() {
                    let _ = xdg.send_configure();
                }
            }
        }
        self.dirty = true;
    }
}

impl BufferHandler for Runtime {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for Runtime {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl XdgShellHandler for Runtime {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new_wayland_window(surface);
        self.space.map_element(window, (80, 80), true);
        self.dirty = true;
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
        self.dirty = true;
    }

    fn reposition_request(
        &mut self,
        _surface: PopupSurface,
        _positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        surface.send_repositioned(token);
        self.dirty = true;
    }

    fn move_request(&mut self, _surface: ToplevelSurface, _seat: wl_seat::WlSeat, _serial: smithay::utils::Serial) {}

    fn resize_request(
        &mut self,
        _surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        _serial: smithay::utils::Serial,
        _edges: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
    ) {
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: smithay::utils::Serial) {}
}

impl SeatHandler for Runtime {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Runtime> {
        &mut self.seat_state
    }

    fn cursor_image(
        &mut self,
        _seat: &Seat<Self>,
        _image: smithay::input::pointer::CursorImageStatus,
    ) {
    }

    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {}
}

impl OutputHandler for Runtime {}

delegate_compositor!(Runtime);
delegate_shm!(Runtime);
delegate_xdg_shell!(Runtime);
delegate_seat!(Runtime);
delegate_output!(Runtime);

fn selected_refresh_hz() -> Option<u32> {
    env::var("NEXTY_REFRESH_HZ").ok()?.parse().ok()
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut event_loop: EventLoop<Runtime> = EventLoop::try_new()?;
    let display = Display::<Runtime>::new()?;
    let display_handle = display.handle();

    let (mut session, session_notifier) = LibSeatSession::new()?;
    let seat_name = session.seat().to_owned();
    let udev = UdevBackend::new(&seat_name)?;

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
    let wl_output = Output::new(
        format!("{}-{}", connector_info.interface().as_str(), connector_info.interface_id()),
        PhysicalProperties {
            size: (physical_width as i32, physical_height as i32).into(),
            subpixel: connector_info.subpixel().into(),
            make: "Unknown".into(),
            model: "nextyOS DRM output".into(),
        },
    );
    wl_output.set_preferred(wl_mode);
    wl_output.change_current_state(Some(wl_mode), None, None, Some((0, 0).into()));
    let _output_global = wl_output.create_global::<Runtime>(&display_handle);

    let planes = output_manager.device().planes(&crtc_handle)?;
    let render_elements = DrmOutputRenderElements::<
        NativeRenderer<'_>,
        smithay::desktop::space::SpaceRenderElements<
            NativeRenderer<'_>,
            WaylandSurfaceRenderElement<NativeRenderer<'_>>,
        >,
    >::default();
    let mut renderer = gpus.single_renderer(&render_node)?;
    let drm_output = output_manager.initialize_output(
        crtc_handle,
        mode,
        &[connector_info.handle()],
        &wl_output,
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
        .udev_assign_seat(&seat_name)
        .map_err(|_| "libinput could not assign the active seat")?;
    let input_backend = LibinputInputBackend::new(libinput.clone());

    let runtime = Runtime::new(
        session,
        display_handle.clone(),
        gpus,
        render_node,
        output_manager,
        drm_scanner,
        drm_output,
        wl_output,
    );

    let listening_socket = ListeningSocketSource::new_auto()?;
    let socket_name: OsString = listening_socket.socket_name().to_os_string();
    env::set_var("WAYLAND_DISPLAY", &socket_name);

    event_loop.handle().insert_source(
        listening_socket,
        |client_stream, _, state| {
            if let Err(error) = state
                .display_handle
                .insert_client(client_stream, Arc::new(ClientState::default()))
            {
                eprintln!("nexty-compositor: Wayland client connection failed: {error}");
            }
        },
    )?;

    event_loop.handle().insert_source(
        Generic::new(display, Interest::READ, Mode::Level),
        |_, display, state| {
            // Safety: the display remains owned by this event source for the
            // entire lifetime of the event loop.
            unsafe {
                if let Err(error) = display.get_mut().dispatch_clients(state) {
                    eprintln!("nexty-compositor: Wayland client dispatch failed: {error}");
                }
            }
            Ok(PostAction::Continue)
        },
    )?;

    event_loop.handle().insert_source(input_backend, |event, _, state| {
        state.process_input_event(event);
    })?;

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
                state.rescan_connectors();
            }
        }
    })?;

    // No periodic redraw timer: surface commits, input, DRM and udev events
    // are the only sources that mark the output dirty.
    let mut runtime = runtime;
    runtime.redraw_if_dirty();
    loop {
        event_loop.dispatch(None, &mut runtime)?;
        runtime.space.refresh();
        runtime.redraw_if_dirty();
        let _ = runtime.display_handle.flush_clients();
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("nexty-compositor: startup failed: {error}");
        std::process::exit(1);
    }
}
