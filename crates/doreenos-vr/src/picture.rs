//! The pictures SteamVR shows, kept on the graphics card.
//!
//! Each overlay has two: the new one is drawn into the one SteamVR isn't showing, then they swap.
//! Handing SteamVR plain pixels instead (`SetOverlayRaw`) made the panel blink at every change.
//!
//! The page's picture comes from Windows, which draws it on the graphics card, and never leaves
//! the card on its way to SteamVR.

#[cfg(not(windows))]
pub use elsewhere::{Capture, Card, Pictures};
#[cfg(windows)]
pub use on_windows::{Capture, Card, Pictures};

#[cfg(windows)]
mod on_windows {
    use crate::page::Item;
    use anyhow::Context;
    use std::ffi::c_void;
    use std::time::Duration;
    use windows::Foundation::TimeSpan;
    use windows::Graphics::Capture::{
        Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureSession,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device,
        ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1,
    };
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::Interface;

    /// Our own connection to the graphics card.
    pub struct Card {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
    }

    impl Card {
        /// `adapter` is the number of the graphics card SteamVR uses, or `None` for the first.
        /// It has to be the same one, or SteamVR can't read the pictures.
        pub fn new(adapter: Option<u32>) -> anyhow::Result<Card> {
            let (mut device, mut context) = (None, None);
            // SAFETY: plain Windows calls. The two results are written before the call returns.
            unsafe {
                // For the page's picture; harmless if someone did it before.
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
                let adapter = match adapter {
                    Some(number) => {
                        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
                        Some(factory.EnumAdapters(number)?)
                    }
                    None => None,
                };
                let kind = if adapter.is_some() {
                    D3D_DRIVER_TYPE_UNKNOWN // the card says what it is
                } else {
                    D3D_DRIVER_TYPE_HARDWARE
                };
                D3D11CreateDevice(
                    adapter.as_ref() as Option<&IDXGIAdapter>,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
            }
            let device: ID3D11Device = device.context("the graphics card gave no device")?;
            // SAFETY: Windows draws the page's picture from its own threads with our device.
            unsafe {
                let _ = device
                    .cast::<ID3D11Multithread>()?
                    .SetMultithreadProtected(true);
            }
            Ok(Card {
                device,
                context: context.context("the graphics card gave no context")?,
            })
        }

        /// Room for two pictures of this size that we draw ourselves.
        pub fn pictures(&self, size: (u32, u32)) -> anyhow::Result<Pictures> {
            self.room(size, DXGI_FORMAT_R8G8B8A8_UNORM)
        }

        /// Starts taking pictures of the page, which has this size.
        pub fn capture(&self, item: &Item, size: (u32, u32)) -> anyhow::Result<Capture> {
            // SAFETY: turns our device into the form the capture wants.
            let device: IDirect3DDevice = unsafe {
                CreateDirect3D11DeviceFromDXGIDevice(&self.device.cast::<IDXGIDevice>()?)?.cast()?
            };
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                3,
                SizeInt32 {
                    Width: size.0 as i32,
                    Height: size.1 as i32,
                },
            )?;
            let session = pool.CreateCaptureSession(item)?;
            // Both are only on newer Windows, and only save work.
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetMinUpdateInterval(TimeSpan::from(OFTEN));
            session.StartCapture()?;
            Ok(Capture {
                pool,
                session,
                pictures: self.room(size, DXGI_FORMAT_B8G8R8A8_UNORM)?,
                wrong_size: None,
            })
        }

        fn room(
            &self,
            (width, height): (u32, u32),
            format: DXGI_FORMAT,
        ) -> anyhow::Result<Pictures> {
            let form = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let picture = || {
                let mut picture = None;
                // SAFETY: the description lives through the call, and the result is written.
                unsafe {
                    self.device
                        .CreateTexture2D(&form, None, Some(&mut picture))?;
                }
                picture.context("the graphics card gave no picture")
            };
            Ok(Pictures {
                both: [picture()?, picture()?],
                width,
                height,
                next: 0,
            })
        }
    }

