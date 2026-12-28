use std::collections::HashSet;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use super::super::decode::{DecodeError, DecodeOutput, DecodeRequest, Decoded, DecodedImage, DecoderSet, Orientation};
use super::super::directory::FileStamp;
use super::super::geometry::RenderConfig;
use super::super::image_ops::{Display, Downscaler, prepare_display};
use super::super::tiles::{TileRequest, TiledImage};
use super::{CachedImage, DisplayCache, LoadPayload, LoadResult, TaskKind, measure, window_distance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Explicit,
    Display,
    Prefetch,
}

struct Task {
    id: RequestId,
    path: PathBuf,
    index: usize,
    kind: TaskKind,
    priority: Priority,
    render: RenderConfig,
    output: Option<Arc<DecodeOutput>>,
    tiled: Option<Arc<TiledImage>>,
    detail: Option<TileRequest>,
    display: Option<Arc<Display>>,
}

#[derive(Default)]
struct Queue {
    pending: Vec<Task>,
    cancelled: HashSet<RequestId>,
    shutdown: bool,
    active_prefetch: usize,
    max_prefetch: usize,
}

struct Shared {
    queue: Mutex<Queue>,
    cvar: Condvar,
    render: Mutex<RenderConfig>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub u64);

pub struct Loader {
    shared: Arc<Shared>,
    results: crossbeam_channel::Receiver<LoadResult>,
    next_id: AtomicU64,
    current: Arc<AtomicUsize>,
    length: Arc<AtomicUsize>,
    workers: Vec<JoinHandle<()>>,
}

impl Loader {
    pub fn new(threads: usize, decoders: Arc<DecoderSet>, render: RenderConfig) -> Self {
        let threads = threads.max(1);
        let queue = Queue { max_prefetch: threads.saturating_sub(2).max(1), ..Queue::default() };
        let shared = Arc::new(Shared { queue: Mutex::new(queue), cvar: Condvar::new(), render: Mutex::new(render) });
        let (tx, results) = crossbeam_channel::unbounded();
        let current = Arc::new(AtomicUsize::new(0));
        let length = Arc::new(AtomicUsize::new(0));
        let workers = (0..threads)
            .map(|_| {
                let shared = Arc::clone(&shared);
                let current = Arc::clone(&current);
                let length = Arc::clone(&length);
                let decoders = Arc::clone(&decoders);
                let tx = tx.clone();
                std::thread::spawn(move || worker_loop(shared, current, length, decoders, tx))
            })
            .collect();
        Self { shared, results, next_id: AtomicU64::new(1), current, length, workers }
    }

    pub fn set_current_index(&self, index: usize, length: usize) {
        self.current.store(index, Ordering::Relaxed);
        self.length.store(length, Ordering::Relaxed);
    }

    pub fn set_render(&self, render: RenderConfig) {
        *self.shared.render.lock().unwrap_or_else(|e| e.into_inner()) = render;
    }

    pub fn promote(&self, id: RequestId) {
        let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        for task in queue.pending.iter_mut() {
            if task.id == id {
                task.priority = Priority::Explicit;
                break;
            }
        }
        self.shared.cvar.notify_all();
    }

    pub fn cancel(&self, id: RequestId) {
        let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.pending.retain(|r| r.id != id);
        queue.cancelled.insert(id);
    }

    pub fn cancel_far_from(&self, index: usize, radius: usize) -> Vec<RequestId> {
        let length = self.length.load(Ordering::Relaxed);
        let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        let dropped: Vec<RequestId> = queue
            .pending
            .iter()
            .filter(|r| r.kind != TaskKind::Demote && window_distance(r.index, index, length) > radius)
            .map(|r| r.id)
            .collect();
        queue.pending.retain(|r| r.kind == TaskKind::Demote || window_distance(r.index, index, length) <= radius);
        queue.cancelled.extend(dropped.iter().copied());
        dropped
    }

