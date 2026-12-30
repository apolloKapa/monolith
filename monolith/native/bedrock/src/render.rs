use smithay::{
    backend::renderer::{
        damage::{Error as OutputDamageTrackerError, OutputDamageTracker, RenderOutputResult},
        element::{
            surface::WaylandSurfaceRenderElement,
            utils::{
                ConstrainAlign, ConstrainScaleBehavior, CropRenderElement, Relocate, RelocateRenderElement,
                RescaleRenderElement,
            },
            AsRenderElements, RenderElement, Wrap,
        },
        gles::GlesTexture, Bind, Color32F, ImportAll, ImportMem, Offscreen, Renderer,
    },
    desktop::space::{
        SpaceElement,
        constrain_space_element, ConstrainBehavior, ConstrainReference, Space, SpaceRenderElements,
    },
    desktop::{layer_map_for_output, LayerMap, LayerSurface},
    output::Output,
    utils::{Logical, Physical, Point, Rectangle, Scale, Size},
    wayland::shell::wlr_layer::Layer,
};

#[cfg(feature = "debug")]
use crate::drawing::FpsElement;
use crate::round::RoundRenderer;
use crate::{
    drawing::{PointerRenderElement, CLEAR_COLOR, CLEAR_COLOR_FULLSCREEN},
    shell::{FullscreenSurface, WindowElement, WindowRenderElement},
};

smithay::backend::renderer::element::render_elements! {
    pub CustomRenderElements<R> where
        R: ImportAll + ImportMem;
    Pointer=PointerRenderElement<R>,
    Surface=WaylandSurfaceRenderElement<R>,
    #[cfg(feature = "debug")]
    // Note: We would like to borrow this element instead, but that would introduce
    // a feature-dependent lifetime, which introduces a lot more feature bounds
    // as the whole type changes and we can't have an unused lifetime (for when "debug" is disabled)
    // in the declaration.
    Fps=FpsElement<R::TextureId>,
}

impl<R: Renderer> std::fmt::Debug for CustomRenderElements<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pointer(arg0) => f.debug_tuple("Pointer").field(arg0).finish(),
            Self::Surface(arg0) => f.debug_tuple("Surface").field(arg0).finish(),
            #[cfg(feature = "debug")]
            Self::Fps(arg0) => f.debug_tuple("Fps").field(arg0).finish(),
            Self::_GenericCatcher(arg0) => f.debug_tuple("_GenericCatcher").field(arg0).finish(),
        }
    }
}

smithay::backend::renderer::element::render_elements! {
    pub OutputRenderElements<R, E> where R: ImportAll + ImportMem + RoundRenderer;
    Space=SpaceRenderElements<R, E>,
    Window=Wrap<E>,
    Custom=CustomRenderElements<R>,
    Preview=CropRenderElement<RelocateRenderElement<RescaleRenderElement<WindowRenderElement<R>>>>,
    Zoom=crate::zoom::ZoomElement,
    Lens=crate::behind::Lens,
}

impl<R: Renderer + ImportAll + ImportMem + RoundRenderer, E: RenderElement<R> + std::fmt::Debug> std::fmt::Debug
    for OutputRenderElements<R, E>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Space(arg0) => f.debug_tuple("Space").field(arg0).finish(),
            Self::Window(arg0) => f.debug_tuple("Window").field(arg0).finish(),
            Self::Custom(arg0) => f.debug_tuple("Custom").field(arg0).finish(),
            Self::Preview(arg0) => f.debug_tuple("Preview").field(arg0).finish(),
            Self::Zoom(arg0) => f.debug_tuple("Zoom").field(arg0).finish(),
            Self::Lens(arg0) => f.debug_tuple("Lens").field(arg0).finish(),
            Self::_GenericCatcher(arg0) => f.debug_tuple("_GenericCatcher").field(arg0).finish(),
        }
    }
}

