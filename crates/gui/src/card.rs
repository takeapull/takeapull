//! The graphics card: whether there is one that can draw the window, and what is done where there is none.
//!
//! A window needs Metal, DirectX 12 or Vulkan. Without them the processor draws it, which costs little as long as only a
//! number changes here and there. So the rider then sits still, and whatever there is of a card draws him once: most systems
//! have one that is made of software. OpenGL is no way for him, because it cannot read the depth of a picture.
use anyhow::Result;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use wgpu::*;

#[derive(Clone)]
pub struct Card {
    pub device: Device,
    pub queue: Queue,
    /// The window is not drawn with it, so its pictures have to be fetched.
    pub apart: bool,
}

/// How a card is looked for. Whoever asks Windows for OpenGL as well gets a hidden window for it, whose thread hears nothing.
/// The end of a session waits for every window, so the program would be ended before it can tell the trainer.
fn ways() -> InstanceDescriptor {
    let own = InstanceDescriptor {
        backends: Backends::PRIMARY,
        ..InstanceDescriptor::new_without_display_handle()
    };
    own.with_env()
}

/// Whether there is a card for the window that is not made of software.
pub fn is_there() -> bool {
    // every Mac that this app runs on has one, and looking for it takes a moment
    if cfg!(target_os = "macos") {
        return true;
    }
    let ways = ways();
    let backends = ways.backends;
    let cards = pollster::block_on(Instance::new(ways).enumerate_adapters(backends));
    let mut kinds = cards.iter().map(|own| own.get_info().device_type);
    kinds.any(|own| own != DeviceType::Cpu)
}

/// Any card there is, for pictures that are not drawn in a window, and what it is called.
pub fn any() -> Result<(Instance, Card, String)> {
    let instance = Instance::new(ways());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    // The limits of the device that Slint makes for a window: what works here works there.
    let limits = Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_limits: limits,
        ..Default::default()
    }))?;
    let info = adapter.get_info();
    let name = format!("{}, {:?}", info.name, info.backend);
    let apart = false;
    Ok((
        instance,
        Card {
            device,
            queue,
            apart,
        },
        name,
    ))
}

impl Card {
    /// One that only draws the rider.
    pub fn apart() -> Result<Self> {
        let (_, own, _) = any()?;
        Ok(Self { apart: true, ..own })
    }
}

/// A picture on its way from a card.
pub struct Fetch {
    device: Device,
    buffer: Buffer,
    size: [u32; 2],
    /// Bytes from one row to the next.
    row: u32,
    is_there: Arc<AtomicBool>,
}

impl Fetch {
    pub fn new(card: &Card, texture: &Texture) -> Self {
        let size @ [width, height] = [texture.width(), texture.height()];
        // rows of a buffer begin at multiples of this
        let row = (4 * width).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = card.device.create_buffer(&BufferDescriptor {
            label: Some("picture"),
            size: u64::from(row) * u64::from(height),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let layout = TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        };
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout,
            },
            texture.size(),
        );
        card.queue.submit([encoder.finish()]);
        let is_there = Arc::new(AtomicBool::new(false));
        let told = is_there.clone();
        // an error comes to light when somebody looks at it
        buffer.map_async(MapMode::Read, .., move |_| {
            told.store(true, Ordering::Relaxed);
        });
        Self {
            device: card.device.clone(),
            buffer,
            size,
            row,
            is_there,
        }
    }

    /// Whether it has come. The card says nothing by itself.
    pub fn is_there(&self) -> bool {
        let _ = self.device.poll(PollType::Poll);
        self.is_there.load(Ordering::Relaxed)
    }

    /// It has not come yet, whatever the card says.
    #[cfg(test)]
    pub fn hold_back(&mut self) {
        self.is_there = Arc::default();
    }

    /// It is there after all.
    #[cfg(test)]
    pub fn let_come(&mut self) {
        self.is_there.store(true, Ordering::Relaxed);
    }

    /// Its pixels, however long that takes.
    pub fn take(self) -> Result<SharedPixelBuffer<Rgba8Pixel>> {
        self.device.poll(PollType::wait_indefinitely())?;
        let [width, height] = self.size;
        let mapped = self.buffer.get_mapped_range(..)?;
        let mut own = SharedPixelBuffer::new(width, height);
        let rows = own.make_mut_bytes().chunks_mut(4 * width as usize);
        let from = mapped.chunks(self.row as usize);
        rows.zip(from)
            .for_each(|(to, from)| to.copy_from_slice(&from[..to.len()]));
        Ok(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_asks_for_open_gl() {
        // whoever tries another way knows what it is for
        if Backends::from_env().is_none() {
            assert!(!ways().backends.contains(Backends::GL));
        }
        let own = Backends::METAL | Backends::DX12 | Backends::VULKAN;
        assert!(Backends::PRIMARY.contains(own));
    }
}