    pub fn cancel_everything(&self) -> Vec<RequestId> {
        let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        let dropped: Vec<RequestId> = queue.pending.iter().map(|r| r.id).collect();
        queue.pending.clear();
        queue.cancelled.extend(dropped.iter().copied());
        dropped
    }

    fn enqueue(&self, task: Task) {
        let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.pending.push(task);
        self.shared.cvar.notify_one();
    }

    pub fn request_decode(&self, path: PathBuf, index: usize, render: RenderConfig, priority: Priority) -> RequestId {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.enqueue(Task {
            id,
            path,
            index,
            kind: TaskKind::Decode,
            priority,
            render,
            output: None,
            tiled: None,
            detail: None,
            display: None,
        });
        id
    }

    pub fn request_display(&self, path: PathBuf, index: usize, output: Arc<DecodeOutput>, render: RenderConfig) -> RequestId {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.enqueue(Task {
            id,
            path,
            index,
            kind: TaskKind::Display,
            priority: Priority::Display,
            render,
            output: Some(output),
            tiled: None,
            detail: None,
            display: None,
        });
        id
    }

    pub fn request_detail(&self, path: PathBuf, index: usize, tiled: Arc<TiledImage>, request: TileRequest) -> RequestId {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.enqueue(Task {
            id,
            path,
            index,
            kind: TaskKind::Detail,
            priority: Priority::Display,
            render: RenderConfig::default(),
            output: None,
            tiled: Some(tiled),
            detail: Some(request),
            display: None,
        });
        id
    }

    pub fn request_demote(&self, path: PathBuf, index: usize, display: Arc<Display>) -> RequestId {
        let id = RequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.enqueue(Task {
            id,
            path,
            index,
            kind: TaskKind::Demote,
            priority: Priority::Display,
            render: RenderConfig::default(),
            output: None,
            tiled: None,
            detail: None,
            display: Some(display),
        });
        id
    }

    pub fn try_recv(&self) -> Option<LoadResult> {
        self.results.try_recv().ok()
    }

