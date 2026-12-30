//! The window of the app without a screen: Slint draws the same scene with the same renderer into memory.
use crate::{
    card::{self, Card, Fetch},
    ui,
};
use anyhow::{Context, Result};
use slint::{
    ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel, Window,
    platform::{
        self, Platform, Renderer, WindowAdapter, WindowEvent,
        femtovg_renderer::FemtoVGWGPURenderer,
        software_renderer::{RepaintBufferType, SoftwareRenderer},
    },
};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::BufWriter,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};
use wgpu::*;

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// What draws, and what it draws on.
#[expect(clippy::large_enum_variant, reason = "there is one of them")]
enum Draws {
    Card(FemtoVGWGPURenderer, Texture),
    Processor(SoftwareRenderer, RefCell<Vec<Rgb8Pixel>>),
}

struct Surface {
    window: Window,
    draws: Draws,
    size: Cell<PhysicalSize>,
    /// How often the window wanted to be drawn.
    wishes: Cell<u32>,
}

impl WindowAdapter for Surface {
    fn window(&self) -> &Window {
        &self.window
    }
    fn renderer(&self) -> &dyn Renderer {
        match &self.draws {
            Draws::Card(own, _) => own,
            Draws::Processor(own, _) => own,
        }
    }
    fn size(&self) -> PhysicalSize {
        self.size.get()
    }
    fn request_redraw(&self) {
        self.wishes.set(self.wishes.get() + 1);
    }
}

struct Headless {
    surface: Rc<Surface>,
    clock: Rc<Clock>,
}

/// The time of what Slint moves itself: the real one, or one that is set.
struct Clock {
    begins: Instant,
    set: Cell<Option<Duration>>,
}

impl Platform for Headless {
    fn duration_since_start(&self) -> Duration {
        let real = self.clock.begins.elapsed();
        self.clock.set.get().unwrap_or(real)
    }
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.surface.clone())
    }
    /// The clipboard of the computer stays as it is.
    #[cfg(test)]
    fn set_clipboard_text(&self, text: &str, _: platform::Clipboard) {
        COPIED.set(Some(text.into()));
    }
}

#[cfg(test)]
thread_local! {
    static COPIED: std::cell::RefCell<Option<String>> = const { RefCell::new(None) };
}

/// What was put on the clipboard last, once.
#[cfg(test)]
pub fn copied() -> Option<String> {
    COPIED.take()
}

pub struct Paper {
    surface: Rc<Surface>,
    clock: Rc<Clock>,
    /// The processor needs none.
    pub card: Option<Card>,
    pub name: String,
}

