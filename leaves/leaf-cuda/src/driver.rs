//! The driver library, loaded at run time, and what the crate hands out of it: a card, streams, device buffers,
//! loaded modules, functions and launches, and the card's own time between marks of a stream.
//!
//! Every `unsafe` of the crate is in `impl Library` below. Its functions are private to this file and are called
//! only with handles and addresses that the owning values of this file hold (a `Stream`'s stream, a `Buffer`'s
//! memory with its length, a `Loaded` module, a `Function` with the parameter sizes the driver reported, the image a
//! `Module` holds for the driver, the events of a `Marks`), so the public functions are safe to call. No handle and
//! no device address is public.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::module::{Arch, Module};
use crate::refusal::Refusal;

/// The driver library's name, as the driver's package installs it.
pub const DRIVER_LIBRARY: &str = "libcuda.so.1";

/// `CUresult`: 0 is success.
type Status = c_int;
/// `CUcontext`, `CUstream`, `CUevent`, `CUmodule`, `CUfunction`: pointers the driver alone reads.
type Handle = *mut c_void;
/// `CUdeviceptr`: an address in the card's memory.
type Address = u64;
/// `unsigned int`, under a short name for the one call that takes seven of them: a launch's blocks and threads
/// along each axis and its bytes of shared memory.
type U = c_uint;
/// `void **`: one pointer for each argument of a launch, or one value for each option of a module load.
type Places = *mut *mut c_void;

/// `CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR` and `_MINOR`.
const COMPUTE_CAPABILITY_MAJOR: c_int = 75;
const COMPUTE_CAPABILITY_MINOR: c_int = 76;
/// `CUDA_ERROR_NOT_FOUND`: the module holds no such name.
const NOT_FOUND: Status = 500;

/// `CU_JIT_ERROR_LOG_BUFFER` and `CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES` of `CUjit_option`: the room the driver prints
/// its error log of a module load into (a `char *`), and that room's size in bytes (an `unsigned int`, handed in
/// the place of its pointer).
const ERROR_LOG_BUFFER: c_int = 5;
const ERROR_LOG_BUFFER_SIZE_BYTES: c_int = 6;

/// `CU_EVENT_DEFAULT` of `CUevent_flags`: an event that keeps the card's time (one made with
/// `CU_EVENT_DISABLE_TIMING` keeps none).
const EVENT_DEFAULT: c_uint = 0;

/// The calls taken from the driver: ONE table. A line is one call: the name the crate calls it by, the symbol the
/// driver library exports, and the arguments `cuda.h` (CUDA 13.4) declares for that symbol (every call answers a
/// `CUresult`). A call is ADDED by its line here and nowhere else: the line makes the field of `Calls`, its lookup
/// when the library is loaded and its place in [`DRIVER_CALLS`], and no caller of another call changes.
macro_rules! driver_calls {
    ($($call:ident = $symbol:literal: fn($($argument:ty),*);)*) => {
        // Unsafe C functions by their types; they are called in `impl Library` alone.
        #[allow(unsafe_code)]
        struct Calls {
            $($call: unsafe extern "C" fn($($argument),*) -> Status,)*
        }

        impl Calls {
            /// Every call of the table, looked up in the loaded library. The first one the library lacks is the
            /// refusal.
            fn of(held: &libloading::Library, library: &str) -> Result<Calls, Refusal> {
                Ok(Calls {
                    $($call: Library::call(held, library, $symbol)?,)*
                })
            }
        }

        /// The symbols the crate takes from the driver library, in the order of its one table. A library that
        /// lacks one is refused when it is loaded ([`Refusal::DriverLacks`] names the first it lacks).
        pub const DRIVER_CALLS: &[&str] = &[$($symbol),*];
    };
}

