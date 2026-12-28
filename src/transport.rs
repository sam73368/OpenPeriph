//! Accès aux périphériques USB HID. Les pilotes passent toujours par le trait
//! `Transport` : on peut donc les tester sans matériel, octet par octet.

use crate::device::{DeviceError, Res};

pub trait Transport: Send {
    fn write(&mut self, data: &[u8]) -> Res<()>;
    fn feature(&mut self, data: &[u8]) -> Res<()>;
    /// Lit un rapport « feature » ; `buf[0]` contient son identifiant.
    fn get_feature(&mut self, buf: &mut [u8]) -> Res<usize>;
    /// Nombre d'octets lus (0 = rien reçu avant le délai).
    fn read(&mut self, buf: &mut [u8], timeout_ms: i32) -> Res<usize>;
    /// Autorise l'écriture dans la mémoire de l'appareil, le temps d'une opération confirmée.
    fn unlock(&mut self, _on: bool) {}
    /// Liste des messages que l'appareil déclare accepter.
    fn descriptor(&self) -> Option<Vec<u8>> {
        None
    }
}

pub struct Hid(pub hidapi::HidDevice);

fn e(x: hidapi::HidError) -> DeviceError {
    DeviceError::Hid(x.to_string())
}

impl Transport for Hid {
    fn write(&mut self, data: &[u8]) -> Res<()> {
        self.0.write(data).map(|_| ()).map_err(e)
    }
    fn feature(&mut self, data: &[u8]) -> Res<()> {
        self.0.send_feature_report(data).map_err(e)
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> Res<usize> {
        self.0.get_feature_report(buf).map_err(e)
    }
    fn read(&mut self, buf: &mut [u8], timeout_ms: i32) -> Res<usize> {
        self.0.read_timeout(buf, timeout_ms).map_err(e)
    }
    fn descriptor(&self) -> Option<Vec<u8>> {
        let mut b = [0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        self.0.get_report_descriptor(&mut b).ok().map(|n| b[..n].to_vec())
    }
}

pub type Responder = Box<dyn FnMut(&[u8]) -> Option<Vec<u8>> + Send>;
pub type Log = std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>;

/// Faux périphérique : répond comme le vrai. Sert aux tests et au mode démo.
pub struct Sim {
    responder: Responder,
    pending: std::collections::VecDeque<Vec<u8>>,
    log: Option<Log>,
    /// Comme `log`, mais chaque message commence par « w » ou « f » (comparaison avec OpenRGB).
    pub trace: Option<Log>,
    pub descriptor: Option<Vec<u8>>,
}

impl Sim {
    pub fn new(responder: impl FnMut(&[u8]) -> Option<Vec<u8>> + Send + 'static) -> Self {
        Self { responder: Box::new(responder), pending: Default::default(), log: None, trace: None, descriptor: None }
    }
    pub fn silent() -> Self {
        Self::new(|_| None)
    }
    /// Prépare une réponse, lue dans l'ordre.
    pub fn reply(&mut self, r: Vec<u8>) {
        self.pending.push_back(r);
    }
    #[cfg(test)]
    pub fn logged(mut self) -> (Self, Log) {
        let l = Log::default();
        self.log = Some(l.clone());
        (self, l)
    }
    fn push(&mut self, way: u8, data: &[u8]) {
        if let Some(l) = &self.log {
            l.lock().unwrap().push(data.to_vec());
        }
        if let Some(l) = &self.trace {
            l.lock().unwrap().push([&[way], data].concat());
        }
        if let Some(r) = (self.responder)(data) {
            self.pending.push_back(r);
        }
    }
}

impl Transport for Sim {
    fn write(&mut self, data: &[u8]) -> Res<()> {
        self.push(b'w', data);
        Ok(())
    }
    fn feature(&mut self, data: &[u8]) -> Res<()> {
        self.push(b'f', data);
        Ok(())
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> Res<usize> {
        self.read(buf, 0)
    }
    fn descriptor(&self) -> Option<Vec<u8>> {
        self.descriptor.clone()
    }
    fn read(&mut self, buf: &mut [u8], _t: i32) -> Res<usize> {
        Ok(self.pending.pop_front().map_or(0, |r| {
            let n = r.len().min(buf.len());
            buf[..n].copy_from_slice(&r[..n]);
            n
        }))
    }
}
