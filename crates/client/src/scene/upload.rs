//! The scene's texture uploads, batched per frame so the main thread never waits on the GPU for one.
//!
//! [`GpuImage::upload_levels`](super::GpuImage) records its copy into the batch being recorded and leaves its
//! staging buffer with it. The renderer [`submit`]s the batch just before the frame that may draw the new images,
//! on the same queue: submission order and the copy's barrier (to `FRAGMENT_SHADER` reads) make the frame see
//! them. The batch's staging buffers and command buffer are freed once its fence has signalled, checked at the
//! next submit. Waiting for the frames in flight ([`wait_idle`]) waits for the batch too, so what that wait lets
//! the scene free is no longer being copied either.
//!
//! Staging buffers are kept once their batch has run and reused for later uploads (up to [`POOL_BYTES`]), so an
//! upload rarely allocates host memory or touches fresh pages.
//!
//! An image must not be destroyed between its upload and the next [`submit`]: the scene frees what it draws some frames
//! after it last did, and [`discard`]s what it never drew.
//!
//! A thread that makes meshes for the main one (`scene/builder.rs`) records [`apart`]: into batches of its own, each
//! with a command pool of its own, as a pool is for one thread at a time. It closes one with what it made
//! ([`take_apart`]) and the main thread is [`hand_over`] it with that, to submit with its own before the frame that
//! may draw it.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use ash::vk;
use gpu_allocator::vulkan::Allocator;

use super::{destroy_image, free_buffer, host_buffer, GpuBuffer, GpuImage};

/// The most bytes of idle staging buffers kept for reuse.
const POOL_BYTES: usize = 192 << 20;
/// The smallest staging buffer made: smaller uploads share sizes, so their buffers are reused.
const MIN_STAGING: usize = 256 << 10;

/// A staging buffer and its size in bytes.
struct Staging {
    buffer: GpuBuffer,
    capacity: usize,
}

pub(super) struct Batch {
    pool: vk::CommandPool,
    cb: vk::CommandBuffer,
    /// The pool is the batch's alone ([`apart`]) and is kept with its one command buffer for a later batch.
    own_pool: bool,
    /// It could not be closed, and is not to be submitted.
    broken: bool,
    staging: Vec<Staging>,
    /// What the batch fills that is not wanted any more ([`discard`]), freed with it.
    unwanted: (Vec<GpuBuffer>, Vec<GpuImage>),
}

// A batch is at one thread at a time, as its pool is.
unsafe impl Send for Batch {}

struct Submitted {
    fence: vk::Fence,
    batches: Vec<Batch>,
}

struct Uploads {
    recording: Option<Batch>,
    /// Closed batches of other threads, for the next [`submit`].
    handed: Vec<Batch>,
    submitted: Vec<Submitted>,
    fences: Vec<vk::Fence>,
    /// Idle staging buffers, for reuse.
    idle: Vec<Staging>,
    /// Idle command pools of batches recorded apart, each with its command buffer.
    spare: Vec<(vk::CommandPool, vk::CommandBuffer)>,
    allocator: Option<Arc<Mutex<Allocator>>>,
}

// One device per run. The main thread records into `recording` and submits; a thread that records apart takes
// staging buffers and pools from here and nothing else.
static UPLOADS: Mutex<Uploads> = Mutex::new(Uploads {
    recording: None,
    handed: Vec::new(),
    submitted: Vec::new(),
    fences: Vec::new(),
    idle: Vec::new(),
    spare: Vec::new(),
    allocator: None,
});

/// What a thread that records apart has open.
struct Apart {
    /// The queue family its pools are for.
    family: u32,
    batch: Option<Batch>,
}

thread_local! {
    static APART: RefCell<Option<Apart>> = const { RefCell::new(None) };
}

/// Have this thread's uploads recorded into batches of its own from now on, with pools for queue family `family`.
pub(super) fn apart(family: u32) {
    APART.with(|a| *a.borrow_mut() = Some(Apart { family, batch: None }));
}

/// Whether this thread records [`apart`].
pub(super) fn is_apart() -> bool {
    APART.with(|a| a.borrow().is_some())
}

/// Close the batch this thread has recorded apart, if any, to be [`hand_over`]ed on the main thread.
pub(super) fn take_apart(device: &ash::Device) -> Option<Batch> {
    let mut batch = APART.with(|a| a.borrow_mut().as_mut().and_then(|a| a.batch.take()))?;
    if let Err(e) = unsafe { device.end_command_buffer(batch.cb) } {
        // Nothing of it runs: what it was to fill is drawn as it is. Not seen.
        log::warn!("scene uploads: end of a batch: {e}");
        batch.broken = true;
    }
    Some(batch)
}