driver_calls! {
    init = "cuInit": fn(c_uint);
    device_get = "cuDeviceGet": fn(*mut c_int, c_int);
    device_attribute = "cuDeviceGetAttribute": fn(*mut c_int, c_int, c_int);
    primary_retain = "cuDevicePrimaryCtxRetain": fn(*mut Handle, c_int);
    primary_release = "cuDevicePrimaryCtxRelease_v2": fn(c_int);
    set_current = "cuCtxSetCurrent": fn(Handle);
    synchronize = "cuCtxSynchronize": fn();
    stream_create = "cuStreamCreate": fn(*mut Handle, c_uint);
    stream_synchronize = "cuStreamSynchronize": fn(Handle);
    stream_destroy = "cuStreamDestroy_v2": fn(Handle);
    event_create = "cuEventCreate": fn(*mut Handle, c_uint);
    event_record = "cuEventRecord": fn(Handle, Handle);
    event_elapsed = "cuEventElapsedTime_v2": fn(*mut f32, Handle, Handle);
    event_destroy = "cuEventDestroy_v2": fn(Handle);
    mem_alloc = "cuMemAlloc_v2": fn(*mut Address, usize);
    mem_free = "cuMemFree_v2": fn(Address);
    to_device = "cuMemcpyHtoD_v2": fn(Address, *const c_void, usize);
    to_host = "cuMemcpyDtoH_v2": fn(*mut c_void, Address, usize);
    module_load = "cuModuleLoadDataEx": fn(*mut Handle, *const c_void, c_uint, *mut c_int, Places);
    module_unload = "cuModuleUnload": fn(Handle);
    module_function = "cuModuleGetFunction": fn(*mut Handle, Handle, *const c_char);
    parameter_count = "cuFuncGetParamCount": fn(Handle, *mut usize);
    parameter_info = "cuFuncGetParamInfo": fn(Handle, usize, *mut usize, *mut usize);
    launch = "cuLaunchKernel": fn(Handle, U, U, U, U, U, U, U, Handle, Places, Places);
    error_name = "cuGetErrorName": fn(Status, *mut *const c_char);
}

/// The loaded driver library and its calls. The calls are used only while the library is held: both live here.
struct Library {
    calls: Calls,
    _held: libloading::Library,
}

// The one place of unsafe code in the crate: the driver's C interface. Each use says what it stands on.
#[allow(unsafe_code)]
impl Library {
    fn load(name: &str) -> Result<Library, Refusal> {
        // SAFETY: loading a shared library runs its initialisers; the driver library is made to be loaded this way,
        // and a name that is no library is an error value, not a fault.
        let held = unsafe { libloading::Library::new(name) }.map_err(|why| Refusal::NoDriver {
            library: name.to_owned(),
            why: why.to_string(),
        })?;
        let calls = Calls::of(&held, name)?;
        Ok(Library { calls, _held: held })
    }

    /// One call of the driver by its symbol. `T` is the type its line of the table gives it.
    fn call<T: Copy>(
        held: &libloading::Library,
        library: &str,
        symbol: &'static str,
    ) -> Result<T, Refusal> {
        // SAFETY: `T` is the C function type `cuda.h` declares for `symbol` (its line of the table), and the copied
        // pointer is kept beside the library it points into (`Library`), so it is never called after an unload.
        match unsafe { held.get::<T>(symbol.as_bytes()) } {
            Ok(found) => Ok(*found),
            Err(_) => Err(Refusal::DriverLacks {
                library: library.to_owned(),
                call: symbol,
            }),
        }
    }

    /// A status of the driver as a result, with the driver's own name of the error.
    fn told(&self, call: &'static str, status: Status) -> Result<(), Refusal> {
        if status == 0 {
            return Ok(());
        }
        let mut name: *const c_char = std::ptr::null();
        // SAFETY: cuGetErrorName writes a pointer to a NUL-terminated string that lives as long as the library, or
        // answers an error and leaves the pointer null; the text is copied at once.
        let name = unsafe {
            if (self.calls.error_name)(status, &mut name) == 0 && !name.is_null() {
                CStr::from_ptr(name).to_string_lossy().into_owned()
            } else {
                String::from("an error the driver does not name")
            }
        };
        Err(Refusal::Driver {
            call,
            code: status,
            name,
        })
    }

