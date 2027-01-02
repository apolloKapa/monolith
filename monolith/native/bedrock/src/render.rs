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
    Hdr=crate::hdr::HdrElement,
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
            Self::Hdr(arg0) => f.debug_tuple("Hdr").field(arg0).finish(),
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
    let _part = crate::part::span(0);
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
        let overlay = layer_elements(renderer, output, &[Layer::Overlay], Some(crate::behind::Level::UnderPanels), space.output_geometry(output));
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
        let over = layer_elements(renderer, output, &[Layer::Overlay], Some(under), space.output_geometry(output));
        output_render_elements.extend(over);
        if growing.is_some() { crate::behind::cut(output, under, output_render_elements.len()); }
        if let (Some(output_geo), Some(g)) = (space.output_geometry(output), growing.as_ref()) {
            output_render_elements.extend(window_elements(renderer, space, output, output_geo, &|e| e != g && e.over_full()));
            output_render_elements.extend(window_elements(renderer, space, output, output_geo, &|e| e == g));
        }
        let top = layer_elements(renderer, output, &[Layer::Top], Some(crate::behind::Level::UnderPanels), space.output_geometry(output));
        output_render_elements.extend(top);
        // (what's behind the panels' glass: all from here on, the windows and what's under them)
        crate::behind::cut(output, crate::behind::Level::UnderPanels, output_render_elements.len());
        if let Some(output_geo) = space.output_geometry(output) {
            output_render_elements.extend(ghost_elements(renderer, output, output_geo, None, None));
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
        let lower = layer_elements(renderer, output, &[Layer::Bottom, Layer::Background], None, space.output_geometry(output));
        output_render_elements.extend(lower);

        let _behind = crate::part::span(3);
        crate::behind::draw(renderer, output, &output_render_elements, CLEAR_COLOR);
        drop(_behind);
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
                        clip: if r.clip == crate::round::uncut() { r.clip } else { Rectangle::new(r.clip.loc - corner, r.clip.size) },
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

/// a piece round a window `whole` large (its border, its corners' box) as it is round the `strip` of it shown
fn drawn_in(r: Rectangle<i32, Physical>, whole: Rectangle<i32, Physical>, strip: Option<Rectangle<i32, Physical>>) -> Rectangle<i32, Physical> {
    let Some(s) = strip else { return r };
    let (top, low) = (s.loc.y, whole.size.h - s.loc.y - s.size.h);
    // (each end moves with the strip's, its thickness kept: a bar over it or under it whole)
    if r.loc.y + r.size.h <= 0 {
        Rectangle::new((r.loc.x, r.loc.y + top).into(), r.size)
    } else if r.loc.y >= whole.size.h {
        Rectangle::new((r.loc.x, r.loc.y - low).into(), r.size)
    } else {
        Rectangle::new((r.loc.x, r.loc.y + top).into(), (r.size.w, (r.size.h - top - low).max(0)).into())
    }
}

/// what a window showed before it changed size, where its new picture (`new` large) ends before its
/// frame (`cut`, from its box's corner) does: each piece, and the strip of the screen it's for. At
/// its own size too, unless it doesn't reach either. And over the new one while that comes up (`mix`)
fn before_elements<R>(e: &WindowElement, corner: Point<i32, Physical>, new: Size<i32, Physical>, cut: Rectangle<f64, Logical>, scale: f64, alpha: f32, mix: f32) -> Vec<(WindowRenderElement<R>, Rectangle<i32, Physical>)>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
{
    let top = (crate::desk::bar_h(e) as f64 * scale).round() as i32;
    let mut st = e.decoration_state();
    let radius = (st.radius * scale) as f32;
    let Some(b) = st.before.as_mut() else { return Vec::new() };
    let Some(pic) = b.pic.downcast_ref::<crate::ghost::Picture<R::TextureId>>().filter(|p| (p.scale - scale).abs() < 1e-6) else { return Vec::new() };
    let old: Size<i32, Physical> = b.size.to_physical_precise_round(scale);
    // (how far what's shown reaches, from its corner)
    let now: Size<i32, Physical> = Size::<f64, Logical>::from((cut.loc.x + cut.size.w, cut.loc.y + cut.size.h)).to_physical(scale).to_i32_round();
    let clip = Rectangle::<i32, Physical>::new(corner + cut.loc.to_physical(scale).to_i32_round(), cut.size.to_physical(scale).to_i32_round());
    b.commit.increment();
    let mut v = Vec::new();
    // (the strip at its right, all the way down; the one under it; and over the new picture)
    let (ow, oh) = (now.w.min(new.w).min(old.w), now.h.min(new.h).min(old.h));
    for (i, (x, y, w, h)) in [(new.w, top, now.w - new.w, now.h - top), (0, new.h, now.w.min(new.w), now.h - new.h), (0, top, ow, oh - top)].into_iter().enumerate() {
        let alpha = if i == 2 { alpha * (1.0 - mix) } else { alpha };
        if w <= 0 || h <= 0 || alpha <= 0.0 {
            continue;
        }
        let strip = Rectangle::new((corner.x + x, corner.y + y).into(), (w, h).into());
        let fit = |need: i32, have: i32| (need as f64 / have.max(1) as f64).max(1.0);
        let (kx, ky) = if i == 2 { (1.0, 1.0) } else { (fit(x + w, old.w), fit(y + h, old.h)) };
        for (n, p) in pic.parts.iter().enumerate().filter(|(_, p)| p.clip != crate::round::uncut()) {
            let n = n * 3 + i;
            while b.ids.len() <= n {
                b.ids.push(smithay::backend::renderer::element::Id::new());
            }
            let geo = Rectangle::<i32, Physical>::new(
                (corner.x + (p.geo.loc.x as f64 * kx).round() as i32, corner.y + (p.geo.loc.y as f64 * ky).round() as i32).into(),
                ((p.geo.size.w as f64 * kx).round() as i32, (p.geo.size.h as f64 * ky).round() as i32).into(),
            );
            let el = crate::ghost::GhostElement::<R> { id: b.ids[n].clone(), commit: b.commit, tex: p.tex.clone(), geo, src: p.src, transform: p.transform, alpha };
            let el = crate::round::Rounded { inner: el, clip, radius, tex: p.tex_size, solid: None, scale: Scale::from(scale) };
            v.push((WindowRenderElement::Ghost(el), strip));
        }
    }
    v
}

/// the windows gone from this screen, fading where they were (front first; faded ones let go);
/// `layer`: the panels gone from that layer instead
fn ghost_elements<R>(renderer: &mut R, output: &Output, output_geo: Rectangle<i32, Logical>, layer: Option<Layer>, glass: Option<crate::behind::Level>) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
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
    for g in list.iter_mut().rev().filter(|g| g.layer == layer) {
        let Some(pic) = g.pic.downcast_ref::<crate::ghost::Picture<R::TextureId>>() else { continue };
        if (pic.scale - scale).abs() > 1e-6 {
            continue;
        }
        let e = g.eased();
        let l = g.look(e, output_geo);
        // (from how see-through it was shown last: one half faded in came back whole (#591))
        let alpha = l.alpha * pic.alpha;
        g.commit.increment();
        let corner = (g.at - output_geo.loc).to_physical_precise_round(scale);
        // (shrinking a little about its middle as shown, or minimised into the bar's point; on a
        // zoomed canvas it was shown smaller about its corner: the two as one scale about one point)
        let z = g.zoom;
        let fixed = g.to.map_or((z * g.size.w as f64 / 2.0, z * g.size.h as f64 / 2.0), |t| (t.x, t.y));
        let anchor = (crate::ghost::about(fixed, l.sx, z).0, crate::ghost::about(fixed, l.sy, z).1);
        let origin = ((g.at - output_geo.loc).to_f64() + Point::from(anchor)).to_physical(scale).to_i32_round();
        let k = Scale { x: z * l.sx, y: z * l.sy };
        let by: Point<i32, Physical> = Point::<f64, Logical>::from(l.by).to_physical(scale).to_i32_round();
        while g.ids.len() < pic.parts.len() + pic.deco.len() {
            g.ids.push(smithay::backend::renderer::element::Id::new());
        }
        // (uncovered the other way round: the strip of it still shown, its frame round that)
        let whole = Rectangle::<i32, Physical>::new((0, 0).into(), g.size.to_physical_precise_round(scale));
        let strip = crate::moves::strip(g.size.to_f64(), l.show).map(|s| Rectangle::<i32, Physical>::new(s.loc.to_physical(scale).to_i32_round(), s.size.to_physical(scale).to_i32_round()));
        let bound = |r: Rectangle<i32, Physical>| {
            let b = crate::behind::grow(Rectangle::new(r.loc + corner, r.size).to_f64(), (k.x, k.y, origin.to_f64()));
            screen.intersection(Rectangle::new(b.loc + by.to_f64(), b.size).to_i32_round())
        };
        let inside = match strip { Some(s) => bound(s), None => Some(screen) };
        let wrap = |el: WindowRenderElement<R>, within: Option<Rectangle<i32, Physical>>, v: &mut Vec<OutputRenderElements<R, WindowRenderElement<R>>>| {
            let Some(within) = within else { return };
            let grown = RescaleRenderElement::from_element(el, origin, k);
            let moved = RelocateRenderElement::from_element(grown, by, Relocate::Relative);
            if let Some(c) = CropRenderElement::from_element(moved, scale, within) {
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
                crate::ghost::Deco::Ring { geo, radius, width, color } => {
                    let geo = drawn_in(*geo, whole, strip);
                    let radius = if strip.is_some() { radius.min(geo.size.h as f32 / 2.0) } else { *radius };
                    frame_parts.push(WindowRenderElement::Ring(crate::round::RoundBorder {
                        id: id.clone(), commit: g.commit, geo: Rectangle::new(geo.loc + corner, geo.size), radius, width: *width, color: *color, alpha,
                    }))
                }
                crate::ghost::Deco::Solid { geo, color } => frame_parts.push(WindowRenderElement::Decoration(smithay::backend::renderer::element::solid::SolidColorRenderElement::new(
                    id.clone(), { let geo = drawn_in(*geo, whole, strip); Rectangle::new(geo.loc + corner, geo.size) }, g.commit, [color[0] * alpha, color[1] * alpha, color[2] * alpha, color[3] * alpha], smithay::backend::renderer::element::Kind::Unspecified,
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
                clip: if p.clip == crate::round::uncut() { p.clip } else { let c = drawn_in(p.clip, whole, strip); Rectangle::new(c.loc + corner, c.size) },
                radius: p.radius,
                tex: p.tex_size,
                solid: None,
                scale: Scale::from(scale),
            };
            wrap(WindowRenderElement::Ghost(rounded), inside, &mut v);
        }
        // (its title bar and border, under its surfaces as they were drawn)
        for el in frame_parts {
            let within = if matches!(el, WindowRenderElement::Title(_)) { inside } else { Some(screen) };
            wrap(el, within, &mut v);
        }
        // (a panel's blur and its glass go with it: gone at once, what's behind it jumped into focus)
        if let (Some(level), Some((panes, look))) = (glass, g.glass.as_ref()) {
            g.mine.resize_with(panes.len(), Default::default);
            let way = (k.x, k.y, origin.to_f64());
            let from = (corner + by).to_f64();
            for (p, mine) in panes.iter().zip(g.mine.iter_mut()) {
                let b = Rectangle::<f64, Physical>::new((from.x + p.x as f64 * scale, from.y + p.y as f64 * scale).into(), (p.w as f64 * scale, p.h as f64 * scale).into());
                let b = crate::behind::grow(b, (way.0, way.1, way.2 + by.to_f64()));
                if let Some(l) = crate::behind::lens(renderer, output, level, mine, b, &grown_pane(p, way), look, scale, alpha, inside.or(Some(Rectangle::default()))) {
                    v.push(OutputRenderElements::Lens(l));
                }
            }
        }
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
    let _part = crate::part::span(2);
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
        let fx = e.fx();
        // (sliding in or out: all of it, its glass too, that far from its place)
        let by = fx.map_or((0, 0), |f| (f.by.0.round() as i32, f.by.1.round() as i32));
        let box_at = loc - output_geo.loc + Point::from(by);
        let at = (box_at - SpaceElement::geometry(e).loc).to_physical_precise_round(scale);
        let alpha = fx.map_or(1.0, |f| f.alpha) * e.opacity();
        // (see-through, over another window: that one is behind it too, not the wallpaper alone)
        let over = all[..i].iter().any(|u| space.element_bbox(u).is_some_and(|b| b.overlaps(bbox) && output_geo.overlaps(b)) && !(u.home().is_some_and(|h| h != name) && !u.held()) && keep(u));
        let grown = fx.filter(|f| (f.sx - 1.0).abs() > 1e-3 || (f.sy - 1.0).abs() > 1e-3).map(|f| (f.sx, f.sy, (box_at.to_f64() + f.anchor).to_physical(scale).to_i32_round::<i32>().to_f64()));
        crate::behind::window(crate::wm::win_id(e), over, grown);
        let elements: Vec<WindowRenderElement<R>> = AsRenderElements::<R>::render_elements(e, renderer, at, Scale::from(scale), alpha);
        let corner: Point<i32, Physical> = box_at.to_physical_precise_round(scale);
        keep_picture(e, &elements, corner, scale, alpha);
        match fx {
            Some(f) if (f.sx - 1.0).abs() > 1e-3 || (f.sy - 1.0).abs() > 1e-3 || f.cut.is_some() => {
                let origin = (box_at.to_f64() + f.anchor).to_physical(scale).to_i32_round();
                // (a part of it shown: nothing of it past that, and where its new picture ends
                // before its frame does, what was there till now)
                let mine = Rectangle::<i32, Physical>::new(corner, SpaceElement::geometry(e).size.to_physical_precise_round(scale));
                let mut rest = f.cut.map(|c| (c, before_elements::<R>(e, corner, mine.size, c, scale, alpha, f.mix))).into_iter();
                let bound = |cut: Rectangle<i32, Physical>| screen.intersection(crate::behind::grow(cut.to_f64(), (f.sx, f.sy, origin.to_f64())).to_i32_round());
                let mut left = None;
                let mut put = |el: WindowRenderElement<R>, within: Option<Rectangle<i32, Physical>>, v: &mut Vec<_>| {
                    let Some(within) = within else { return };
                    let grown = RescaleRenderElement::from_element(el, origin, Scale { x: f.sx, y: f.sy });
                    let moved = RelocateRenderElement::from_element(grown, (0, 0), Relocate::Relative);
                    if let Some(c) = CropRenderElement::from_element(moved, scale, within) {
                        v.push(OutputRenderElements::Preview(c));
                    }
                };
                for el in elements {
                    // (right after its menus: under them, over its glass)
                    if !matches!(&el, WindowRenderElement::Window(r) if r.clip == crate::round::uncut()) {
                        if let Some((c, old)) = rest.next() {
                            let b = Rectangle::<i32, Physical>::new(corner + c.loc.to_physical(scale).to_i32_round(), c.size.to_physical(scale).to_i32_round());
                            left = Some(b);
                            for (el, part) in old { put(el, b.intersection(part).and_then(bound), &mut v); }
                        }
                    }
                    // (its glass is already where it's seen)
                    if let WindowRenderElement::Lens(l) = el {
                        v.push(OutputRenderElements::Lens(l));
                        continue;
                    }
                    let within = match (&el, left) {
                        (WindowRenderElement::Window(r), Some(_)) => r.clip.intersection(mine).and_then(bound),
                        (WindowRenderElement::Title(_), Some(b)) => bound(b),
                        _ => Some(screen),
                    };
                    put(el, within, &mut v);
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
    // (a screen in HDR, as udev.rs draws a real one: only ever the nested window's, for tests)
    if crate::hdr::on(&output.name()) {
        if let Some((el, states)) = crate::hdr::picture(renderer, output, &elements, clear_color) {
            let one: [OutputRenderElements<R, WindowRenderElement<R>>; 1] = [OutputRenderElements::Hdr(el)];
            let mut r = damage_tracker.render_output(renderer, framebuffer, age, &one, clear_color)?;
            r.states.states.extend(states.states);
            return Ok(r);
        }
    }
    let _part = crate::part::span(4);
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
    geo: Option<Rectangle<i32, Logical>>,
) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + 'static,
{
    let _part = crate::part::span(1);
    let scale = output.current_scale().fractional_scale();
    // (found before the panels are gone through: it looks through them itself, and looking again
    // from inside never came back)
    let wall = if glass.is_some() && crate::behind::can() { wallpaper(output) } else { None };
    let map = layer_map_for_output(output);
    let mut v = Vec::new();
    let screen = geo.map(|g| g.size).unwrap_or_default();
    for want in layers {
        // (those that just went, over the ones that stay)
        if let Some(g) = geo {
            v.extend(ghost_elements(renderer, output, g, Some(*want), glass));
        }
        for surface in map.layers().rev().filter(|l| l.layer() == *want) {
            let loc = layer_origin(&map, surface);
            let at: Point<i32, Physical> = loc.to_physical_precise_round(scale);
            // (coming in, and its picture kept for when it goes: moves.rs)
            if let Some(at_box) = map.layer_geometry(surface).filter(|_| crate::moves::mine(surface)) {
                let look = crate::moves::coming(surface, at_box, screen.to_f64());
                let (sx, sy, alpha, by) = look.map_or((1.0, 1.0, 1.0, (0, 0)), |l| (l.sx, l.sy, l.alpha, (l.by.0.round() as i32, l.by.1.round() as i32)));
                let strip = look.and_then(|l| crate::moves::strip(at_box.size.to_f64(), l.show));
                let by = Point::<i32, Logical>::from(by);
                let at: Point<i32, Physical> = (loc + by).to_physical_precise_round(scale);
                let corner: Point<i32, Physical> = (at_box.loc + by).to_physical_precise_round(scale);
                let origin: Point<i32, Physical> = ((at_box.loc + by).to_f64() + crate::moves::middle(at_box.size)).to_physical(scale).to_i32_round();
                let elements = AsRenderElements::<R>::render_elements::<WaylandSurfaceRenderElement<R>>(surface, renderer, at, Scale::from(scale), alpha);
                keep_panel(surface, &elements, at_box, corner, scale, alpha);
                let grown = (sx - 1.0).abs() > 1e-3 || (sy - 1.0).abs() > 1e-3;
                let whole = Rectangle::from_size(screen.to_physical_precise_round(scale));
                let strip = strip.map(|s| Rectangle::<i32, Physical>::new(corner + s.loc.to_physical(scale).to_i32_round(), s.size.to_physical(scale).to_i32_round()).intersection(whole).unwrap_or_default());
                if grown || strip.is_some() {
                    v.extend(elements.into_iter().filter_map(|e| {
                        let e = WindowRenderElement::Window(crate::round::Rounded { inner: e, clip: whole, radius: 0.0, tex: None, solid: None, scale: Scale::from(scale) });
                        let e = RelocateRenderElement::from_element(RescaleRenderElement::from_element(e, origin, Scale { x: sx, y: sy }), (0, 0), Relocate::Relative);
                        CropRenderElement::from_element(e, scale, strip.unwrap_or(whole)).map(OutputRenderElements::Preview)
                    }));
                } else {
                    v.extend(elements.into_iter().map(|e| OutputRenderElements::Space(SpaceRenderElements::Surface(e))));
                }
                if let Some(level) = glass {
                    v.extend(panel_glass(renderer, output, level, surface.wl_surface(), at, scale, &wall, alpha, grown.then(|| (sx, sy, origin.to_f64())), strip));
                }
                continue;
            }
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
                v.extend(panel_glass(renderer, output, level, surface.wl_surface(), at, scale, &wall, 1.0, None, None));
            }
        }
    }
    v
}

/// a panel's picture as drawn this frame kept, for when it goes (its textures held, not copied)
fn keep_panel<R>(l: &smithay::desktop::LayerSurface, elements: &[WaylandSurfaceRenderElement<R>], at: Rectangle<i32, Logical>, corner: Point<i32, Physical>, scale: f64, alpha: f32)
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    use smithay::backend::renderer::element::{surface::WaylandSurfaceTexture, Element};
    if !crate::moves::keeps() || elements.is_empty() {
        return;
    }
    let s = Scale::from(scale);
    let parts: Vec<crate::ghost::Part<R::TextureId>> = elements
        .iter()
        .filter_map(|e| match e.texture() {
            WaylandSurfaceTexture::Texture(t) => {
                let g = e.geometry(s);
                let geo = Rectangle::new(g.loc - corner, g.size);
                Some(crate::ghost::Part { tex: t.clone(), geo, src: e.src(), transform: e.transform(), clip: geo, radius: 0.0, tex_size: None })
            }
            _ => None,
        })
        .collect();
    if !parts.is_empty() {
        *crate::moves::panel(l).last.borrow_mut() = Some(crate::moves::Kept { pic: Box::new(crate::ghost::Picture { parts, scale, alpha, deco: Vec::new() }), at, glass: panel_panes(l.wl_surface()).filter(|_| crate::behind::can()) });
    }
}

/// a panel's panes of glass, or the parts it asked to have blurred, and how they look
fn panel_panes(surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface) -> Option<(Vec<crate::glass::Pane>, crate::glass::Look)> {
    use crate::glass::{Look, Pane};
    if let Some(a) = crate::glass::of(surface) {
        return Some((a.panes, a.look));
    }
    let size = smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| s.surface_size()).flatten()?;
    let parts = crate::blur::parts(surface, Rectangle::from_size(size), true);
    if parts.is_empty() {
        return None;
    }
    let far = crate::titlebar::look().as_ref().map_or(24.0, |l| l.behind);
    // (a box that goes on past the surface, square there: only what's on the surface shows)
    let flat = |p: &crate::blur::Part| Pane { x: p.of.loc.x as f32, y: p.of.loc.y as f32, w: p.of.size.w as f32, h: p.of.size.h as f32, r: p.r, k: 1.0, rows: None, lens: false, corner: (0.0, 0.0), ears: None, cut: 0, all: false };
    Some((parts.iter().map(flat).collect(), Look { frost: far / 2.0, vivid: 1.0, tint: [0.0; 3], mix: 0.0, dark: true, limit: 0.0 }))
}

/// a pane drawn larger or smaller with what it's a part of
fn grown_pane(p: &crate::glass::Pane, g: (f64, f64, Point<f64, Physical>)) -> crate::glass::Pane {
    let (kx, ky) = (g.0 as f32, g.1 as f32);
    crate::glass::Pane { x: p.x * kx, y: p.y * ky, w: p.w * kx, h: p.h * ky, r: p.r * kx.min(ky), rows: p.rows.map(|(a, b)| (a * ky, b * ky)), corner: (p.corner.0 * kx, p.corner.1), ..*p }
}

/// a panel's pieces of the picture behind it: its panes of glass (Monolith's shell, glass.rs),
/// or the parts it asked to have blurred (ext-background-effect, blur.rs), in that order. Where
/// that picture can't be had (the screen is on another graphics card than draws it) a pane gets
/// the wallpaper under it, blurred, as a see-through title bar has: never a clear hole.
/// `alpha`, `grown`, `strip` (the part of it shown): how it's drawn while it comes in (moves.rs)
#[allow(clippy::too_many_arguments)]
fn panel_glass<R>(
    renderer: &mut R,
    output: &Output,
    level: crate::behind::Level,
    surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    at: Point<i32, Physical>,
    scale: f64,
    wall: &Option<Wall>,
    alpha: f32,
    grown: Option<(f64, f64, Point<f64, Physical>)>,
    strip: Option<Rectangle<i32, Physical>>,
) -> Vec<OutputRenderElements<R, WindowRenderElement<R>>>
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Send + smithay::backend::renderer::Texture + 'static,
{
    use crate::glass::Pane;
    let Some((panes, look)) = panel_panes(surface) else { return Vec::new() };
    if panes.is_empty() || !crate::behind::can() {
        return Vec::new();
    }
    #[derive(Default)]
    struct Kept(std::cell::RefCell<(Vec<crate::behind::Mine>, Vec<crate::shell::ssd::Under>)>);
    // (the surface's own box: nothing of its glass past it)
    let within = smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| s.surface_size())
        .flatten()
        .map(|size| Rectangle::<i32, Physical>::new(at, size.to_f64().to_physical(scale).to_i32_round()))
        .map(|b| grown.map_or(b, |g| crate::behind::grow(b.to_f64(), g).to_i32_round()))
        .map(|b| strip.map_or(b, |s| b.intersection(s).unwrap_or_default()));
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
            let (b, p) = match grown {
                Some(g) => (crate::behind::grow(b, g), grown_pane(p, g)),
                None => (b, *p),
            };
            let p = &p;
            if let Some(l) = crate::behind::lens(renderer, output, level, mine, b, p, &look, scale, alpha, within) {
                v.push(OutputRenderElements::Lens(l));
                continue;
            }
            // (a blur can't fade: only under a pane that's nearly all there)
            if p.k * alpha < 0.6 || p.cut > 0 {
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