    /// An overlay's two pictures. They have to live as long as SteamVR shows them.
    pub struct Pictures {
        both: [ID3D11Texture2D; 2],
        width: u32,
        height: u32,
        next: usize,
    }

    impl Pictures {
        /// The picture that isn't on show; the next time it is the other one.
        fn turn(&mut self) -> ID3D11Texture2D {
            self.next = 1 - self.next;
            self.both[self.next].clone()
        }

        /// Puts red, green, blue, alpha pixels into the picture that isn't on show and gives its
        /// address, for SteamVR.
        pub fn fill(&mut self, card: &Card, rgba: &[u8]) -> *mut c_void {
            let row = self.width * 4;
            assert_eq!(rgba.len(), row as usize * self.height as usize);
            let picture = self.turn();
            // SAFETY: the pixels are as many as the picture has, and are copied during the call.
            unsafe {
                card.context
                    .UpdateSubresource(&picture, 0, None, rgba.as_ptr().cast(), row, 0);
                // Now, not whenever the next picture comes.
                card.context.Flush();
            }
            picture.as_raw()
        }
    }

    /// At most about 60 pictures a second, so a scroll and the numbers run smoothly.
    const OFTEN: Duration = Duration::from_millis(15);

    /// The page's pictures as they come.
    pub struct Capture {
        pool: Direct3D11CaptureFramePool,
        session: GraphicsCaptureSession,
        pictures: Pictures,
        wrong_size: Option<(i32, i32)>,
    }

    impl Capture {
        /// A new picture for SteamVR, if the page changed since the last one.
        pub fn next(&mut self, card: &Card) -> anyhow::Result<Option<*mut c_void>> {
            // Only the newest counts. An empty pool counts as an error here.
            let mut newest: Option<Direct3D11CaptureFrame> = None;
            while let Ok(frame) = self.pool.TryGetNextFrame() {
                if let Some(old) = newest.replace(frame) {
                    old.Close()?;
                }
            }
            let Some(frame) = newest else {
                return Ok(None);
            };
            let size = frame.ContentSize()?;
            let (width, height) = (self.pictures.width as i32, self.pictures.height as i32);
            if (size.Width, size.Height) != (width, height) {
                self.wrong_size = Some((size.Width, size.Height));
                frame.Close()?;
                return Ok(None);
            }
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: the surface is a texture of our own device, with the size and format of the
            // picture it is copied to.
            unsafe {
                let page: ID3D11Texture2D = access.GetInterface()?;
                let picture = self.pictures.turn();
                card.context.CopyResource(&picture, &page);
                card.context.Flush();
                frame.Close()?;
                Ok(Some(picture.as_raw()))
            }
        }

        /// The size of pictures that didn't fit, once, for the log.
        pub fn wrong_size(&mut self) -> Option<(i32, i32)> {
            self.wrong_size.take()
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            let _ = self.session.Close();
            let _ = self.pool.Close();
        }
    }
}

/// Only so the rest can be checked on other systems: SteamVR's DirectX pictures need Windows.
#[cfg(not(windows))]
mod elsewhere {
    use crate::page::Item;
    use std::ffi::c_void;

    pub struct Card;
    pub struct Pictures;
    pub struct Capture;

    impl Card {
        pub fn new(_adapter: Option<u32>) -> anyhow::Result<Card> {
            anyhow::bail!("the VR panel only works on Windows")
        }

        pub fn pictures(&self, _size: (u32, u32)) -> anyhow::Result<Pictures> {
            Ok(Pictures)
        }

        pub fn capture(&self, _item: &Item, _size: (u32, u32)) -> anyhow::Result<Capture> {
            Ok(Capture)
        }
    }

    impl Pictures {
        pub fn fill(&mut self, _card: &Card, _rgba: &[u8]) -> *mut c_void {
            std::ptr::null_mut()
        }
    }

    impl Capture {
        pub fn next(&mut self, _card: &Card) -> anyhow::Result<Option<*mut c_void>> {
            Ok(None)
        }

        pub fn wrong_size(&mut self) -> Option<(i32, i32)> {
            None
        }
    }
}