    /// The card of that ordinal: its device, its compute capability and its retained primary context.
    fn card(&self, ordinal: c_int) -> Result<(c_int, Arch, Handle), Refusal> {
        let (mut device, mut major, mut minor) = (0, 0, 0);
        let mut context: Handle = std::ptr::null_mut();
        // SAFETY: every out pointer is a live local of the type the call writes; cuInit comes first.
        unsafe {
            self.told("cuInit", (self.calls.init)(0))?;
            self.told("cuDeviceGet", (self.calls.device_get)(&mut device, ordinal))?;
            let attribute = self.calls.device_attribute;
            let status = attribute(&mut major, COMPUTE_CAPABILITY_MAJOR, device);
            self.told("cuDeviceGetAttribute", status)?;
            let status = attribute(&mut minor, COMPUTE_CAPABILITY_MINOR, device);
            self.told("cuDeviceGetAttribute", status)?;
            let retained = (self.calls.primary_retain)(&mut context, device);
            self.told("cuDevicePrimaryCtxRetain", retained)?;
        }
        Ok((
            device,
            Arch::new(major.unsigned_abs(), minor.unsigned_abs()),
            context,
        ))
    }

    /// Makes the context the calling thread's current one.
    fn current(&self, context: Handle) -> Result<(), Refusal> {
        // SAFETY: `context` is a primary context this library retained and has not released (`Opened` holds it).
        self.told("cuCtxSetCurrent", unsafe {
            (self.calls.set_current)(context)
        })
    }

    /// Waits for everything the current context was asked to do.
    fn settle(&self) -> Result<(), Refusal> {
        // SAFETY: no argument; the caller made a context current.
        self.told("cuCtxSynchronize", unsafe { (self.calls.synchronize)() })
    }

    fn release(&self, device: c_int) {
        // SAFETY: `device` is the one whose primary context this library retained once; this is its one release.
        let _ = unsafe { (self.calls.primary_release)(device) };
    }

    fn stream(&self) -> Result<Handle, Refusal> {
        let mut stream: Handle = std::ptr::null_mut();
        // SAFETY: the out pointer is a live local; flags 0 is the default stream kind.
        self.told("cuStreamCreate", unsafe {
            (self.calls.stream_create)(&mut stream, 0)
        })?;
        Ok(stream)
    }

    fn stream_wait(&self, stream: Handle) -> Result<(), Refusal> {
        // SAFETY: `stream` was made by `stream` above and is destroyed only when its `Stream` drops.
        self.told("cuStreamSynchronize", unsafe {
            (self.calls.stream_synchronize)(stream)
        })
    }

    fn stream_end(&self, stream: Handle) {
        // SAFETY: as `stream_wait`; called once, by the drop of the `Stream` that holds it.
        let _ = unsafe { (self.calls.stream_destroy)(stream) };
    }

    /// An event that keeps the card's time, in no stream yet.
    fn event(&self) -> Result<Handle, Refusal> {
        let mut event: Handle = std::ptr::null_mut();
        // SAFETY: the out pointer is a live local; the flags are the default kind of event.
        self.told("cuEventCreate", unsafe {
            (self.calls.event_create)(&mut event, EVENT_DEFAULT)
        })?;
        Ok(event)
    }

    /// Puts `event` after everything `stream` was asked so far.
    fn event_record(&self, event: Handle, stream: Handle) -> Result<(), Refusal> {
        // SAFETY: `event` was made by `event` above and `stream` by `stream`, both in the context of the `Stream`
        // whose `Marks` holds the event; each is destroyed only when its holder drops.
        self.told("cuEventRecord", unsafe {
            (self.calls.event_record)(event, stream)
        })
    }

