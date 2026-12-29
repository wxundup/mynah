//! Safe wrappers over the C functions in `native/gpu.cpp`.
use anyhow::{Result, anyhow, bail};
use std::{ffi::{CStr, CString, c_char, c_int, c_void}, marker::PhantomData, path::Path, ptr};

type Raw = *mut c_void;
unsafe extern "C" {
    fn mg_error() -> *const c_char;
    fn mg_open() -> c_int;
    fn mg_card(kind: *mut c_int, driver: *mut c_int) -> c_int;
    fn mg_init(dir: *const c_char) -> c_int;
    fn mg_device(out: *mut c_char, len: c_int) -> c_int;
    fn mg_build(onnx: *const c_char, out: *const c_char, level: c_int, refit: c_int, ranges: *const c_char) -> c_int;
    fn mg_load(path: *const c_char, onnx: *const c_char) -> Raw;
    fn mg_unload(e: Raw);
    fn mg_bind(e: Raw, name: *const c_char, addr: Raw, dims: *const i64, nd: c_int) -> c_int;
    fn mg_ready(e: Raw) -> c_int;
    fn mg_run(e: Raw, s: Raw) -> c_int;
    fn mg_alloc(n: usize) -> Raw;
    fn mg_free(p: Raw);
    fn mg_alloc_host(n: usize) -> Raw;
    fn mg_free_host(p: Raw);
    fn mg_upload(d: Raw, s: *const c_void, n: usize, st: Raw) -> c_int;
    fn mg_download(d: Raw, s: *const c_void, n: usize, st: Raw) -> c_int;
    fn mg_upload_now(d: Raw, s: *const c_void, n: usize) -> c_int;
    fn mg_stream() -> Raw;
    fn mg_stream_free(s: Raw);
    fn mg_wait(s: Raw) -> c_int;
    fn mg_after(later: Raw, earlier: Raw) -> c_int;
    fn mg_capture(s: Raw) -> c_int;
    fn mg_capture_end(s: Raw) -> Raw;
    fn mg_launch(g: Raw, s: Raw) -> c_int;
    fn mg_graph_free(g: Raw);
    fn mg_thread() -> c_int;
    fn mg_memory_used() -> u64;
}

fn error() -> anyhow::Error { anyhow!("{}", unsafe { CStr::from_ptr(mg_error()) }.to_string_lossy().trim()) }
fn ok(r: c_int) -> Result<()> { if r == 0 { Ok(()) } else { Err(error()) } }
fn some(p: Raw) -> Result<Raw> { if p.is_null() { Err(error()) } else { Ok(p) } }
fn c(s: &str) -> CString { CString::new(s).unwrap_or_default() }
fn cp(p: &Path) -> CString { c(&p.to_string_lossy()) }

/// Opens the GPU. `runtime` is the folder with the TensorRT files. Safe to call again from any thread.
pub fn init(runtime: &Path) -> Result<()> { if unsafe { mg_init(cp(runtime).as_ptr()) } != 0 { return Err(error()); } Ok(()) }
/// Which generation the graphics card is (120 for the RTX 50 series) and the newest CUDA its driver knows (12090 for 12.9).
/// Needs only the driver, none of the files in `runtime`.
pub fn card() -> Result<(u32, u32)> { let (mut k, mut d) = (0, 0); if unsafe { mg_open() } != 0 { return Err(error()); } ok(unsafe { mg_card(&mut k, &mut d) })?; Ok((k as u32, d as u32)) }
/// Must run once on every thread that talks to the GPU.
pub fn enter_thread() -> Result<()> { ok(unsafe { mg_thread() }) }
/// "name|architecture|driver|TensorRT version"
pub fn device() -> String {
    let mut b = [0 as c_char; 256];
    unsafe { mg_device(b.as_mut_ptr(), 256); CStr::from_ptr(b.as_ptr()) }.to_string_lossy().into_owned()
}
pub fn memory_used() -> u64 { unsafe { mg_memory_used() } }
pub fn build(onnx: &Path, out: &Path, level: i32, refit: bool, ranges: &str) -> Result<()> {
    ok(unsafe { mg_build(cp(onnx).as_ptr(), cp(out).as_ptr(), level, refit as c_int, c(ranges).as_ptr()) })
}

static QUIET: parking_lot::ReentrantMutex<()> = parking_lot::ReentrantMutex::new(());
pub type Quiet = parking_lot::ReentrantMutexGuard<'static, ()>;
/// Loading or freeing networks spoils any recording that is being made at that moment, even on another thread.
/// Whoever loads or records holds this.
pub fn quiet() -> Quiet { QUIET.lock() }
pub fn try_quiet() -> Option<Quiet> { QUIET.try_lock() }