/// Take a batch another thread closed, for the next [`submit`].
pub(super) fn hand_over(device: &ash::Device, batch: Batch) {
    let mut up = UPLOADS.lock().unwrap();
    match batch.broken {
        true => recycle(device, &mut up, batch),
        false => up.handed.push(batch),
    }
}

/// A command buffer begun for one submit.
fn begin(device: &ash::Device, cb: vk::CommandBuffer) -> Result<(), vk::Result> {
    let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    unsafe { device.begin_command_buffer(cb, &begin) }
}

fn allocate_cb(device: &ash::Device, pool: vk::CommandPool) -> Result<vk::CommandBuffer, vk::Result> {
    let info = vk::CommandBufferAllocateInfo::default()
        .command_pool(pool)
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_buffer_count(1);
    Ok(unsafe { device.allocate_command_buffers(&info)?[0] })
}

/// A batch begun in a pool of its own: a spare one, or a new one for queue family `family`.
fn begin_apart(device: &ash::Device, family: u32) -> Result<Batch> {
    let spare = UPLOADS.lock().unwrap().spare.pop();
    let (pool, cb) = match spare {
        Some(spare) => spare,
        None => {
            let info = vk::CommandPoolCreateInfo::default().queue_family_index(family);
            let pool = unsafe { device.create_command_pool(&info, None)? };
            match allocate_cb(device, pool) {
                Ok(cb) => (pool, cb),
                Err(e) => {
                    unsafe { device.destroy_command_pool(pool, None) };
                    return Err(e.into());
                }
            }
        }
    };
    if let Err(e) = begin(device, cb) {
        UPLOADS.lock().unwrap().spare.push((pool, cb));
        return Err(e.into());
    }
    Ok(Batch { pool, cb, own_pool: true, broken: false, staging: Vec::new(), unwanted: Default::default() })
}

/// The smallest idle staging buffer that holds `len` bytes, taken out.
fn idle_staging(up: &mut Uploads, len: usize) -> Option<Staging> {
    let best = up.idle.iter().enumerate().filter(|(_, s)| s.capacity >= len).min_by_key(|(_, s)| s.capacity);
    best.map(|(i, _)| i).map(|i| up.idle.swap_remove(i))
}

fn new_staging(device: &ash::Device, allocator: &Arc<Mutex<Allocator>>, len: usize) -> Result<Staging> {
    let capacity = len.next_power_of_two().max(MIN_STAGING);
    let buffer = host_buffer(device, allocator, capacity, vk::BufferUsageFlags::TRANSFER_SRC, "scene.staging")?;
    Ok(Staging { buffer, capacity })
}

/// Copy `levels` one after another into `staging`, which holds them.
fn fill(staging: &Staging, levels: &[&[u8]]) {
    let mapped = staging.buffer.allocation.as_ref().and_then(|a| a.mapped_slice()).expect("host-visible");
    let mut at = mapped.as_ptr() as *mut u8;
    for level in levels {
        // SAFETY: the buffer holds `capacity >= len` mapped bytes, and no batch uses an idle buffer.
        unsafe {
            std::ptr::copy_nonoverlapping(level.as_ptr(), at, level.len());
            at = at.add(level.len());
        }
    }
}

/// [`record`] on a thread that records apart: the lock is held only to take a staging buffer or a pool, so the
/// main thread never waits for a copy made here.
fn record_apart(
    device: &ash::Device,
    allocator: &Arc<Mutex<Allocator>>,
    levels: &[&[u8]],
    commands: impl FnOnce(vk::CommandBuffer, vk::Buffer),
) -> Result<()> {
    let len: usize = levels.iter().map(|l| l.len()).sum();
    let idle = {
        let mut up = UPLOADS.lock().unwrap();
        if up.allocator.is_none() {
            up.allocator = Some(allocator.clone());
        }
        idle_staging(&mut up, len)
    };
    let staging = match idle {
        Some(staging) => staging,
        None => new_staging(device, allocator, len)?,
    };
    let begun = APART.with(|a| {
        let mut a = a.borrow_mut();
        let a = a.as_mut().expect("asked by the caller");
        if a.batch.is_none() {
            a.batch = Some(begin_apart(device, a.family)?);
        }
        Ok::<vk::CommandBuffer, anyhow::Error>(a.batch.as_ref().expect("begun above").cb)
    });
    let cb = match begun {
        Ok(cb) => cb,
        Err(e) => {
            UPLOADS.lock().unwrap().idle.push(staging);
            return Err(e);
        }
    };
    fill(&staging, levels);
    commands(cb, staging.buffer.buffer);
    APART.with(|a| a.borrow_mut().as_mut().and_then(|a| a.batch.as_mut()).expect("begun above").staging.push(staging));
    Ok(())
}