    /// The card's own time from `earlier` to `later`, in milliseconds.
    fn event_apart(&self, earlier: Handle, later: Handle) -> Result<f32, Refusal> {
        let mut milliseconds = 0.0f32;
        // SAFETY: both events are held by the `Marks` calling this, which recorded both and waited for their
        // stream; the out pointer is a live local.
        self.told("cuEventElapsedTime", unsafe {
            (self.calls.event_elapsed)(&mut milliseconds, earlier, later)
        })?;
        Ok(milliseconds)
    }

    fn event_end(&self, event: Handle) {
        // SAFETY: as `event_record`; called once, by the drop of the `Marks` that holds it.
        let _ = unsafe { (self.calls.event_destroy)(event) };
    }

    fn allocate(&self, bytes: usize) -> Result<Address, Refusal> {
        let mut address: Address = 0;
        // SAFETY: the out pointer is a live local.
        self.told("cuMemAlloc", unsafe {
            (self.calls.mem_alloc)(&mut address, bytes)
        })?;
        Ok(address)
    }

    fn free(&self, address: Address) {
        // SAFETY: `address` came from `allocate`; called once, by the drop of the `Buffer` that holds it.
        let _ = unsafe { (self.calls.mem_free)(address) };
    }

    /// Copies `host` to the device memory at `address`, which holds at least `host.len()` elements of `T`.
    fn to_device<T: Plain>(&self, address: Address, host: &[T]) -> Result<(), Refusal> {
        // SAFETY: the driver reads `size_of_val(host)` bytes of a live slice of plain numbers and writes them into
        // device memory that the `Buffer` calling this allocated with that many bytes.
        let status =
            unsafe { (self.calls.to_device)(address, host.as_ptr().cast(), size_of_val(host)) };
        self.told("cuMemcpyHtoD", status)
    }

    /// Copies the `len` elements of `T` in the device memory at `address` to the host.
    fn to_host<T: Plain>(&self, address: Address, len: usize) -> Result<Vec<T>, Refusal> {
        let mut host = Vec::<T>::with_capacity(len);
        let bytes = len * size_of::<T>();
        // SAFETY: the driver writes `bytes` bytes into room the vector has; the `Buffer` calling this holds that
        // many bytes at `address`.
        let status = unsafe { (self.calls.to_host)(host.as_mut_ptr().cast(), address, bytes) };
        self.told("cuMemcpyDtoH", status)?;
        // SAFETY: the copy succeeded, so the first `len` elements are written, and every bit pattern is a value of
        // a `Plain` type.
        unsafe { host.set_len(len) };
        Ok(host)
    }

    /// Loads a module from `image`, the bytes a [`Module`] holds for the driver, and has the driver print its error
    /// log into `log`.
    fn module(&self, image: &[u8], log: &mut [u8]) -> Result<Handle, Refusal> {
        let mut loaded: Handle = std::ptr::null_mut();
        let mut options = [ERROR_LOG_BUFFER, ERROR_LOG_BUFFER_SIZE_BYTES];
        // The size is an `unsigned int` handed in the place of its pointer; a room larger than that is said smaller.
        let room = log.len().min(c_uint::MAX as usize);
        let mut values: [*mut c_void; 2] = [
            log.as_mut_ptr().cast(),
            std::ptr::without_provenance_mut(room),
        ];
        // SAFETY: the image is what cuModuleLoadDataEx reads: a cubin, which names its own size, or PTX text that
        // `Module::new` ended with a NUL after checking it holds no other. The two options are in `options` and
        // their two values in `values`, one for one; the driver writes at most `room` bytes of log into `log`,
        // which is that long or longer and lives beyond the call.
        let status = unsafe {
            (self.calls.module_load)(
                &mut loaded,
                image.as_ptr().cast(),
                options.len() as c_uint,
                options.as_mut_ptr(),
                values.as_mut_ptr(),
            )
        };
        self.told("cuModuleLoadDataEx", status)?;
        Ok(loaded)
    }

