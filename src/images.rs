//! Affiches : téléchargement, décodage et réduction hors du fil d'affichage, puis cache mémoire borné.
use crate::store::write_atomic;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant, SystemTime},
};

type Key = (String, u32);
type Queue = Arc<(Mutex<Vec<Key>>, Condvar)>;

enum State {
    Loading,
    Ready(TextureHandle),
    Failed(Instant),
}

struct Slot {
    state: State,
    used: u64,
    since: f64,
}

pub struct Images {
    slots: HashMap<Key, Slot>,
    queue: Queue,
    rx: Receiver<(Key, Option<ColorImage>)>,
    frame: u64,
    bytes: usize,
}

const MAX_BYTES: usize = 220 << 20;
const MAX_DISK: u64 = 400 << 20;

impl Images {
    pub fn new(ctx: &egui::Context, agent: ureq::Agent, dir: PathBuf) -> Images {
        let queue: Queue = Default::default();
        let (tx, rx) = channel();
        for _ in 0..6 {
            let (queue, tx, agent, dir, ctx) = (queue.clone(), tx.clone(), agent.clone(), dir.clone(), ctx.clone());
            std::thread::spawn(move || worker(&queue, &tx, &agent, &dir, &ctx));
        }
        std::thread::spawn(move || prune(&dir));
        Images { slots: HashMap::new(), queue, rx, frame: 0, bytes: 0 }
    }

    /// À appeler une fois par image affichée : envoie quelques textures et libère les anciennes.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        let now = ctx.input(|i| i.time);
        for n in 0.. {
            // Répartir les envois évite les à-coups pendant le défilement.
            if n == 6 {
                ctx.request_repaint();
                break;
            }
            let Ok((key, img)) = self.rx.try_recv() else { break };
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.since = now;
                slot.state = match img {
                    Some(img) => {
                        self.bytes += (img.width() * img.height()) * 4;
                        State::Ready(ctx.load_texture(&key.0, img, TextureOptions::LINEAR))
                    }
                    None => State::Failed(Instant::now()),
                };
            }
        }
        if self.bytes > MAX_BYTES {
            let mut old: Vec<_> = self.slots.iter().filter(|(_, s)| matches!(s.state, State::Ready(_)) && s.used + 2 < self.frame).map(|(k, s)| (s.used, k.clone())).collect();
            old.sort();
            for (_, key) in old {
                if self.bytes < MAX_BYTES * 3 / 4 {
                    break;
                }
                if let Some(Slot { state: State::Ready(t), .. }) = self.slots.remove(&key) {
                    self.bytes -= t.byte_size().min(self.bytes);
                }
            }
        }
    }

    /// Texture et opacité (fondu d'apparition), ou None tant que l'image n'est pas prête.
    pub fn get(&mut self, ctx: &egui::Context, url: &str, width: u32) -> Option<(TextureHandle, f32)> {
        if !url.starts_with("https://") {
            return None;
        }
        let key = (url.to_owned(), width);
        let frame = self.frame;
        let slot = self.slots.entry(key.clone()).or_insert_with(|| {
            push(&self.queue, key.clone());
            Slot { state: State::Loading, used: frame, since: 0.0 }
        });
        slot.used = frame;
        match &slot.state {
            State::Ready(t) => {
                let alpha = ((ctx.input(|i| i.time) - slot.since) / 0.18).clamp(0.0, 1.0) as f32;
                if alpha < 1.0 {
                    ctx.request_repaint();
                }
                Some((t.clone(), alpha))
            }
            State::Failed(at) => {
                if at.elapsed() > Duration::from_secs(30) {
                    slot.state = State::Loading;
                    push(&self.queue, key);
                }
                None
            }
            State::Loading => None,
        }
    }
}

fn push(queue: &Queue, key: Key) {
    queue.0.lock().unwrap().push(key);
    queue.1.notify_one();
}

fn worker(queue: &Queue, tx: &Sender<(Key, Option<ColorImage>)>, agent: &ureq::Agent, dir: &Path, ctx: &egui::Context) {
    loop {
        // La dernière demande passe en premier : c'est ce qui est à l'écran.
        let key = {
            let mut q = queue.0.lock().unwrap();
            loop {
                match q.pop() {
                    Some(k) => break k,
                    None => q = queue.1.wait(q).unwrap(),
                }
            }
        };
        let img = load(agent, dir, &key.0, key.1);
        if tx.send((key, img)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load(agent: &ureq::Agent, dir: &Path, url: &str, width: u32) -> Option<ColorImage> {
    let name: String = Sha256::digest(url.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let path = dir.join(name);
    if let Some(img) = fs::read(&path).ok().and_then(|b| decode(&b, width)) {
        return Some(img);
    }
    let mut res = agent.get(url).call().ok().filter(|r| r.status().as_u16() == 200)?;
    let bytes = res.body_mut().with_config().limit(20 << 20).read_to_vec().ok()?;
    let img = decode(&bytes, width)?;
    let _ = write_atomic(&path, &bytes);
    Some(img)
}

fn decode(bytes: &[u8], width: u32) -> Option<ColorImage> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if img.width() > width {
        let h = (img.height() as u64 * width as u64 / img.width() as u64).max(1) as u32;
        img = img.resize_exact(width, h, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

fn prune(dir: &Path) {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let m = f.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().ok()?, m.len(), f.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= MAX_DISK {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}