/// Copy `levels` one after another into a staging buffer, then record `commands` (given the command buffer and
/// the staging buffer, the levels from offset 0) into the open batch, beginning one from `pool` if none is open.
pub(super) fn record(
    device: &ash::Device,
    allocator: &Arc<Mutex<Allocator>>,
    pool: vk::CommandPool,
    levels: &[&[u8]],
    commands: impl FnOnce(vk::CommandBuffer, vk::Buffer),
) -> Result<()> {
    if is_apart() {
        return record_apart(device, allocator, levels, commands);
    }
    let mut up = UPLOADS.lock().unwrap();
    if up.allocator.is_none() {
        up.allocator = Some(allocator.clone());
    }
    if up.recording.is_none() {
        let cb = allocate_cb(device, pool)?;
        if let Err(e) = begin(device, cb) {
            unsafe { device.free_command_buffers(pool, &[cb]) };
            return Err(e.into());
        }
        up.recording = Some(Batch { pool, cb, own_pool: false, broken: false, staging: Vec::new(), unwanted: Default::default() });
    }
    let len: usize = levels.iter().map(|l| l.len()).sum();
    let staging = match idle_staging(&mut up, len) {
        Some(staging) => staging,
        None => new_staging(device, allocator, len)?,
    };
    fill(&staging, levels);
    let batch = up.recording.as_mut().expect("begun above");
    commands(batch.cb, staging.buffer.buffer);
    batch.staging.push(staging);
    Ok(())
}

/// Free buffers and images that no frame has drawn, once what uploads they are in have run.
pub(super) fn discard(
    device: &ash::Device,
    allocator: &Arc<Mutex<Allocator>>,
    buffers: Vec<GpuBuffer>,
    images: Vec<GpuImage>,
) {
    if buffers.is_empty() && images.is_empty() {
        return;
    }
    // On a thread that records apart they are of the batch it has open, or of none yet.
    let mut things = Some((buffers, images));
    let apart = APART.with(|a| {
        let mut a = a.borrow_mut();
        let Some(a) = a.as_mut() else { return false };
        if let Some(batch) = a.batch.as_mut() {
            let (buffers, images) = things.take().expect("not taken yet");
            batch.unwanted.0.extend(buffers);
            batch.unwanted.1.extend(images);
        }
        true
    });
    let Some((buffers, images)) = things else { return };
    if apart {
        return free(device, allocator, (buffers, images));
    }
    let mut up = UPLOADS.lock().unwrap();
    let Uploads { recording, handed, submitted, .. } = &mut *up;
    let last = handed.last_mut().or(submitted.last_mut().and_then(|s| s.batches.last_mut()));
    match recording.as_mut().or(last) {
        Some(batch) => {
            batch.unwanted.0.extend(buffers);
            batch.unwanted.1.extend(images);
        }
        None => free(device, allocator, (buffers, images)),
    }
}

fn free(device: &ash::Device, allocator: &Arc<Mutex<Allocator>>, (buffers, images): (Vec<GpuBuffer>, Vec<GpuImage>)) {
    for mut buffer in buffers {
        free_buffer(device, allocator, &mut buffer);
    }
    for image in images {
        destroy_image(device, allocator, Some(image));
    }
}

/// Submit the open batch and those handed over, if any, and free the batches that have finished. Call before
/// submitting a frame.
pub(crate) fn submit(device: &ash::Device, queue: vk::Queue) -> Result<()> {
    let mut up = UPLOADS.lock().unwrap();
    reap(device, &mut up, false);
    // Those handed over first: what the main thread recorded since may read what they fill.
    let mut batches = std::mem::take(&mut up.handed);
    let ended = match up.recording.take() {
        Some(batch) => {
            let ended = unsafe { device.end_command_buffer(batch.cb) };
            batches.push(batch);
            ended
        }
        None => Ok(()),
    };
    if batches.is_empty() {
        return Ok(());
    }
    let fence = match up.fences.pop() {
        Some(f) => f,
        None => match unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) } {
            Ok(f) => f,
            Err(e) => {
                batches.into_iter().for_each(|batch| recycle(device, &mut up, batch));
                return Err(e.into());
            }
        },
    };
    let cbs: Vec<vk::CommandBuffer> = batches.iter().map(|b| b.cb).collect();
    let result = ended.and_then(|()| unsafe {
        device.queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&cbs)], fence)
    });
    if let Err(e) = result {
        // Not submitted: nothing runs, so they can go now.
        up.fences.push(fence);
        batches.into_iter().for_each(|batch| recycle(device, &mut up, batch));
        return Err(e.into());
    }
    up.submitted.push(Submitted { fence, batches });
    Ok(())
}