pub fn space_preview_elements<'a, R, C>(
    renderer: &'a mut R,
    space: &'a Space<WindowElement>,
    output: &'a Output,
) -> impl Iterator<Item = C> + 'a
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
    C: From<CropRenderElement<RelocateRenderElement<RescaleRenderElement<WindowRenderElement<R>>>>> + 'a,
{
    let constrain_behavior = ConstrainBehavior {
        reference: ConstrainReference::BoundingBox,
        behavior: ConstrainScaleBehavior::Fit,
        align: ConstrainAlign::CENTER,
    };

    let preview_padding = 10;

    let elements_on_space = space.elements_for_output(output).count();
    let output_scale = output.current_scale().fractional_scale();
    let output_transform = output.current_transform();
    let output_size = output
        .current_mode()
        .map(|mode| {
            output_transform
                .transform_size(mode.size)
                .to_f64()
                .to_logical(output_scale)
        })
        .unwrap_or_default();

    let max_elements_per_row = 4;
    let elements_per_row = usize::min(elements_on_space, max_elements_per_row);
    let rows = f64::ceil(elements_on_space as f64 / elements_per_row as f64);

    let preview_size = Size::from((
        f64::round(output_size.w / elements_per_row as f64) as i32 - preview_padding * 2,
        f64::round(output_size.h / rows) as i32 - preview_padding * 2,
    ));

    space
        .elements_for_output(output)
        .enumerate()
        .flat_map(move |(element_index, window)| {
            let column = element_index % elements_per_row;
            let row = element_index / elements_per_row;
            let preview_location = Point::from((
                preview_padding + (preview_padding + preview_size.w) * column as i32,
                preview_padding + (preview_padding + preview_size.h) * row as i32,
            ));
            let constrain = Rectangle::new(preview_location, preview_size);
            constrain_space_element(
                renderer,
                window,
                preview_location,
                1.0,
                output_scale,
                constrain,
                constrain_behavior,
            )
        })
}

