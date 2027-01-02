//! Une prise USB virtuelle, servie sur cet ordinateur seulement (norme USB/IP 1.1.1).
//! Le pilote libre usbip-win2 s'y branche ; Windows croit alors voir une vraie manette.

use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const PRISE: &str = "1-1";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Un appareil USB imaginaire.
pub trait Appareil: Send + Sync {
    /// Fabricant, modèle, version.
    fn ids(&self) -> [u16; 3];
    fn interfaces(&self) -> &'static [[u8; 3]];
    /// Demande de contrôle. `None` : refusée.
    fn controle(&self, setup: &[u8; 8], data: &[u8]) -> Option<Vec<u8>>;
    /// Message du jeu vers la manette.
    fn sortie(&self, ep: u8, data: &[u8]);
    /// Point d'accès de son, à cadence fixe ?
    fn cadence(&self, _ep: u8) -> bool {
        false
    }
    fn son_sortie(&self, _data: &[u8]) {}
    fn son_entree(&self, _data: &mut [u8]) {}
    /// Octets de son par milliseconde, vers le PC.
    fn son_taille(&self) -> usize {
        0
    }
    /// Windows a débranché la manette.
    fn debranchee(&self) {}
}

pub struct Serveur {
    pub port: u16,
    appareil: Arc<dyn Appareil>,
    session: Mutex<Option<Arc<Session>>>,
    fin: AtomicBool,
}