    fn module_end(&self, module: Handle) {
        // SAFETY: `module` came from `module` above; called once, by the drop of the `Loaded` that holds it.
        let _ = unsafe { (self.calls.module_unload)(module) };
    }

    /// The function of that name in a loaded module with the size of each of its parameters, or `None` when the
    /// module holds no such name.
    fn function(
        &self,
        module: Handle,
        name: &CStr,
    ) -> Result<Option<(Handle, Vec<usize>)>, Refusal> {
        let mut function: Handle = std::ptr::null_mut();
        // SAFETY: `module` is a loaded module, `name` a NUL-terminated string, the out pointer a live local.
        let status = unsafe { (self.calls.module_function)(&mut function, module, name.as_ptr()) };
        if status == NOT_FOUND {
            return Ok(None);
        }
        self.told("cuModuleGetFunction", status)?;
        let mut count = 0usize;
        // SAFETY: `function` was just handed out by the driver; the out pointer is a live local.
        self.told("cuFuncGetParamCount", unsafe {
            (self.calls.parameter_count)(function, &mut count)
        })?;
        let mut sizes = Vec::with_capacity(count);
        for index in 0..count {
            let (mut offset, mut size) = (0usize, 0usize);
            // SAFETY: `index` is below the count the driver gave; the out pointers are live locals.
            self.told("cuFuncGetParamInfo", unsafe {
                (self.calls.parameter_info)(function, index, &mut offset, &mut size)
            })?;
            sizes.push(size);
        }
        Ok(Some((function, sizes)))
    }