#[profiling::function]
pub fn output_elements<R>(
    output: &Output,
    space: &Space<WindowElement>,
    custom_elements: impl IntoIterator<Item = CustomRenderElements<R>>,
    renderer: &mut R,
    show_window_preview: bool,
) -> (Vec<OutputRenderElements<R, WindowRenderElement<R>>>, Color32F)
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer + Bind<GlesTexture>,
    R::TextureId: Clone + Send + 'static,
{
    // (what's behind the glass: nothing asked of this screen's pictures yet this frame, behind.rs)
    crate::behind::frame(output);
    // (locked: the lock screen's surface alone, over black; the pointer stays)
    if let Some(view) = crate::lock::view_of(output) {
        let scale = output.current_scale().fractional_scale();
        let mut elements: Vec<OutputRenderElements<R, WindowRenderElement<R>>> =
            custom_elements.into_iter().map(OutputRenderElements::from).collect();
        if let Some(surface) = view {
            let lock: Vec<WaylandSurfaceRenderElement<R>> =
                smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                    renderer,
                    &surface,
                    (0, 0),
                    scale,
                    1.0,
                    smithay::backend::renderer::element::Kind::Unspecified,
                );
            elements.extend(lock.into_iter().map(|e| OutputRenderElements::Custom(CustomRenderElements::Surface(e))));
        }
        return (elements, Color32F::new(0.0, 0.0, 0.0, 1.0));
    }
    if let Some(window) = output
        .user_data()
        .get::<FullscreenSurface>()
        .and_then(|f| f.get())
        // (still growing to the screen: drawn with the rest till it's there)
        .filter(|w| w.fx().is_none())
    {
        let scale = output.current_scale().fractional_scale().into();
        let window_render_elements: Vec<WindowRenderElement<R>> =
            AsRenderElements::<R>::render_elements(&window, renderer, (0, 0).into(), scale, 1.0);
        // (its picture kept as drawn here too: closed, it faded from one from before it went
        // fullscreen, or not at all (#590))
        if let (Some(loc), Some(geo)) = (space.element_location(&window), space.output_geometry(output)) {
            keep_picture(&window, &window_render_elements, (loc - geo.loc).to_physical_precise_round(scale.x), scale.x, 1.0);
        }

        // (Overlay panels stay over a fullscreen window: notifications, the volume, the launcher)
        let overlay = layer_elements(renderer, output, &[Layer::Overlay], Some(crate::behind::Level::UnderPanels));
        // (its own dialogs over it: they opened behind it, unseen, with the keys)
        let dialogs = match space.output_geometry(output) {
            Some(g) if space.elements().any(|e| e.over_full()) => window_elements(renderer, space, output, g, &|e| e.over_full()),
            _ => Vec::new(),
        };
        let mut elements = custom_elements
            .into_iter()
            .map(OutputRenderElements::from)
            .chain(overlay)
            .collect::<Vec<_>>();
        // (glass over a fullscreen window: the window is what's behind it)
        crate::behind::cut(output, crate::behind::Level::UnderPanels, elements.len());
        elements.extend(dialogs);
        elements.extend(window_render_elements.into_iter().map(|e| OutputRenderElements::Window(Wrap::from(e))));
        crate::behind::draw(renderer, output, &elements, CLEAR_COLOR_FULLSCREEN);
        (elements, CLEAR_COLOR_FULLSCREEN)
    } else {
        let mut output_render_elements = custom_elements
            .into_iter()
            .map(OutputRenderElements::from)
            .collect::<Vec<_>>();

        if show_window_preview && space.elements_for_output(output).count() > 0 {
            output_render_elements.extend(space_preview_elements(renderer, space, output));
        }

        // (the panels over the windows, the windows, the panels under them: front to back. A
        // window still growing to fullscreen goes over the bar already: at its end the bar isn't
        // there one frame and gone the next)
        let growing = output.user_data().get::<FullscreenSurface>().and_then(|f| f.get());
        // (behind their glass that window is too: it went missing from it while it slid by with its
        // workspace, the bare wallpaper in its place)
        let under = if growing.is_some() { crate::behind::Level::UnderOverlay } else { crate::behind::Level::UnderPanels };
        let over = layer_elements(renderer, output, &[Layer::Overlay], Some(under));
        output_render_elements.extend(over);
        if growing.is_some() { crate::behind::cut(output, under, output_render_elements.len()); }
        if let (Some(output_geo), Some(g)) = (space.output_geometry(output), growing.as_ref()) {
            output_render_elements.extend(window_elements(renderer, space, output, output_geo, &|e| e != g && e.over_full()));
            output_render_elements.extend(window_elements(renderer, space, output, output_geo, &|e| e == g));
        }
        let top = layer_elements(renderer, output, &[Layer::Top], Some(crate::behind::Level::UnderPanels));
        output_render_elements.extend(top);
        // (what's behind the panels' glass: all from here on, the windows and what's under them)
        crate::behind::cut(output, crate::behind::Level::UnderPanels, output_render_elements.len());
        if let Some(output_geo) = space.output_geometry(output) {
            output_render_elements.extend(ghost_elements(renderer, output, output_geo));
            WALL.with(|w| *w.borrow_mut() = wallpaper(output));
            // (and what's really behind each see-through one: behind.rs)
            crate::behind::windows(Some(output));
            let windows = window_elements(renderer, space, output, output_geo, &|e| growing.as_ref() != Some(e) && !(growing.is_some() && e.over_full()));
            crate::behind::placed(output, output_render_elements.len());
            crate::behind::windows(None);
            output_render_elements.extend(windows);
            WALL.with(|w| *w.borrow_mut() = None);
        }
        // (and behind a see-through window: the widgets and the wallpaper)
        crate::behind::cut(output, crate::behind::Level::UnderWindows, output_render_elements.len());
        let lower = layer_elements(renderer, output, &[Layer::Bottom, Layer::Background], None);
        output_render_elements.extend(lower);

        crate::behind::draw(renderer, output, &output_render_elements, CLEAR_COLOR);
        (output_render_elements, CLEAR_COLOR)
    }
}