impl Paper {
    /// Stands in for the screen from now on. `size`: pixels of the window, `scale` of the picture for each.
    pub fn new(size: [u32; 2], scale: f32) -> Result<(Self, ui::App)> {
        let (instance, card, name) = card::any()?;
        let [width, height] = pixels(size, scale);
        let texture = card.device.create_texture(&TextureDescriptor {
            label: Some("window"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: FORMAT,
            dimension: TextureDimension::D2,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            sample_count: 1,
            mip_level_count: 1,
            view_formats: &[],
        });
        let (device, queue) = (card.device.clone(), card.queue.clone());
        let renderer = FemtoVGWGPURenderer::new(instance, device, queue)?;
        Self::with(
            Draws::Card(renderer, texture),
            size,
            scale,
            Some(card),
            name,
        )
    }

    /// The same for a window that no graphics card draws.
    pub fn by_processor(size: [u32; 2], scale: f32) -> Result<(Self, ui::App)> {
        let [width, height] = pixels(size, scale);
        let white = Rgb8Pixel::new(255, 255, 255);
        let pixels = RefCell::new(vec![white; (width * height) as usize]);
        let kept = RepaintBufferType::ReusedBuffer;
        let renderer = SoftwareRenderer::new_with_repaint_buffer_type(kept);
        let name = "the processor".into();
        Self::with(
            Draws::Processor(renderer, pixels),
            size,
            scale,
            Card::apart().ok(),
            name,
        )
    }

    fn with(
        draws: Draws,
        size: [u32; 2],
        scale: f32,
        card: Option<Card>,
        name: String,
    ) -> Result<(Self, ui::App)> {
        let [width, height] = pixels(size, scale);
        let surface = Rc::new_cyclic(|weak| Surface {
            window: Window::new(weak.clone() as _),
            draws,
            size: Cell::new(PhysicalSize::new(width, height)),
            wishes: Cell::default(),
        });
        let clock = Rc::new(Clock {
            begins: Instant::now(),
            set: Cell::default(),
        });
        platform::set_platform(Box::new(Headless {
            surface: surface.clone(),
            clock: clock.clone(),
        }))?;
        let ui = ui::App::new()?;
        ui.show()?;
        let window = ui.window();
        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        window.dispatch_event(WindowEvent::Resized {
            size: surface.size().to_logical(scale),
        });
        let paper = Self {
            surface,
            clock,
            card,
            name,
        };
        Ok((paper, ui))
    }

    /// The card, where there has to be one.
    pub fn card(&self) -> &Card {
        self.card.as_ref().expect("a computer with a graphics card")
    }

    /// From now on time is what is said here: a row of pictures is then the same every time.
    pub fn set_time(&self, seconds: f64) {
        self.clock.set.set(Some(Duration::from_secs_f64(seconds)));
        platform::update_timers_and_animations();
    }

    /// Another window from now on, as after a full screen. The processor draws it.
    #[cfg(test)]
    pub fn resize(&self, ui: &ui::App, size: [u32; 2]) {
        let scale = ui.window().scale_factor();
        let [width, height] = pixels(size, scale);
        if let Draws::Processor(_, own) = &self.surface.draws {
            let white = Rgb8Pixel::new(255, 255, 255);
            own.replace(vec![white; (width * height) as usize]);
        }
        let size = PhysicalSize::new(width, height);
        self.surface.size.set(size);
        ui.window().dispatch_event(WindowEvent::Resized {
            size: size.to_logical(scale),
        });
    }

    /// Draws the window. The graphics card may still be at it afterwards.
    pub fn draw(&self) -> Result<()> {
        platform::update_timers_and_animations();
        match &self.surface.draws {
            Draws::Card(own, texture) => own.render_to_texture(texture)?,
            Draws::Processor(own, pixels) => {
                let row = self.surface.size.get().width as usize;
                own.render(&mut pixels.borrow_mut(), row);
            }
        }
        Ok(())
    }

    /// From now on the processor draws the whole window every time. Otherwise it draws what has changed over what is there,
    /// and the edges of a line show where the last such places ended.
    pub fn draw_all(&self) {
        if let Draws::Processor(own, _) = &self.surface.draws {
            own.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        }
    }

    /// How often the window wanted to be drawn since the last question.
    pub fn wishes(&self) -> u32 {
        self.surface.wishes.take()
    }

    /// Waits until the graphics card has done everything.
    pub fn finish(&self) -> Result<()> {
        if let Some(card) = &self.card {
            card.device.poll(PollType::wait_indefinitely())?;
        }
        Ok(())
    }

    /// What the processor drew last, row by row.
    #[cfg(test)]
    pub fn pixels(&self) -> Vec<[u8; 3]> {
        let Draws::Processor(_, pixels) = &self.surface.draws else {
            panic!("it is on the graphics card")
        };
        let pixels = pixels.borrow();
        pixels.iter().map(|own| [own.r, own.g, own.b]).collect()
    }

    /// Writes what was drawn last.
    pub fn write(&self, file: &Path) -> Result<()> {
        let out = File::create(file).with_context(|| format!("cannot write {}", file.display()))?;
        let PhysicalSize { width, height, .. } = self.surface.size.get();
        let mut encoder = png::Encoder::new(BufWriter::new(out), width, height);
        encoder.set_depth(png::BitDepth::Eight);
        match &self.surface.draws {
            Draws::Card(_, texture) => {
                let own = Fetch::new(self.card(), texture).take()?;
                encoder.set_color(png::ColorType::Rgba);
                encoder.write_header()?.write_image_data(own.as_bytes())?;
            }
            Draws::Processor(_, pixels) => {
                let pixels = pixels.borrow();
                let own: Vec<u8> = pixels
                    .iter()
                    .flat_map(|own| [own.r, own.g, own.b])
                    .collect();
                encoder.set_color(png::ColorType::Rgb);
                encoder.write_header()?.write_image_data(&own)?;
            }
        }
        Ok(())
    }
}

fn pixels(size: [u32; 2], scale: f32) -> [u32; 2] {
    size.map(|side| (side as f32 * scale).round() as u32)
}