    pub fn recv(&self) -> Option<LoadResult> {
        self.results.recv().ok()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        {
            let mut queue = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.shutdown = true;
            queue.pending.clear();
            self.shared.cvar.notify_all();
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn worker_loop(
    shared: Arc<Shared>,
    current: Arc<AtomicUsize>,
    length: Arc<AtomicUsize>,
    decoders: Arc<DecoderSet>,
    tx: crossbeam_channel::Sender<LoadResult>,
) {
    let mut downscaler = Downscaler::new();
    loop {
        let mut task = {
            let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if queue.shutdown {
                    return;
                }
                if let Some(task) = take_next(&mut queue, current.load(Ordering::Relaxed), length.load(Ordering::Relaxed)) {
                    break task;
                }
                queue = shared.cvar.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        if task.kind == TaskKind::Decode {
            task.render = *shared.render.lock().unwrap_or_else(|e| e.into_inner());
        }
        let outcome = decoders.install(|| execute(&task, &decoders, &mut downscaler));
        let cancelled = {
            let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            if task.priority == Priority::Prefetch {
                queue.active_prefetch = queue.active_prefetch.saturating_sub(1);
            }
            shared.cvar.notify_all();
            queue.cancelled.remove(&task.id)
        };
        if cancelled {
            continue;
        }
        let result = LoadResult { id: task.id, index: task.index, path: task.path, kind: task.kind, render: task.render, outcome };
        if tx.send(result).is_err() {
            return;
        }
    }
}

fn take_next(queue: &mut Queue, current: usize, length: usize) -> Option<Task> {
    loop {
        let active_prefetch = queue.active_prefetch;
        let max_prefetch = queue.max_prefetch;
        let best = queue
            .pending
            .iter()
            .enumerate()
            .filter(|(_, r)| r.priority != Priority::Prefetch || active_prefetch < max_prefetch)
            .min_by_key(|(_, r)| (r.priority, window_distance(r.index, current, length), std::cmp::Reverse(r.id.0)))
            .map(|(i, _)| i)?;
        let task = queue.pending.remove(best);
        if queue.cancelled.remove(&task.id) {
            continue;
        }
        if task.priority == Priority::Prefetch {
            queue.active_prefetch += 1;
        }
        return Some(task);
    }
}

fn execute(task: &Task, decoders: &DecoderSet, downscaler: &mut Downscaler) -> Result<LoadPayload, DecodeError> {
    match task.kind {
        TaskKind::Decode => decode_task(task, decoders, downscaler),
        TaskKind::Display => display_task(task, downscaler),
        TaskKind::Detail => detail_task(task),
        TaskKind::Demote => demote_task(task),
    }
}

fn demote_task(task: &Task) -> Result<LoadPayload, DecodeError> {
    let display = task.display.as_ref().ok_or_else(|| DecodeError::Decode("missing display".into()))?;
    let (width, height) = (display.width, display.height);
    let pixel_count = (width as usize).checked_mul(height as usize).ok_or_else(|| DecodeError::Decode("display too large".into()))?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(pixel_count.saturating_mul(4)).map_err(|_| DecodeError::Decode("preview allocation failed".into()))?;
    rgba.resize(pixel_count.saturating_mul(4), 0);
    for (dst, src) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(display.bgra.as_chunks::<4>().0) {
        *dst = [src[2], src[1], src[0], src[3]];
    }
    let preview = DecodeOutput::preview(DecodedImage::new(rgba, width, height, 4), Orientation::Normal, display.source, None);
    Ok(LoadPayload::Demoted { display: Arc::clone(display), output: Arc::new(preview) })
}

fn detail_task(task: &Task) -> Result<LoadPayload, DecodeError> {
    let request = task.detail.ok_or_else(|| DecodeError::Decode("missing tile request".into()))?;
    let tiled = task.tiled.as_ref().ok_or_else(|| DecodeError::Decode("missing tiled image".into()))?;
    let display = tiled.render_request(request).map(Arc::new);
    Ok(LoadPayload::Detail { request, display })
}

fn decode_task(task: &Task, decoders: &DecoderSet, downscaler: &mut Downscaler) -> Result<LoadPayload, DecodeError> {
    let mut file = std::fs::File::open(&task.path)?;
    let stamp = file.metadata().ok().map(|meta| FileStamp::from_metadata(&meta));
    let mut bytes = Vec::with_capacity(stamp.map_or(0, |s| s.len as usize));
    file.read_to_end(&mut bytes)?;
    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decoders.decode_inner(&DecodeRequest {
            path: &task.path,
            bytes: &bytes,
            target_width: task.render.physical.0,
            target_height: task.render.physical.1,
        })
    }))
    .map_err(|_| DecodeError::Decode("decoder panicked on this file".to_owned()))??;
    let render = task.render;
    let display = match &output.decoded {
        Decoded::Still(image) if render.fits() => Some(DisplayCache {
            display: Arc::new(prepare_display(
                image,
                output.orientation,
                (render.physical.0 as f32, render.physical.1 as f32),
                render.resample,
                downscaler,
            )),
            render,
        }),
        _ => None,
    };
    let bytes = measure(&output, display.as_ref().map(|d| d.display.as_ref()));
    Ok(LoadPayload::Image(Box::new(CachedImage { path: task.path.clone(), output: Arc::new(output), display, bytes, stamp })))
}

fn display_task(task: &Task, downscaler: &mut Downscaler) -> Result<LoadPayload, DecodeError> {
    let render = task.render;
    let Some(output) = task.output.as_ref() else {
        return Ok(LoadPayload::Display { display: None, render });
    };
    let display = match &output.decoded {
        Decoded::Still(image) if render.fits() => Some(Arc::new(prepare_display(
            image,
            output.orientation,
            (render.physical.0 as f32, render.physical.1 as f32),
            render.resample,
            downscaler,
        ))),
        _ => None,
    };
    Ok(LoadPayload::Display { display, render })
}