/// a window's picture as drawn this frame kept (its textures held, not copied): it fades from it
/// when it goes (ghost.rs)
fn keep_picture<R>(e: &WindowElement, elements: &[WindowRenderElement<R>], corner: Point<i32, Physical>, scale: f64, alpha: f32)
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
{
    use smithay::backend::renderer::element::{surface::WaylandSurfaceTexture, Element};
    let s = Scale::from(scale);
    let title_buf = e.decoration_state().header_bar.buffer.clone();
    let mut deco: Vec<crate::ghost::Deco> = Vec::new();
    for el in elements {
        match el {
            WindowRenderElement::Title(t) => if let Some(buf) = title_buf.clone() {
                let g = t.geometry(s);
                deco.push(crate::ghost::Deco::Title { buf, at: (g.loc - corner).to_f64(), size: g.size.to_f64().to_logical(scale).to_i32_round() });
            },
            WindowRenderElement::Ring(b) => deco.push(crate::ghost::Deco::Ring { geo: Rectangle::new(b.geo.loc - corner, b.geo.size), radius: b.radius, width: b.width, color: b.color }),
            WindowRenderElement::Decoration(d) => { let g = d.geometry(s); deco.push(crate::ghost::Deco::Solid { geo: Rectangle::new(g.loc - corner, g.size), color: d.color().components() }); }
            _ => {}
        }
    }
    let parts: Vec<crate::ghost::Part<R::TextureId>> = elements
        .iter()
        .filter_map(|el| match el {
            WindowRenderElement::Window(r) => match r.inner.texture() {
                WaylandSurfaceTexture::Texture(t) => {
                    let g = r.inner.geometry(s);
                    Some(crate::ghost::Part {
                        tex: t.clone(),
                        geo: Rectangle::new(g.loc - corner, g.size),
                        src: r.inner.src(),
                        transform: r.inner.transform(),
                        clip: Rectangle::new(r.clip.loc - corner, r.clip.size),
                        radius: r.radius,
                        tex_size: r.tex,
                    })
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    if !parts.is_empty() {
        e.decoration_state().last = Some(Box::new(crate::ghost::Picture { parts, scale, alpha, deco }));
    }
}

/// the windows gone from this screen, fading where they were (front first; faded ones let go)
fn ghost_elements<R>(renderer: &mut R, output: &Output, output_geo: Rectangle<i32, Logical>) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
{
    let scale = output.current_scale().fractional_scale();
    let screen = Rectangle::from_size(output_geo.size.to_physical_precise_round(scale));
    let ghosts = crate::ghost::on(output);
    let mut list = ghosts.0.borrow_mut();
    list.retain(|g| !g.done());
    let mut v = Vec::new();
    for g in list.iter_mut().rev() {
        let Some(pic) = g.pic.downcast_ref::<crate::ghost::Picture<R::TextureId>>() else { continue };
        if (pic.scale - scale).abs() > 1e-6 {
            continue;
        }
        let e = g.eased();
        let (k, fade) = g.look(e);
        // (from how see-through it was shown last: one half faded in came back whole (#591))
        let alpha = fade * pic.alpha;
        g.commit.increment();
        let corner = (g.at - output_geo.loc).to_physical_precise_round(scale);
        // (shrinking a little about its middle as shown, or minimised into the bar's point; on a
        // zoomed canvas it was shown smaller about its corner: the two as one scale about one point)
        let z = g.zoom;
        let kk = z * k;
        let fixed = g.to.map_or((z * g.size.w as f64 / 2.0, z * g.size.h as f64 / 2.0), |t| (t.x, t.y));
        let anchor = crate::ghost::about(fixed, k, z);
        let origin = ((g.at - output_geo.loc).to_f64() + Point::from(anchor)).to_physical(scale).to_i32_round();
        let k = kk;
        while g.ids.len() < pic.parts.len() + pic.deco.len() {
            g.ids.push(smithay::backend::renderer::element::Id::new());
        }
        let wrap = |el: WindowRenderElement<R>, v: &mut Vec<OutputRenderElements<R, WindowRenderElement<R>>>| {
            let grown = RescaleRenderElement::from_element(el, origin, Scale { x: k, y: k });
            let moved = RelocateRenderElement::from_element(grown, (0, 0), Relocate::Relative);
            if let Some(c) = CropRenderElement::from_element(moved, scale, screen) {
                v.push(OutputRenderElements::Preview(c));
            }
        };
        let mut frame_parts: Vec<WindowRenderElement<R>> = Vec::new();
        for (d, id) in pic.deco.iter().zip(g.ids.iter().skip(pic.parts.len())) {
            match d {
                crate::ghost::Deco::Title { buf, at, size } => {
                    if let Ok(t) = smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement::from_buffer(renderer, *at + corner.to_f64(), buf, Some(alpha), None, Some(*size), smithay::backend::renderer::element::Kind::Unspecified) {
                        frame_parts.push(WindowRenderElement::Title(t));
                    }
                }
                crate::ghost::Deco::Ring { geo, radius, width, color } => frame_parts.push(WindowRenderElement::Ring(crate::round::RoundBorder {
                    id: id.clone(), commit: g.commit, geo: Rectangle::new(geo.loc + corner, geo.size), radius: *radius, width: *width, color: *color, alpha,
                })),
                crate::ghost::Deco::Solid { geo, color } => frame_parts.push(WindowRenderElement::Decoration(smithay::backend::renderer::element::solid::SolidColorRenderElement::new(
                    id.clone(), Rectangle::new(geo.loc + corner, geo.size), g.commit, [color[0] * alpha, color[1] * alpha, color[2] * alpha, color[3] * alpha], smithay::backend::renderer::element::Kind::Unspecified,
                ))),
            }
        }
        for (p, id) in pic.parts.iter().zip(g.ids.iter()) {
            let el = crate::ghost::GhostElement::<R> {
                id: id.clone(),
                commit: g.commit,
                tex: p.tex.clone(),
                geo: Rectangle::new(p.geo.loc + corner, p.geo.size),
                src: p.src,
                transform: p.transform,
                alpha,
            };
            let rounded = crate::round::Rounded {
                inner: el,
                clip: Rectangle::new(p.clip.loc + corner, p.clip.size),
                radius: p.radius,
                tex: p.tex_size,
                solid: None,
                scale: Scale::from(scale),
            };
            wrap(WindowRenderElement::Ghost(rounded), &mut v);
        }
        // (its title bar and border, under its surfaces as they were drawn)
        for el in frame_parts { wrap(el, &mut v); }
    }
    v
}

/// the windows on a screen, the front one first: only those that belong to it (one sliding off
/// or reaching over the edge isn't drawn on the next screen), opening and resizing ones grown or
/// shrunk and faded as wm.rs has them this frame
fn window_elements<R>(
    renderer: &mut R,
    space: &Space<WindowElement>,
    output: &Output,
    output_geo: Rectangle<i32, Logical>,
    keep: &dyn Fn(&WindowElement) -> bool,
) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
{
    let scale = output.current_scale().fractional_scale();
    let name = output.name();
    let screen = Rectangle::from_size(output_geo.size.to_physical_precise_round(scale));
    let mut v = Vec::new();
    // (Desktop mode: where a dragged window would snap to, shown under it, over the rest)
    let mut snap = crate::desk::preview_for(&name, scale).and_then(|(id, rect, buf)| {
        let at = (rect.loc - output_geo.loc).to_physical_precise_round::<_, i32>(scale).to_f64();
        smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at,
            &buf,
            None,
            None,
            Some(rect.size),
            smithay::backend::renderer::element::Kind::Unspecified,
        )
        .ok()
        .map(|el| (id, el))
    });
    let drag_id = snap.as_ref().map(|s| s.0);
    let snap_el = |snap: &mut Option<(u64, smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement<R>)>| {
        snap.take().map(|(_, el)| OutputRenderElements::Space(SpaceRenderElements::Element(Wrap::from(WindowRenderElement::Title(el)))))
    };
    // (front to back: the dragged window drawn, the preview goes next)
    let mut passed = false;
    let all = space.elements().collect::<Vec<_>>();
    for (i, e) in all.iter().copied().enumerate().rev() {
        if passed {
            v.extend(snap_el(&mut snap));
        }
        let (Some(loc), Some(bbox)) = (space.element_location(e), space.element_bbox(e)) else { continue };
        if !output_geo.overlaps(bbox) {
            continue;
        }
        // (a window drawn on its home screen only; one being dragged on each screen it's over)
        if e.home().is_some_and(|h| h != name) && !e.held() || !keep(e) {
            continue;
        }
        let box_at = loc - output_geo.loc;
        let at = (box_at - SpaceElement::geometry(e).loc).to_physical_precise_round(scale);
        let fx = e.fx();
        let alpha = fx.map_or(1.0, |f| f.alpha) * e.opacity();
        // (see-through, over another window: that one is behind it too, not the wallpaper alone)
        let over = all[..i].iter().any(|u| space.element_bbox(u).is_some_and(|b| b.overlaps(bbox) && output_geo.overlaps(b)) && !(u.home().is_some_and(|h| h != name) && !u.held()) && keep(u));
        let grown = fx.filter(|f| (f.sx - 1.0).abs() > 1e-3 || (f.sy - 1.0).abs() > 1e-3).map(|f| (f.sx, f.sy, (box_at.to_f64() + f.anchor).to_physical(scale).to_i32_round::<i32>().to_f64()));
        crate::behind::window(crate::wm::win_id(e), over, grown);
        let elements: Vec<WindowRenderElement<R>> = AsRenderElements::<R>::render_elements(e, renderer, at, Scale::from(scale), alpha);
        keep_picture(e, &elements, box_at.to_physical_precise_round(scale), scale, alpha);
        match fx {
            Some(f) if (f.sx - 1.0).abs() > 1e-3 || (f.sy - 1.0).abs() > 1e-3 => {
                let origin = (box_at.to_f64() + f.anchor).to_physical(scale).to_i32_round();
                for el in elements {
                    // (its glass is already where it's seen)
                    if let WindowRenderElement::Lens(l) = el {
                        v.push(OutputRenderElements::Lens(l));
                        continue;
                    }
                    let grown = RescaleRenderElement::from_element(el, origin, Scale { x: f.sx, y: f.sy });
                    let moved = RelocateRenderElement::from_element(grown, (0, 0), Relocate::Relative);
                    if let Some(c) = CropRenderElement::from_element(moved, scale, screen) {
                        v.push(OutputRenderElements::Preview(c));
                    }
                }
            }
            _ => v.extend(elements.into_iter().map(|el| OutputRenderElements::Space(SpaceRenderElements::Element(Wrap::from(el))))),
        }
        crate::behind::window_done(v.len());
        if drag_id == Some(crate::wm::win_id(e)) {
            passed = true;
        }
    }
    // (the dragged window the last one here, or on another screen: under it, or over them all)
    if let Some(el) = snap_el(&mut snap) {
        if passed {
            v.push(el)
        } else {
            v.insert(0, el);
            crate::behind::shifted(1);
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
pub fn render_output<'a, 'd, R>(
    output: &'a Output,
    space: &'a Space<WindowElement>,
    custom_elements: impl IntoIterator<Item = CustomRenderElements<R>>,
    renderer: &'a mut R,
    framebuffer: &'a mut R::Framebuffer<'_>,
    damage_tracker: &'d mut OutputDamageTracker,
    age: usize,
    show_window_preview: bool,
    // (the part of it shown over the whole screen: zoom.rs)
    zoomed: Option<Rectangle<f64, Physical>>,
) -> Result<RenderOutputResult<'d>, OutputDamageTrackerError<R::Error>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer + Offscreen<GlesTexture> + Bind<GlesTexture>,
    R::TextureId: Clone + Send + 'static,
{
    if let Some(part) = zoomed {
        let (scene, clear) = output_elements(output, space, [], renderer, show_window_preview);
        if let Some((el, states)) = crate::zoom::picture(renderer, output, &scene, clear, part) {
            let mut all: Vec<OutputRenderElements<R, WindowRenderElement<R>>> = custom_elements.into_iter().map(OutputRenderElements::from).collect();
            all.push(OutputRenderElements::Zoom(el));
            let mut r = damage_tracker.render_output(renderer, framebuffer, age, &all, clear)?;
            r.states.states.extend(states.states);
            return Ok(r);
        }
    }
    let (elements, clear_color) =
        output_elements(output, space, custom_elements, renderer, show_window_preview);
    damage_tracker.render_output(renderer, framebuffer, age, &elements, clear_color)
}

thread_local! {
    /// the wallpaper of the screen being drawn, while its windows are (title bars blur it)
    pub static WALL: std::cell::RefCell<Option<Wall>> = const { std::cell::RefCell::new(None) };
}

/// a screen's wallpaper: the front panel on its background layer that covers the screen
#[derive(Clone)]
pub struct Wall {
    pub surface: smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    /// where it's drawn, on the screen (physical, from the screen's corner)
    pub rect: smithay::utils::Rectangle<i32, smithay::utils::Physical>,
}

fn wallpaper(output: &Output) -> Option<Wall> {
    let scale = output.current_scale().fractional_scale();
    let map = layer_map_for_output(output);
    let size = output.current_mode().map(|m| output.current_transform().transform_size(m.size).to_f64().to_logical(scale))?;
    let found = map.layers().rev().filter(|l| l.layer() == Layer::Background).find_map(|l| {
        let loc = layer_origin(&map, l);
        let g = map.layer_geometry(l)?;
        // (most of the screen: a wallpaper, not a small panel down there)
        if (g.size.w as f64) < size.w * 0.9 || (g.size.h as f64) < size.h * 0.9 {
            return None;
        }
        let rect = smithay::utils::Rectangle::<i32, smithay::utils::Logical>::new(loc, l.bbox().size).to_physical_precise_round(scale);
        Some(Wall { surface: l.wl_surface().clone(), rect })
    });
    found
}

/// where a panel's own surface is (its top-left corner on its screen). Smithay's layer_geometry
/// is the box round all of it, its pieces that stick out included (a shadow above a bar): drawn
/// or clicked from there, the whole panel moved by them (Monolith's bar went 26 px up)
pub fn layer_origin(map: &LayerMap, layer: &LayerSurface) -> Point<i32, Logical> {
    map.layer_geometry(layer).map(|g| g.loc - layer.bbox().loc).unwrap_or_default()
}

/// the panels of these layers on a screen, the front one first (the layers in the order given)
/// `glass`: the picture their see-through parts show a piece of (None: panels under the windows,
/// with the wallpaper alone behind them)
fn layer_elements<R>(
    renderer: &mut R,
    output: &Output,
    layers: &[Layer],
    glass: Option<crate::behind::Level>,
) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
{
    let scale = output.current_scale().fractional_scale();
    // (found before the panels are gone through: it looks through them itself, and looking again
    // from inside never came back)
    let wall = if glass.is_some() && crate::behind::can() { wallpaper(output) } else { None };
    let map = layer_map_for_output(output);
    let mut v = Vec::new();
    for want in layers {
        for surface in map.layers().rev().filter(|l| l.layer() == *want) {
            let loc = layer_origin(&map, surface);
            let at: Point<i32, Physical> = loc.to_physical_precise_round(scale);
            v.extend(
                AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(
                    surface,
                    renderer,
                    at,
                    Scale::from(scale),
                    1.0,
                )
                .into_iter()
                .map(|e| OutputRenderElements::Space(SpaceRenderElements::Surface(e))),
            );
            // (right under it: what's really behind its glass and its blurred parts)
            if let Some(level) = glass {
                v.extend(panel_glass(renderer, output, level, surface.wl_surface(), at, scale, &wall));
            }
        }
    }
    v
}

/// a panel's pieces of the picture behind it: its panes of glass (Monolith's shell, glass.rs),
/// or the parts it asked to have blurred (ext-background-effect, blur.rs), in that order. Where
/// that picture can't be had (the screen is on another graphics card than draws it) a pane gets
/// the wallpaper under it, blurred, as a see-through title bar has: never a clear hole
fn panel_glass<R>(
    renderer: &mut R,
    output: &Output,
    level: crate::behind::Level,
    surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    at: Point<i32, Physical>,
    scale: f64,
    wall: &Option<Wall>,
) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + smithay::backend::renderer::Texture + 'static,
{
    use crate::glass::{Look, Pane};
    let (panes, look) = match crate::glass::of(surface) {
        Some(a) => (a.panes, a.look),
        None => {
            let Some(size) = smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| s.surface_size()).flatten() else { return Vec::new() };
            let parts = crate::blur::parts(surface, Rectangle::from_size(size));
            if parts.is_empty() {
                return Vec::new();
            }
            let far = crate::titlebar::look().as_ref().map_or(24.0, |l| l.behind);
            let flat = |r: &Rectangle<i32, Logical>| Pane { x: r.loc.x as f32, y: r.loc.y as f32, w: r.size.w as f32, h: r.size.h as f32, r: 0.0, k: 1.0, rows: None, lens: false, corner: (0.0, 0.0), ears: None, cut: 0, all: false };
            (parts.iter().map(flat).collect(), Look { frost: far / 2.0, vivid: 1.0, tint: [0.0; 3], mix: 0.0, dark: true, limit: 0.0 })
        }
    };
    if panes.is_empty() || !crate::behind::can() {
        return Vec::new();
    }
    #[derive(Default)]
    struct Kept(std::cell::RefCell<(Vec<crate::behind::Mine>, Vec<crate::shell::ssd::Under>)>);
    // (the surface's own box: nothing of its glass past it)
    let within = smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| s.surface_size())
        .flatten()
        .map(|size| Rectangle::<i32, Physical>::new(at, size.to_f64().to_physical(scale).to_i32_round()));
    let screen = crate::behind::size_of(output);
    smithay::wayland::compositor::with_states(surface, |st| {
        let kept = st.data_map.get_or_insert(Kept::default);
        let mut kept = kept.0.borrow_mut();
        let (mine, under) = &mut *kept;
        mine.resize_with(panes.len(), Default::default);
        under.resize_with(panes.len(), || (smithay::backend::renderer::element::Id::new(), Default::default(), None));
        let mut v = Vec::new();
        for ((p, mine), under) in panes.iter().zip(mine.iter_mut()).zip(under.iter_mut()) {
            let b = Rectangle::<f64, Physical>::new((at.x as f64 + p.x as f64 * scale, at.y as f64 + p.y as f64 * scale).into(), (p.w as f64 * scale, p.h as f64 * scale).into());
            if let Some(l) = crate::behind::lens(renderer, output, level, mine, b, p, &look, scale, 1.0, within) {
                v.push(OutputRenderElements::Lens(l));
                continue;
            }
            // (a blur can't fade: only under a pane that's nearly all there)
            if p.k < 0.6 || p.cut > 0 {
                continue;
            }
            let Some(geo) = crate::behind::shown(b, p, scale, screen).and_then(|g| match within {
                Some(w) => g.intersection(w),
                None => Some(g),
            }) else {
                continue;
            };
            let was = WALL.with(|w| w.replace(wall.clone()));
            let r = if p.rows.is_some() { 0.0 } else { p.r * scale as f32 };
            let g = crate::shell::glass_under::<R>(renderer, geo, (r, r), look.frost * 2.0 * scale as f32, 1.0, under);
            WALL.with(|w| *w.borrow_mut() = was);
            if let Some(g) = g {
                v.push(OutputRenderElements::Window(Wrap::from(WindowRenderElement::Glass(g))));
            }
        }
        v
    })
}