    /// Asks for a launch. `words` are the arguments, one for each parameter of the function, each of the size the
    /// driver reported for it (`Function::launch` checked both).
    fn launch(
        &self,
        function: Handle,
        shape: Shape,
        stream: Handle,
        words: &mut [Word],
    ) -> Result<(), Refusal> {
        let mut places: Vec<*mut c_void> = words.iter_mut().map(Word::place).collect();
        let [grid_x, grid_y, grid_z] = shape.grid;
        let [block_x, block_y, block_z] = shape.block;
        // SAFETY: the driver reads one pointer for each parameter of the function and, behind it, as many bytes as
        // the parameter has; `places` holds that many pointers to live words of those sizes. `function` and
        // `stream` are held by the caller's `Function` and `Stream`. The arguments are copied before the call
        // returns.
        let status = unsafe {
            (self.calls.launch)(
                function,
                grid_x,
                grid_y,
                grid_z,
                block_x,
                block_y,
                block_z,
                shape.shared_bytes,
                stream,
                places.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        self.told("cuLaunchKernel", status)
    }
}

/// An opened card: the library, the device and its primary context, released when the last holder goes.
struct Opened {
    library: Library,
    device: c_int,
    context: Handle,
    arch: Arch,
}

impl Opened {
    /// The library, with this card's context made current: every use of the driver starts here.
    fn here(&self) -> Result<&Library, Refusal> {
        self.library.current(self.context)?;
        Ok(&self.library)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Ok(library) = self.here() {
            let _ = library.settle();
        }
        self.library.release(self.device);
    }
}

/// A card and the context the crate works in. Streams, buffers and loaded modules keep it open.
pub struct Card {
    opened: Rc<Opened>,
}

impl Card {
    /// Opens the card of that index through the driver library of this machine.
    ///
    /// On a machine with no driver library this is [`Refusal::NoDriver`].
    pub fn open(index: u32) -> Result<Card, Refusal> {
        Card::open_with(DRIVER_LIBRARY, index)
    }

    /// Opens the card of that index through the driver library of that name (a file name the loader looks up, or
    /// a path).
    pub fn open_with(library: &str, index: u32) -> Result<Card, Refusal> {
        let library = Library::load(library)?;
        let ordinal = c_int::try_from(index).map_err(|_| Refusal::Size {
            why: "no card has that index",
        })?;
        let (device, arch, context) = library.card(ordinal)?;
        let opened = Opened {
            library,
            device,
            context,
            arch,
        };
        opened.here()?;
        Ok(Card {
            opened: Rc::new(opened),
        })
    }

    /// The card's compute capability.
    pub fn arch(&self) -> Arch {
        self.opened.arch
    }

    /// A stream: launches asked on one stream run in the order they were asked.
    pub fn stream(&self) -> Result<Stream, Refusal> {
        let stream = self.opened.here()?.stream()?;
        Ok(Stream {
            opened: Rc::clone(&self.opened),
            stream,
        })
    }

    /// Device memory for `len` elements, with whatever the memory held.
    pub fn buffer<T: Plain>(&self, len: usize) -> Result<Buffer<T>, Refusal> {
        let bytes = len
            .checked_mul(size_of::<T>())
            .filter(|bytes| *bytes > 0)
            .ok_or(Refusal::Size {
                why: "a device buffer holds at least one element",
            })?;
        let address = self.opened.here()?.allocate(bytes)?;
        Ok(Buffer {
            opened: Rc::clone(&self.opened),
            address,
            len,
            of: PhantomData,
        })
    }

    /// Device memory holding a copy of `host`.
    pub fn buffer_of<T: Plain>(&self, host: &[T]) -> Result<Buffer<T>, Refusal> {
        let mut buffer = self.buffer(host.len())?;
        buffer.write(host)?;
        Ok(buffer)
    }

    /// Loads a built module. One built for another arch than this card's is refused before the driver is asked.
    /// One the driver refuses is answered with the driver's own error log ([`Refusal::Load`]).
    pub fn load(&self, module: &Module) -> Result<Loaded, Refusal> {
        module.fits(self.arch())?;
        let library = self.opened.here()?;
        let loaded = module.load_with_log(|image, log| library.module(image, log))?;
        Ok(Loaded {
            opened: Rc::clone(&self.opened),
            module: loaded,
        })
    }
}

/// A stream of a card.
pub struct Stream {
    opened: Rc<Opened>,
    stream: Handle,
}

impl Stream {
    /// Waits until everything asked on this stream is done. An error of a launch shows here.
    pub fn wait(&self) -> Result<(), Refusal> {
        self.opened.here()?.stream_wait(self.stream)
    }

    /// Room for `count` marks in what this stream is asked ([`Marks`]), none of them set yet.
    pub fn marks(&self, count: usize) -> Result<Marks<'_>, Refusal> {
        let library = self.opened.here()?;
        let mut marks = Marks {
            stream: self,
            events: Vec::with_capacity(count),
            set: 0,
        };
        for _ in 0..count {
            marks.events.push(library.event()?);
        }
        Ok(marks)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Ok(library) = self.opened.here() {
            let _ = library.stream_wait(self.stream);
            library.stream_end(self.stream);
        }
    }
}

/// Marks in the order of what ONE stream is asked, each an event of the card (`CUevent`): the card stamps a mark
/// with its own clock when it has done everything the stream was asked before the mark. So from one mark to the
/// next lies the card's time for what the stream was asked between the two. Whatever else is at work on the card
/// meanwhile is in that time too: the driver gives no time of one launch, only the time between two events.
///
/// A mark is asked for its time only when it was set, and only after its stream is done: the driver's two errors
/// of an event's time (never recorded, not ready) are not reached.
pub struct Marks<'s> {
    stream: &'s Stream,
    events: Vec<Handle>,
    /// How many marks are set: the first `set` of the events, in the stream's order.
    set: usize,
}