pub struct Net(Raw);
unsafe impl Send for Net {}
impl Net {
    pub fn load(engine: &Path, weights_from: Option<&Path>) -> Result<Self> {
        let w = weights_from.map(cp);
        Ok(Self(some(unsafe { mg_load(cp(engine).as_ptr(), w.as_ref().map_or(ptr::null(), |w| w.as_ptr())) })?))
    }
    pub fn input<T>(&self, name: &str, b: &Buf<T>, dims: &[i64]) -> Result<()> {
        if dims.iter().product::<i64>() as usize > b.len { bail!("{name}: buffer too small"); }
        ok(unsafe { mg_bind(self.0, c(name).as_ptr(), b.p, dims.as_ptr(), dims.len() as c_int) })
    }
    pub fn output<T>(&self, name: &str, b: &Buf<T>) -> Result<()> { ok(unsafe { mg_bind(self.0, c(name).as_ptr(), b.p, ptr::null(), 0) }) }
    pub fn ready(&self) -> Result<()> { ok(unsafe { mg_ready(self.0) }) }
    pub fn run(&self, s: &Stream) -> Result<()> { ok(unsafe { mg_run(self.0, s.0) }) }
}
impl Drop for Net { fn drop(&mut self) { unsafe { mg_unload(self.0) } } }

/// Memory on the GPU.
pub struct Buf<T> { p: Raw, len: usize, _t: PhantomData<T> }
unsafe impl<T> Send for Buf<T> {}
impl<T: bytemuck::Pod> Buf<T> {
    pub fn new(len: usize) -> Result<Self> { Ok(Self { p: some(unsafe { mg_alloc(len.max(1) * size_of::<T>()) })?, len, _t: PhantomData }) }
    pub fn from(v: &[T]) -> Result<Self> { let b = Self::new(v.len())?; b.set(v)?; Ok(b) }
    pub fn set(&self, v: &[T]) -> Result<()> { assert!(v.len() <= self.len); ok(unsafe { mg_upload_now(self.p, v.as_ptr().cast(), size_of_val(v)) }) }
    pub fn get(&self) -> Result<Vec<T>> { let h = Shared::<T>::new(self.len)?; let s = Stream::new()?; ok(unsafe { mg_download(h.host.cast(), self.p, self.len * size_of::<T>(), s.0) })?; s.wait()?; Ok(h.to_vec()) }
    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
}
impl<T> Drop for Buf<T> { fn drop(&mut self) { unsafe { mg_free(self.p) } } }

/// Normal memory the GPU can read and write directly, paired with a buffer on the GPU.
pub struct Shared<T> { host: *mut T, pub gpu: Buf<T> }
unsafe impl<T> Send for Shared<T> {}
impl<T: bytemuck::Pod> Shared<T> {
    pub fn new(len: usize) -> Result<Self> { let gpu = Buf::new(len)?; Ok(Self { host: some(unsafe { mg_alloc_host(len * size_of::<T>()) })?.cast(), gpu }) }
    pub fn upload(&self, n: usize, s: &Stream) -> Result<()> { assert!(n <= self.gpu.len); ok(unsafe { mg_upload(self.gpu.p, self.host.cast(), n * size_of::<T>(), s.0) }) }
    pub fn download(&self, n: usize, s: &Stream) -> Result<()> { assert!(n <= self.gpu.len); ok(unsafe { mg_download(self.host.cast(), self.gpu.p, n * size_of::<T>(), s.0) }) }
}
impl<T> std::ops::Deref for Shared<T> { type Target = [T]; fn deref(&self) -> &[T] { unsafe { std::slice::from_raw_parts(self.host, self.gpu.len) } } }
impl<T> std::ops::DerefMut for Shared<T> { fn deref_mut(&mut self) -> &mut [T] { unsafe { std::slice::from_raw_parts_mut(self.host, self.gpu.len) } } }
impl<T> Drop for Shared<T> { fn drop(&mut self) { unsafe { mg_free_host(self.host.cast()) } } }

pub struct Stream(Raw);
unsafe impl Send for Stream {}
impl Stream {
    pub fn new() -> Result<Self> { Ok(Self(some(unsafe { mg_stream() })?)) }
    pub fn wait(&self) -> Result<()> { ok(unsafe { mg_wait(self.0) }) }
    /// Everything queued here from now on waits for what is already queued on `earlier`.
    pub fn after(&self, earlier: &Stream) -> Result<()> { ok(unsafe { mg_after(self.0, earlier.0) }) }
    /// Records the work queued by `f` so it can be replayed with a single call.
    pub fn record(&self, f: impl FnOnce() -> Result<()>) -> Result<Graph> {
        ok(unsafe { mg_capture(self.0) })?;
        let r = f();
        let g = unsafe { mg_capture_end(self.0) };
        if let Err(e) = r { if !g.is_null() { unsafe { mg_graph_free(g) } } return Err(e); }
        Ok(Graph(some(g)?))
    }
    pub fn launch(&self, g: &Graph) -> Result<()> { ok(unsafe { mg_launch(g.0, self.0) }) }
}
impl Drop for Stream { fn drop(&mut self) { unsafe { mg_stream_free(self.0) } } }
pub struct Graph(Raw);
unsafe impl Send for Graph {}
impl Drop for Graph { fn drop(&mut self) { unsafe { mg_graph_free(self.0) } } }