impl Serveur {
    /// Ouvre la prise. `port` 0 : n'importe lequel.
    pub fn start(appareil: Arc<dyn Appareil>, port: u16) -> std::io::Result<Arc<Self>> {
        let l = TcpListener::bind(("127.0.0.1", port)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
        l.set_nonblocking(true)?;
        let s = Arc::new(Self { port: l.local_addr()?.port(), appareil, session: Mutex::new(None), fin: AtomicBool::new(false) });
        let me = s.clone();
        std::thread::Builder::new().name("prise virtuelle".into()).spawn(move || {
            while !me.fin.load(Relaxed) {
                match l.accept() {
                    Ok((c, _)) => {
                        let _ = (c.set_nonblocking(false), c.set_nodelay(true));
                        let me = me.clone();
                        let _ = std::thread::Builder::new().name("manette virtuelle".into()).spawn(move || {
                            let _ = me.client(c);
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(30)),
                }
            }
        })?;
        Ok(s)
    }

    pub fn branchee(&self) -> bool {
        lock(&self.session).is_some()
    }

    /// Nouvel état de la manette. Le dernier remplace celui que Windows n'a pas encore lu.
    pub fn entree(&self, ep: u8, data: &[u8]) {
        let s = lock(&self.session).clone();
        if let Some(s) = s {
            s.pousser(ep as u32, data);
        }
    }

    pub fn stop(&self) {
        self.fin.store(true, Relaxed);
        if let Some(s) = lock(&self.session).take() {
            s.fermer();
        }
    }

    fn fiche(&self) -> Vec<u8> {
        let mut b = vec![0u8; 312];
        let p = b"/sys/devices/pci0000:00/0000:00:1d.0/usb1/1-1";
        b[..p.len()].copy_from_slice(p);
        b[256..256 + PRISE.len()].copy_from_slice(PRISE.as_bytes());
        for (i, v) in [1u32, 1, 2].iter().enumerate() {
            b[288 + i * 4..292 + i * 4].copy_from_slice(&v.to_be_bytes());
        }
        for (i, v) in self.appareil.ids().iter().enumerate() {
            b[300 + i * 2..302 + i * 2].copy_from_slice(&v.to_be_bytes());
        }
        (b[309], b[310], b[311]) = (1, 1, self.appareil.interfaces().len() as u8);
        b
    }

    fn client(&self, mut c: TcpStream) -> std::io::Result<()> {
        c.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut h = [0u8; 8];
        c.read_exact(&mut h)?;
        let tete = |code: u16, status: u32| [&0x0111u16.to_be_bytes()[..], &code.to_be_bytes(), &status.to_be_bytes()].concat();
        match u16::from_be_bytes([h[2], h[3]]) {
            // Liste des appareils.
            0x8005 => {
                let mut r = tete(5, 0);
                r.extend(1u32.to_be_bytes());
                r.extend(self.fiche());
                for i in self.appareil.interfaces() {
                    r.extend([i[0], i[1], i[2], 0]);
                }
                c.write_all(&r)
            }
            // Branchement.
            0x8003 => {
                let mut b = [0u8; 32];
                c.read_exact(&mut b)?;
                let mut cur = lock(&self.session);
                if b[..PRISE.len()] != *PRISE.as_bytes() || b[PRISE.len()..].iter().any(|x| *x != 0) || cur.is_some() || self.fin.load(Relaxed) {
                    return c.write_all(&tete(3, 1));
                }
                c.write_all(&[tete(3, 0), self.fiche()].concat())?;
                c.set_read_timeout(None)?;
                let (tx, rx) = mpsc::channel();
                let s = Arc::new(Session { controles: tx, ecrit: Mutex::new(c.try_clone()?), appareil: self.appareil.clone(), demandes: Mutex::default(), attente: Mutex::default(), agenda: Mutex::default(), reveil: Condvar::new(), debut: Instant::now(), fini: AtomicBool::new(false) });
                *cur = Some(s.clone());
                drop(cur);
                let a = s.clone();
                let _ = std::thread::Builder::new().name("son de la manette virtuelle".into()).spawn(move || a.cadencer());
                // Une réponse de la vraie manette peut tarder : le son ne doit pas l'attendre.
                let a = s.clone();
                let _ = std::thread::Builder::new().name("questions de Windows".into()).spawn(move || {
                    while !a.fini.load(Relaxed) {
                        if let Ok((u, setup)) = rx.recv_timeout(Duration::from_millis(200)) {
                            a.controler(&u, &setup);
                        }
                    }
                });
                let r = s.lire(&mut c);
                s.fermer();
                *lock(&self.session) = None;
                self.appareil.debranchee();
                r
            }
            _ => Ok(()),
        }
    }
}

/// Une demande de Windows.
struct Urb {
    seq: u32,
    ep: u32,
    entree: bool,
    len: usize,
    data: Vec<u8>,
    /// Morceaux de son : place et taille.
    iso: Option<Vec<(u32, u32)>>,
    prise: AtomicBool,
}

impl Urb {
    fn claim(&self) -> bool {
        !self.prise.swap(true, Relaxed)
    }
}

#[derive(Default)]
struct Attente {
    lecteurs: HashMap<u32, VecDeque<Arc<Urb>>>,
    dernier: HashMap<u32, Vec<u8>>,
}

struct Rdv(Instant, u64, Arc<Urb>);
impl PartialEq for Rdv {
    fn eq(&self, o: &Self) -> bool {
        self.1 == o.1
    }
}
impl Eq for Rdv {}
impl PartialOrd for Rdv {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Rdv {
    // Le plus proche d'abord.
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        (o.0, o.1).cmp(&(self.0, self.1))
    }
}

#[derive(Default)]
struct Agenda {
    file: BinaryHeap<Rdv>,
    horloges: HashMap<(u32, bool), Instant>,
    n: u64,
}

struct Session {
    ecrit: Mutex<TcpStream>,
    appareil: Arc<dyn Appareil>,
    demandes: Mutex<HashMap<u32, Arc<Urb>>>,
    attente: Mutex<Attente>,
    agenda: Mutex<Agenda>,
    reveil: Condvar,
    controles: mpsc::Sender<(Arc<Urb>, [u8; 8])>,
    debut: Instant,
    fini: AtomicBool,
}

fn be(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Au-delà, ce n'est pas une demande normale.
const MAX: usize = 1 << 20;

impl Session {
    fn fermer(&self) {
        if !self.fini.swap(true, Relaxed) {
            let _ = lock(&self.ecrit).shutdown(Shutdown::Both);
            self.reveil.notify_all();
        }
    }

    fn lire(self: &Arc<Self>, c: &mut TcpStream) -> std::io::Result<()> {
        let mut h = [0u8; 48];
        while !self.fini.load(Relaxed) {
            c.read_exact(&mut h)?;
            match be(&h, 0) {
                1 => self.demande(c, &h)?,
                2 => {
                    let u = lock(&self.demandes).remove(&be(&h, 20));
                    let status = if u.is_some_and(|u| u.claim()) { -104i32 } else { 0 };
                    let mut r = [0u8; 48];
                    r[..4].copy_from_slice(&4u32.to_be_bytes());
                    r[4..8].copy_from_slice(&h[4..8]);
                    r[20..24].copy_from_slice(&status.to_be_bytes());
                    self.envoyer(&r);
                }
                _ => break,
            }
        }
        Ok(())
    }

    fn demande(self: &Arc<Self>, c: &mut TcpStream, h: &[u8; 48]) -> std::io::Result<()> {
        let (ep, entree, len, n) = (be(h, 16), be(h, 12) == 1, be(h, 24) as usize, be(h, 32));
        let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
        if len > MAX || ep > 15 {
            return Err(bad());
        }
        let iso = ep != 0 && n != u32::MAX && n > 0 && self.appareil.cadence(ep as u8);
        let mut data = vec![];
        if !entree && len > 0 {
            data.resize(len, 0);
            c.read_exact(&mut data)?;
        }
        let iso = if iso {
            if n > 1024 {
                return Err(bad());
            }
            let mut d = vec![0u8; 16 * n as usize];
            c.read_exact(&mut d)?;
            Some(d.chunks(16).map(|x| (be(x, 0), be(x, 4))).collect::<Vec<_>>())
        } else {
            None
        };
        let u = Arc::new(Urb { seq: be(h, 4), ep, entree, len, data, iso, prise: AtomicBool::new(false) });
        lock(&self.demandes).insert(u.seq, u.clone());
        if ep == 0 {
            let _ = self.controles.send((u, h[40..48].try_into().unwrap()));
        } else if let Some(i) = &u.iso {
            let mut a = lock(&self.agenda);
            let now = Instant::now();
            let clock = a.horloges.entry((ep, entree)).or_insert(now);
            // En retard de plus de 20 ms : on repart de maintenant.
            if now.saturating_duration_since(*clock) > Duration::from_millis(20) {
                *clock = now;
            }
            *clock += Duration::from_millis(i.len() as u64);
            let due = *clock;
            a.n += 1;
            let n = a.n;
            a.file.push(Rdv(due, n, u.clone()));
            drop(a);
            self.reveil.notify_all();
        } else if !entree {
            self.appareil.sortie(ep as u8, &u.data);
            if u.claim() {
                self.repondre(&u, 0, u.len, &[], &[]);
            }
        } else {
            let mut a = lock(&self.attente);
            if let Some(v) = a.dernier.remove(&ep) {
                drop(a);
                self.servir(&u, &v);
            } else {
                a.lecteurs.entry(ep).or_default().push_back(u);
            }
        }
        Ok(())
    }

    fn controler(&self, u: &Urb, setup: &[u8; 8]) {
        let r = self.appareil.controle(setup, &u.data);
        if u.claim() {
            match r {
                Some(mut v) if u.entree => {
                    v.truncate(u.len);
                    self.repondre(u, 0, v.len(), &v, &[]);
                }
                Some(_) => self.repondre(u, 0, u.len, &[], &[]),
                None => self.repondre(u, -32, 0, &[], &[]),
            }
        }
    }

    fn servir(&self, u: &Urb, v: &[u8]) {
        if u.claim() {
            let v = &v[..v.len().min(u.len)];
            self.repondre(u, 0, v.len(), v, &[]);
        }
    }

    fn pousser(&self, ep: u32, v: &[u8]) {
        let u = {
            let mut a = lock(&self.attente);
            let u = a.lecteurs.get_mut(&ep).and_then(|q| std::iter::from_fn(|| q.pop_front()).find(|u| !u.prise.load(Relaxed)));
            if u.is_none() {
                a.dernier.insert(ep, v.to_vec());
            }
            u
        };
        if let Some(u) = u {
            self.servir(&u, v);
        }
    }

    /// Le son avance d'un paquet par milliseconde, comme sur une vraie prise.
    fn cadencer(&self) {
        while !self.fini.load(Relaxed) {
            let a = lock(&self.agenda);
            let wait = a.file.peek().map(|r| r.0.saturating_duration_since(Instant::now()));
            match wait {
                Some(Duration::ZERO) => {
                    let mut a = a;
                    let u = a.file.pop().map(|r| r.2);
                    drop(a);
                    if let Some(u) = u {
                        self.son(&u);
                    }
                }
                // Les réveils de Windows tombent à 15 ms près, pas les petites pauses.
                Some(w) if w < Duration::from_millis(40) => {
                    drop(a);
                    std::thread::sleep(w.min(Duration::from_millis(1)));
                }
                w => drop(self.reveil.wait_timeout(a, w.map_or(Duration::from_millis(100), |w| (w / 2).min(Duration::from_millis(100))))),
            }
        }
    }

    fn son(&self, u: &Urb) {
        if !u.claim() {
            return;
        }
        let iso = u.iso.as_deref().unwrap_or(&[]);
        if !u.entree {
            for (o, n) in iso {
                if let Some(d) = (*o as usize).checked_add(*n as usize).and_then(|e| u.data.get(*o as usize..e)) {
                    self.appareil.son_sortie(d);
                }
            }
            let sizes: Vec<u32> = iso.iter().map(|x| x.1).collect();
            return self.repondre(u, 0, sizes.iter().sum::<u32>() as usize, &[], &sizes);
        }
        let want = self.appareil.son_taille();
        let (mut d, mut sizes) = (vec![], vec![]);
        for (_, n) in iso {
            let n = want.min(*n as usize);
            let at = d.len();
            d.resize(at + n, 0);
            self.appareil.son_entree(&mut d[at..]);
            sizes.push(n as u32);
        }
        self.repondre(u, 0, d.len(), &d, &sizes);
    }

    fn repondre(&self, u: &Urb, status: i32, actual: usize, d: &[u8], sizes: &[u32]) {
        lock(&self.demandes).remove(&u.seq);
        let mut b = vec![0u8; 48];
        let mut put = |o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_be_bytes());
        put(0, 3);
        put(4, u.seq);
        put(20, status as u32);
        put(24, actual as u32);
        put(32, u32::MAX);
        if let Some(i) = &u.iso {
            put(28, self.debut.elapsed().as_millis() as u32 & 0x7FF);
            put(32, i.len() as u32);
        }
        b.extend(d);
        for ((o, n), a) in u.iso.iter().flatten().zip(sizes) {
            for v in [*o, *n, *a, 0] {
                b.extend(v.to_be_bytes());
            }
        }
        self.envoyer(&b);
    }

    fn envoyer(&self, b: &[u8]) {
        if !self.fini.load(Relaxed) && lock(&self.ecrit).write_all(b).is_err() {
            self.fini.store(true, Relaxed);
        }
    }
}