/// Submit the open batch and wait for every batch to finish.
pub(crate) fn wait_idle(device: &ash::Device, queue: vk::Queue) {
    if let Err(e) = submit(device, queue) {
        log::warn!("scene uploads: submit: {e}");
    }
    let mut up = UPLOADS.lock().unwrap();
    reap(device, &mut up, true);
}

/// Free everything, once the device is idle (before the allocator and the command pool go).
pub(crate) fn shutdown(device: &ash::Device) {
    let mut up = UPLOADS.lock().unwrap();
    let allocator = up.allocator.take();
    let mut batches: Vec<Batch> = up.recording.take().into_iter().chain(std::mem::take(&mut up.handed)).collect();
    for s in std::mem::take(&mut up.submitted) {
        unsafe { device.destroy_fence(s.fence, None) };
        batches.extend(s.batches);
    }
    let idle = std::mem::take(&mut up.idle);
    let (pool, cb) = (vk::CommandPool::null(), vk::CommandBuffer::null());
    batches.push(Batch { pool, cb, own_pool: false, broken: false, staging: idle, unwanted: Default::default() });
    for (pool, _) in std::mem::take(&mut up.spare) {
        unsafe { device.destroy_command_pool(pool, None) };
    }
    for batch in batches {
        if batch.own_pool {
            unsafe { device.destroy_command_pool(batch.pool, None) };
        } else if batch.cb != vk::CommandBuffer::null() {
            unsafe { device.free_command_buffers(batch.pool, &[batch.cb]) };
        }
        for s in batch.staging {
            destroy(device, allocator.as_ref(), s);
        }
        if let Some(allocator) = &allocator {
            free(device, allocator, batch.unwanted);
        }
    }
    for f in std::mem::take(&mut up.fences) {
        unsafe { device.destroy_fence(f, None) };
    }
}

/// Free the submitted batches that have finished (`wait`: wait for all of them first).
fn reap(device: &ash::Device, up: &mut Uploads, wait: bool) {
    if up.submitted.is_empty() {
        return;
    }
    if wait {
        let fences: Vec<vk::Fence> = up.submitted.iter().map(|s| s.fence).collect();
        let _ = unsafe { device.wait_for_fences(&fences, true, u64::MAX) };
    }
    let mut done = Vec::new();
    let Uploads { submitted, fences, .. } = &mut *up;
    submitted.retain_mut(|s| {
        if !unsafe { device.get_fence_status(s.fence) }.unwrap_or(false) {
            return true;
        }
        let _ = unsafe { device.reset_fences(&[s.fence]) };
        fences.push(s.fence);
        done.append(&mut s.batches);
        false
    });
    for batch in done {
        recycle(device, up, batch);
    }
}

/// Free a batch that has run (or never will), keeping its staging buffers for reuse up to [`POOL_BYTES`].
fn recycle(device: &ash::Device, up: &mut Uploads, batch: Batch) {
    if !batch.own_pool {
        unsafe { device.free_command_buffers(batch.pool, &[batch.cb]) };
    } else if unsafe { device.reset_command_pool(batch.pool, vk::CommandPoolResetFlags::empty()) }.is_ok() {
        // No thread has it now: the next batch recorded apart takes it.
        up.spare.push((batch.pool, batch.cb));
    } else {
        unsafe { device.destroy_command_pool(batch.pool, None) };
    }
    if let Some(allocator) = &up.allocator {
        free(device, allocator, batch.unwanted);
    }
    let mut kept: usize = up.idle.iter().map(|s| s.capacity).sum();
    for s in batch.staging {
        if kept + s.capacity <= POOL_BYTES {
            kept += s.capacity;
            up.idle.push(s);
        } else {
            destroy(device, up.allocator.as_ref(), s);
        }
    }
}

fn destroy(device: &ash::Device, allocator: Option<&Arc<Mutex<Allocator>>>, s: Staging) {
    unsafe { device.destroy_buffer(s.buffer.buffer, None) };
    if let (Some(a), Some(allocator)) = (s.buffer.allocation, allocator) {
        let _ = allocator.lock().unwrap().free(a);
    }
}
