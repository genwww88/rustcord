//! GPU-захват экрана через DXGI Desktop Duplication.
//!
//! GDI (BitBlt с экранного DC) отдаёт кадр ~20 мс, потому что синхронизируется
//! с композитором. DXGI отдаёт кадр с GPU напрямую — единицы миллисекунд, и,
//! что важно, только когда на экране реально что-то изменилось.

#![cfg(windows)]

use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIAdapter, IDXGIDevice, IDXGIOutput, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

pub struct Duplicator {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl Duplicator {
    /// `None`, если GPU-дублирование недоступно — тогда работает GDI-фолбэк.
    pub fn new() -> Option<Self> {
        Self::try_new().ok()
    }

    fn try_new() -> windows::core::Result<Self> {
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;

            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;

            let device = device.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            let context = context.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;

            let dxgi_device: IDXGIDevice = device.cast()?;
            let adapter: IDXGIAdapter = dxgi_device.GetAdapter()?;
            let output: IDXGIOutput = adapter.EnumOutputs(0)?;
            let output1: IDXGIOutput1 = output.cast()?;
            let duplication = output1.DuplicateOutput(&device)?;

            Ok(Self {
                device,
                context,
                duplication,
                staging: None,
                pixels: Vec::new(),
                width: 0,
                height: 0,
            })
        }
    }

    /// true — кадр обновлён, false — на экране ничего не изменилось.
    pub fn grab(&mut self) -> Result<bool, String> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;

            match self.duplication.AcquireNextFrame(0, &mut info, &mut resource) {
                Ok(()) => {}
                Err(err) if err.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(err) => return Err(format!("AcquireNextFrame: {err}")),
            }

            let result = (|| -> Result<(), String> {
                let texture: ID3D11Texture2D = resource
                    .ok_or("пустой кадр")?
                    .cast()
                    .map_err(|e| e.to_string())?;

                let mut desc = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut desc);

                if self.staging.is_none() || self.width != desc.Width || self.height != desc.Height {
                    let mut staging_desc = desc;
                    staging_desc.Usage = D3D11_USAGE_STAGING;
                    staging_desc.BindFlags = 0;
                    staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    staging_desc.MiscFlags = 0;

                    let mut staging: Option<ID3D11Texture2D> = None;
                    self.device
                        .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                        .map_err(|e| e.to_string())?;

                    self.staging = staging;
                    self.width = desc.Width;
                    self.height = desc.Height;
                }

                let staging = self.staging.as_ref().ok_or("нет staging-текстуры")?;
                let source: ID3D11Resource = texture.cast().map_err(|e| e.to_string())?;
                let target: ID3D11Resource = staging.cast().map_err(|e| e.to_string())?;

                self.context.CopyResource(&target, &source);

                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.context
                    .Map(&target, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .map_err(|e| e.to_string())?;

                let row_pitch = mapped.RowPitch as usize;
                let row_bytes = self.width as usize * 4;
                let needed = row_bytes * self.height as usize;
                if self.pixels.len() != needed {
                    self.pixels.resize(needed, 0);
                }

                let source_ptr = mapped.pData as *const u8;
                if row_pitch == row_bytes {
                    // Обычный случай: строки идут подряд — копируем одним куском.
                    std::ptr::copy_nonoverlapping(source_ptr, self.pixels.as_mut_ptr(), needed);
                } else {
                    for row in 0..self.height as usize {
                        let from = source_ptr.add(row * row_pitch);
                        let to = self.pixels.as_mut_ptr().add(row * row_bytes);
                        std::ptr::copy_nonoverlapping(from, to, row_bytes);
                    }
                }

                self.context.Unmap(&target, 0);
                Ok(())
            })();

            let _ = self.duplication.ReleaseFrame();
            result.map(|_| true)
        }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}
