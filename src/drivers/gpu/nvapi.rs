//! Accès au bus interne d'une carte graphique par nvapi64.dll, livrée avec le pilote NVIDIA.
//! Structures et numéros de fonctions : OpenRGB (NVFC, i2c_smbus_nvapi.cpp).

use super::{Bus, Card};
use crate::device::{DeviceError, Res};
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{s, w};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

type Query = unsafe extern "C" fn(u32) -> *const c_void;
type Init = unsafe extern "C" fn() -> i32;
type Enum = unsafe extern "C" fn(*mut usize, *mut u32) -> i32;
type Ids = unsafe extern "C" fn(usize, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
type Name = unsafe extern "C" fn(usize, *mut u8) -> i32;
type Xfer = unsafe extern "C" fn(usize, *mut I2c, *mut u32) -> i32;

/// NV_I2C_INFO_V3
#[repr(C)]
struct I2c {
    version: u32,
    display: u32,
    ddc: u8,
    addr: u8,
    reg: *mut u8,
    reg_len: u32,
    data: *mut u8,
    len: u32,
    speed: u32,
    khz: u32,
    port: u8,
    port_set: u32,
}

struct Api {
    enumerate: Enum,
    ids: Ids,
    name: Name,
    read: Xfer,
    write: Xfer,
}

/// `None` : pas de carte ou pas de pilote NVIDIA. La bibliothèque reste chargée.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let dll = LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let query: Query = std::mem::transmute(GetProcAddress(dll, s!("nvapi_QueryInterface"))?);
        let find = |id: u32| Some(query(id)).filter(|p| !p.is_null());
        let init: Init = std::mem::transmute(find(0x0150_E828)?);
        let a = Api {
            enumerate: std::mem::transmute::<*const c_void, Enum>(find(0xE5AC_921F)?),
            ids: std::mem::transmute::<*const c_void, Ids>(find(0x2DDF_B66E)?),
            name: std::mem::transmute::<*const c_void, Name>(find(0xCEEE_8E9F)?),
            read: std::mem::transmute::<*const c_void, Xfer>(find(0x4D7B_0709)?),
            write: std::mem::transmute::<*const c_void, Xfer>(find(0x283A_C65A)?),
        };
        (init() == 0).then_some(a)
    })
    .as_ref()
}

/// Cartes NVIDIA du PC, et leur numéro pour `NvBus`.
pub fn cards() -> Vec<(Card, usize)> {
    let Some(a) = api() else { return vec![] };
    let mut h = [0usize; 64];
    let mut n = 0u32;
    if unsafe { (a.enumerate)(h.as_mut_ptr(), &mut n) } != 0 {
        return vec![];
    }
    let mut v = vec![];
    for h in h.iter().take(n.min(64) as usize) {
        let (mut dev, mut sub, mut rev, mut ext) = (0u32, 0u32, 0u32, 0u32);
        let mut name = [0u8; 64];
        unsafe {
            if (a.ids)(*h, &mut dev, &mut sub, &mut rev, &mut ext) != 0 || dev & 0xFFFF != super::VID as u32 {
                continue;
            }
            (a.name)(*h, name.as_mut_ptr());
        }
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        v.push((Card { name: String::from_utf8_lossy(&name[..end]).trim().into(), dev: (dev >> 16) as u16, sub: (sub as u16, (sub >> 16) as u16) }, *h));
    }
    v
}

pub struct NvBus(pub usize);

impl NvBus {
    fn go(&self, write: bool, addr: u8, reg: Option<u8>, data: &mut [u8]) -> Res<()> {
        let a = api().ok_or(DeviceError::Unsupported)?;
        let mut reg_byte = reg.unwrap_or(0);
        let mut i = I2c {
            version: size_of::<I2c>() as u32 | 3 << 16,
            display: 0,
            ddc: 0,
            addr: addr << 1,
            reg: if reg.is_some() { &mut reg_byte } else { std::ptr::null_mut() },
            reg_len: reg.is_some() as u32,
            data: data.as_mut_ptr(),
            len: data.len() as u32,
            speed: 0xFFFF,
            khz: 0,
            // Les puces d'éclairage sont sur le port 1, jamais sur ceux des écrans.
            port: 1,
            port_set: 1,
        };
        let mut unknown = 0u32;
        match unsafe { (if write { a.write } else { a.read })(self.0, &mut i, &mut unknown) } {
            0 => Ok(()),
            -6 | -137 => Err(DeviceError::Protocol("Windows demande les droits d'administrateur pour parler à la carte graphique".into())),
            e => Err(DeviceError::Protocol(format!("le pilote NVIDIA a refusé (code {e})"))),
        }
    }
}

impl Bus for NvBus {
    fn write(&mut self, addr: u8, reg: Option<u8>, d: &[u8]) -> Res<()> {
        self.go(true, addr, reg, &mut d.to_vec())
    }
    fn read(&mut self, addr: u8, reg: Option<u8>, n: usize) -> Res<Vec<u8>> {
        let mut v = vec![0u8; n];
        self.go(false, addr, reg, &mut v)?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    /// Taille vérifiée par le pilote NVIDIA : une erreur ferait tout refuser.
    #[test]
    fn structure_de_la_bonne_taille() {
        assert_eq!(size_of::<super::I2c>(), 64);
        assert_eq!((std::mem::offset_of!(super::I2c, reg), std::mem::offset_of!(super::I2c, data), std::mem::offset_of!(super::I2c, port)), (16, 32, 52));
    }

    /// Sans carte NVIDIA, la liste est vide et rien ne plante.
    #[test]
    fn sans_carte() {
        super::cards();
    }
}