impl Marks<'_> {
    /// Sets the next mark, after everything its stream was asked so far. As a launch, it returns when the mark is
    /// asked, not when the card comes to it. Refused when every mark is set.
    pub fn set(&mut self) -> Result<(), Refusal> {
        let Some(event) = self.events.get(self.set) else {
            return Err(Refusal::Size {
                why: "more marks than their stream was given room for",
            });
        };
        let library = self.stream.opened.here()?;
        library.event_record(*event, self.stream.stream)?;
        self.set += 1;
        Ok(())
    }

    /// Waits until the stream is done, then says the card's own time from each mark set to the next, in
    /// milliseconds: one number fewer than marks set. The driver states a resolution of about half a microsecond.
    pub fn apart(&self) -> Result<Vec<f32>, Refusal> {
        self.stream.wait()?;
        let library = self.stream.opened.here()?;
        self.events[..self.set]
            .windows(2)
            .map(|pair| library.event_apart(pair[0], pair[1]))
            .collect()
    }
}

impl Drop for Marks<'_> {
    fn drop(&mut self) {
        if let Ok(library) = self.stream.opened.here() {
            for event in &self.events {
                library.event_end(*event);
            }
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// What a device buffer holds: a plain number, every bit pattern of which is a value.
pub trait Plain: Copy + sealed::Sealed + 'static {}

macro_rules! plain {
    ($($number:ty),*) => {
        $(
            impl sealed::Sealed for $number {}
            impl Plain for $number {}
        )*
    };
}
plain!(u8, u16, u32, u64, i8, i16, i32, i64, f32, f64);

/// Memory on the card for a fixed number of elements, freed when it drops (after the card has done what it was
/// asked).
pub struct Buffer<T: Plain> {
    opened: Rc<Opened>,
    address: Address,
    len: usize,
    of: PhantomData<T>,
}

impl<T: Plain> Buffer<T> {
    /// The number of elements.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Never: a buffer holds at least one element.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Copies `host` into the buffer, after the card has done what it was asked. `host` has the buffer's length.
    pub fn write(&mut self, host: &[T]) -> Result<(), Refusal> {
        if host.len() != self.len {
            return Err(Refusal::Size {
                why: "a host slice of another length than the buffer",
            });
        }
        let library = self.opened.here()?;
        library.settle()?;
        library.to_device(self.address, host)
    }

    /// Copies the buffer to the host, after the card has done what it was asked.
    pub fn read(&self) -> Result<Vec<T>, Refusal> {
        let library = self.opened.here()?;
        library.settle()?;
        library.to_host(self.address, self.len)
    }

    /// The buffer as a kernel takes a slice: its start, then its number of elements.
    pub fn slice(&self) -> [Arg<'_>; 2] {
        [self.start(), Arg::u64(self.len as u64)]
    }

    /// A part of the buffer as a kernel takes a slice: the start of element `first`, then `len` elements. A part
    /// that reaches beyond the buffer is refused.
    pub fn part(&self, first: usize, len: usize) -> Result<[Arg<'_>; 2], Refusal> {
        if first.checked_add(len).is_none_or(|end| end > self.len) {
            return Err(Refusal::Size {
                why: "a part that reaches beyond its buffer",
            });
        }
        let start = Arg {
            word: Word::U64(self.address + (first * size_of::<T>()) as u64),
            card: Some(self.opened.as_ref()),
        };
        Ok([start, Arg::u64(len as u64)])
    }

    /// The buffer as a kernel takes a pointer: its start alone.
    pub fn start(&self) -> Arg<'_> {
        Arg {
            word: Word::U64(self.address),
            card: Some(self.opened.as_ref()),
        }
    }
}

impl<T: Plain> Drop for Buffer<T> {
    fn drop(&mut self) {
        if let Ok(library) = self.opened.here() {
            let _ = library.settle();
            library.free(self.address);
        }
    }
}

/// One argument of a launch as the driver reads it.
#[derive(Clone, Copy)]
enum Word {
    U32(u32),
    I32(i32),
    F32(f32),
    U64(u64),
}

impl Word {
    fn size(&self) -> usize {
        match self {
            Word::U32(_) | Word::I32(_) | Word::F32(_) => 4,
            Word::U64(_) => 8,
        }
    }

    fn place(&mut self) -> *mut c_void {
        match self {
            Word::U32(word) => std::ptr::from_mut(word).cast(),
            Word::I32(word) => std::ptr::from_mut(word).cast(),
            Word::F32(word) => std::ptr::from_mut(word).cast(),
            Word::U64(word) => std::ptr::from_mut(word).cast(),
        }
    }
}

/// One argument of a launch: a number, or a buffer's start (which keeps the buffer borrowed).
#[derive(Clone, Copy)]
pub struct Arg<'a> {
    word: Word,
    /// The card a buffer's start belongs to: the launch is refused on another. Borrowing it keeps the buffer.
    card: Option<&'a Opened>,
}

impl Arg<'static> {
    pub fn u32(number: u32) -> Arg<'static> {
        Arg {
            word: Word::U32(number),
            card: None,
        }
    }

    pub fn i32(number: i32) -> Arg<'static> {
        Arg {
            word: Word::I32(number),
            card: None,
        }
    }

    pub fn f32(number: f32) -> Arg<'static> {
        Arg {
            word: Word::F32(number),
            card: None,
        }
    }

    pub fn u64(number: u64) -> Arg<'static> {
        Arg {
            word: Word::U64(number),
            card: None,
        }
    }
}

/// The shape of a launch: blocks in the grid, threads in a block, bytes of dynamic shared memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub grid: [u32; 3],
    pub block: [u32; 3],
    pub shared_bytes: u32,
}

/// A module loaded on a card, unloaded when it drops.
pub struct Loaded {
    opened: Rc<Opened>,
    module: Handle,
}

impl Loaded {
    /// The function of that name, with the sizes of its parameters as the driver reports them.
    pub fn function(&self, name: &str) -> Result<Function<'_>, Refusal> {
        let missing = || Refusal::NoEntry {
            name: name.to_owned(),
        };
        let c_name = CString::new(name).map_err(|_| missing())?;
        let (function, sizes) = self
            .opened
            .here()?
            .function(self.module, &c_name)?
            .ok_or_else(missing)?;
        Ok(Function {
            loaded: self,
            function,
            sizes,
        })
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        if let Ok(library) = self.opened.here() {
            let _ = library.settle();
            library.module_end(self.module);
        }
    }
}

/// A function of a loaded module.
pub struct Function<'m> {
    loaded: &'m Loaded,
    function: Handle,
    sizes: Vec<usize>,
}

impl Function<'_> {
    /// The size in bytes of each parameter, in order.
    pub fn parameter_sizes(&self) -> &[usize] {
        &self.sizes
    }

    /// Asks the card to run the function in that shape with those arguments, on that stream. It returns when the
    /// launch is asked, not when it is done: [`Stream::wait`] waits.
    ///
    /// Refused before the driver is asked: arguments of another count or of other sizes than the function's
    /// parameters, and a stream or a buffer of another card.
    pub fn launch(&self, stream: &Stream, shape: Shape, args: &[Arg<'_>]) -> Result<(), Refusal> {
        let card: &Opened = &self.loaded.opened;
        if !std::ptr::eq(&*stream.opened, card) {
            return Err(Refusal::Arguments {
                why: String::from("the stream is of another card"),
            });
        }
        if args
            .iter()
            .any(|arg| arg.card.is_some_and(|of| !std::ptr::eq(of, card)))
        {
            return Err(Refusal::Arguments {
                why: String::from("a buffer is of another card"),
            });
        }
        let handed: Vec<usize> = args.iter().map(|arg| arg.word.size()).collect();
        if handed != self.sizes {
            return Err(Refusal::Arguments {
                why: format!(
                    "the function takes parameters of {:?} bytes, the arguments have {:?}",
                    self.sizes, handed
                ),
            });
        }
        let mut words: Vec<Word> = args.iter().map(|arg| arg.word).collect();
        self.loaded
            .opened
            .here()?
            .launch(self.function, shape, stream.stream, &mut words)
    }
}
