//! Direct Apple Neural Engine runtime using private `AppleNeuralEngine.framework` classes.
//!
//! The private compiler looks under `NSTemporaryDirectory()/<hexStringIdentifier>`
//! for MIL and weights on a cache miss. Keep that directory alive through load.
//! See `inputs/harness/ane_mil_runtime.m` for the framework call sequence.

use std::ffi::{CStr, c_void};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::OnceLock;
use std::time::Instant;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2_foundation::{
    NSArray, NSData, NSDataReadingOptions, NSDictionary, NSError, NSNumber, NSPropertyListFormat,
    NSPropertyListSerialization, NSString,
};
use objc2_io_surface::{
    IOSurface, IOSurfaceLockOptions, IOSurfacePropertyKeyBytesPerElement,
    IOSurfacePropertyKeyBytesPerRow, IOSurfacePropertyKeyHeight, IOSurfacePropertyKeyWidth,
};

use crate::FixedShapeRuntime;
use crate::ane::attributes::{AneModelAttributes, parse_ane_attributes};
use crate::ane::layout::SurfaceLayout;
use crate::ane::limits::{AneDirectConfig, acquire_process_compile_slot};
use crate::error::{Error, ErrorCode};
use crate::mil::{MilFunction, rewrite_mil_for_ane};
use crate::objc_util::{format_ns_error, run_objc};
use crate::types::{
    BackendKind, DType, FunctionSpec, LoadReport, Port, TensorMut, TensorView, validate_inputs,
    validate_outputs,
};

const ANE_FRAMEWORK_PATH: &CStr =
    c"/System/Library/PrivateFrameworks/AppleNeuralEngine.framework/AppleNeuralEngine";
const WEIGHT_DICT_KEY: &str = "@model_path/weights/weight.bin";

unsafe extern "C" {
    fn NSTemporaryDirectory() -> *mut NSString;
}

struct AneClasses {
    descriptor: &'static AnyClass,
    in_memory_model: &'static AnyClass,
    io_surface_object: &'static AnyClass,
    request: &'static AnyClass,
    sel_model_with_mil: Sel,
    sel_in_memory_model_with_desc: Sel,
    sel_hex_id: Sel,
    sel_compiled_exists: Sel,
    sel_compile: Sel,
    sel_load: Sel,
    sel_model: Sel,
    sel_model_attributes: Sel,
    sel_object_with_surface: Sel,
    sel_request_with_inputs: Sel,
    sel_evaluate: Sel,
    sel_unload: Sel,
}

static ANE_CLASSES: OnceLock<Result<AneClasses, Error>> = OnceLock::new();

fn ane_classes() -> Result<&'static AneClasses, Error> {
    ANE_CLASSES
        .get_or_init(load_ane_classes)
        .as_ref()
        .map_err(Clone::clone)
}

fn load_ane_classes() -> Result<AneClasses, Error> {
    // SAFETY: ANE_FRAMEWORK_PATH is a valid static NUL-terminated C string.
    let handle = unsafe { libc::dlopen(ANE_FRAMEWORK_PATH.as_ptr(), libc::RTLD_NOW) };
    if handle.is_null() {
        // SAFETY: dlerror returns NULL or a NUL-terminated error message.
        let detail = unsafe {
            let err_ptr = libc::dlerror();
            if err_ptr.is_null() {
                "dlopen returned NULL".to_owned()
            } else {
                CStr::from_ptr(err_ptr).to_string_lossy().into_owned()
            }
        };
        return Err(Error::new(
            ErrorCode::FrameworkUnavailable,
            format!("failed to dlopen AppleNeuralEngine.framework: {detail}"),
        ));
    }

    let descriptor = req_class(c"_ANEInMemoryModelDescriptor")?;
    let in_memory_model = req_class(c"_ANEInMemoryModel")?;
    let io_surface_object = req_class(c"_ANEIOSurfaceObject")?;
    let request = req_class(c"_ANERequest")?;

    Ok(AneClasses {
        descriptor,
        in_memory_model,
        io_surface_object,
        request,
        sel_model_with_mil: require_selector(
            descriptor.metaclass(),
            c"modelWithMILText:weights:optionsPlist:",
        )?,
        sel_in_memory_model_with_desc: require_selector(
            in_memory_model.metaclass(),
            c"inMemoryModelWithDescriptor:",
        )?,
        sel_hex_id: require_selector(in_memory_model, c"hexStringIdentifier")?,
        sel_compiled_exists: require_selector(in_memory_model, c"compiledModelExists")?,
        sel_compile: require_selector(in_memory_model, c"compileWithQoS:options:error:")?,
        sel_load: require_selector(in_memory_model, c"loadWithQoS:options:error:")?,
        sel_model: require_selector(in_memory_model, c"model")?,
        sel_model_attributes: Sel::register(c"modelAttributes"),
        sel_object_with_surface: require_selector(
            io_surface_object.metaclass(),
            c"objectWithIOSurface:",
        )?,
        sel_request_with_inputs: require_selector(
            request.metaclass(),
            c"requestWithInputs:inputIndices:outputs:outputIndices:weightsBuffer:perfStats:procedureIndex:",
        )?,
        sel_evaluate: require_selector(in_memory_model, c"evaluateWithQoS:options:request:error:")?,
        sel_unload: require_selector(in_memory_model, c"unloadWithQoS:error:")?,
    })
}

fn req_class(name: &CStr) -> Result<&'static AnyClass, Error> {
    AnyClass::get(name).ok_or_else(|| {
        Error::new(
            ErrorCode::PrivateClassMissing,
            format!("private ANE class {} not found", name.to_string_lossy()),
        )
    })
}

fn require_selector(class: &AnyClass, method: &CStr) -> Result<Sel, Error> {
    let selector = Sel::register(method);
    if class.responds_to(selector) {
        return Ok(selector);
    }
    let sign = if class.is_metaclass() { '+' } else { '-' };
    let name = class.name().to_string_lossy();
    Err(Error::new(
        ErrorCode::PrivateClassMissing,
        format!("{sign}[{name} {}] not found", method.to_string_lossy()),
    ))
}

struct StagingGuard {
    dir: PathBuf,
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Unloads a loaded `_ANEInMemoryModel` if setup fails before [`AneDirectRuntime`] takes ownership.
struct UnloadGuard {
    inmem: Option<Retained<AnyObject>>,
    qos: u32,
    sel_unload: Sel,
}

impl UnloadGuard {
    fn disarm(&mut self) -> Option<Retained<AnyObject>> {
        self.inmem.take()
    }
}

impl Drop for UnloadGuard {
    fn drop(&mut self) {
        if let Some(inmem) = self.inmem.take() {
            let _ = run_objc(|| {
                let _ = msg_unload(&inmem, self.sel_unload, self.qos);
                Ok(())
            });
        }
    }
}

struct SurfaceLockGuard<'a> {
    surface: &'a IOSurface,
    options: IOSurfaceLockOptions,
}

impl<'a> SurfaceLockGuard<'a> {
    fn lock(surface: &'a IOSurface, options: IOSurfaceLockOptions) -> Result<Self, Error> {
        let status = surface.lockWithOptions_seed(options, ptr::null_mut());
        if status != 0 {
            return Err(Error::new(
                ErrorCode::SurfaceAllocation,
                format!("IOSurface lockWithOptions failed with status {status}"),
            ));
        }
        Ok(Self { surface, options })
    }

    fn base(&self) -> *mut u8 {
        self.surface.baseAddress().as_ptr().cast()
    }
}

impl Drop for SurfaceLockGuard<'_> {
    fn drop(&mut self) {
        let _ = self
            .surface
            .unlockWithOptions_seed(self.options, ptr::null_mut());
    }
}

struct AnePort {
    spec_index: usize,
    promoted_from_i32: bool,
    layout: SurfaceLayout,
    surface: Retained<IOSurface>,
}

impl AnePort {
    fn write(&mut self, view: TensorView<'_>) -> Result<(), Error> {
        let guard = SurfaceLockGuard::lock(&self.surface, IOSurfaceLockOptions::empty())?;
        // SAFETY: allocate_surface checked and initialized exactly total_bytes. This port
        // has exclusive host access while locked, before the request is submitted.
        let dst = unsafe { std::slice::from_raw_parts_mut(guard.base(), self.layout.total_bytes) };
        if self.promoted_from_i32 {
            let TensorView::I32(values) = view else {
                return Err(Error::new(
                    ErrorCode::InvalidInput,
                    format!("promoted int32 input expects i32, got {}", view.dtype()),
                ));
            };
            self.layout.write_i32_as_f32_to_surface(values, dst)
        } else {
            self.layout.write_dense_to_surface(view.as_bytes(), dst)
        }
    }

    fn read(&self, dst: &mut [u8]) -> Result<(), Error> {
        let guard = SurfaceLockGuard::lock(&self.surface, IOSurfaceLockOptions::ReadOnly)?;
        // SAFETY: allocate_surface checked and initialized exactly total_bytes. Evaluation
        // has completed and the read lock covers the copy into the caller's buffer.
        let src = unsafe { std::slice::from_raw_parts(guard.base(), self.layout.total_bytes) };
        self.layout.read_surface_to_dense(src, dst)
    }
}

struct RequestPorts {
    ports: Vec<AnePort>,
    objects: Retained<NSArray<AnyObject>>,
    indices: Retained<NSArray<NSNumber>>,
}

struct AneProcedure {
    inputs: Vec<AnePort>,
    outputs: Vec<AnePort>,
    request: Retained<AnyObject>,
}

impl AneProcedure {
    fn bind(
        mil: &MilFunction,
        attrs: &AneModelAttributes,
        classes: &AneClasses,
    ) -> Result<(FunctionSpec, Self), Error> {
        let mut spec = mil.to_function_spec();
        spec.inputs.sort_by(|a, b| a.name.cmp(&b.name));
        spec.outputs.sort_by(|a, b| a.name.cmp(&b.name));
        let name = &mil.name;
        let procedure = attrs.procedure(name).ok_or_else(|| {
            Error::new(
                ErrorCode::AttributeParse,
                format!("function {name:?} missing from ANE NetworkStatusList"),
            )
        })?;
        let ports = |side| match side {
            Port::Input => &procedure.inputs,
            Port::Output => &procedure.outputs,
        };
        for side in [Port::Input, Port::Output] {
            let expected = side.specs(&spec).len();
            let actual = ports(side).len();
            if actual != expected {
                let kind = side.label();
                return Err(Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!(
                        "function {name:?} {kind} count mismatch: MIL {expected}, ANE {actual}"
                    ),
                ));
            }
        }

        // The request uses ANE declaration order. Caller tensors use the sorted MIL signature.
        let bind = |side: Port| -> Result<RequestPorts, Error> {
            let kind = side.label();
            let tensors = side.specs(&spec);
            let mut buffers = Vec::with_capacity(tensors.len());
            let mut objects = Vec::with_capacity(tensors.len());
            let mut indices = Vec::with_capacity(tensors.len());
            for port in ports(side) {
                let logical = &port.logical_name;
                let Some(index) = tensors.iter().position(|tensor| &tensor.name == logical) else {
                    return Err(Error::new(
                        ErrorCode::UnsupportedLayout,
                        format!("ANE {kind} {logical:?} of {name:?} not found in MIL signature"),
                    ));
                };
                let tensor = &tensors[index];
                let promoted =
                    matches!(side, Port::Input) && mil.promoted_int32_inputs.contains(logical);
                let expected = if promoted { DType::F32 } else { tensor.dtype };
                let layout = &port.layout;
                if layout.dtype != expected {
                    return Err(Error::new(
                        ErrorCode::UnsupportedLayout,
                        format!(
                            "{kind} {logical:?} of {name:?} expects ANE dtype {expected}, got {}",
                            layout.dtype
                        ),
                    ));
                }
                if !layout.matches_logical_shape(&tensor.shape) {
                    return Err(Error::new(
                        ErrorCode::UnsupportedLayout,
                        format!(
                            "{kind} {logical:?} of {name:?} shape {:?} incompatible with ANE ({}, {}, {}, {})",
                            tensor.shape,
                            layout.batches,
                            layout.channels,
                            layout.height,
                            layout.width
                        ),
                    ));
                }
                let surface = allocate_surface(layout.total_bytes)?;
                let object = msg_io_surface_object(
                    classes.io_surface_object,
                    classes.sel_object_with_surface,
                    &surface,
                )
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::RequestFailed,
                        format!(
                            "_ANEIOSurfaceObject::objectWithIOSurface: returned nil for {kind} {:?}",
                            port.symbol
                        ),
                    )
                })?;
                objects.push(object);
                indices.push(NSNumber::new_u32(port.symbol_index));
                buffers.push(AnePort {
                    spec_index: index,
                    promoted_from_i32: promoted,
                    layout: layout.clone(),
                    surface,
                });
            }
            Ok(RequestPorts {
                ports: buffers,
                objects: NSArray::from_retained_slice(&objects),
                indices: NSArray::from_retained_slice(&indices),
            })
        };
        let inputs = bind(Port::Input)?;
        let outputs = bind(Port::Output)?;
        let request = msg_request_with_inputs(
            classes.request,
            classes.sel_request_with_inputs,
            &inputs.objects,
            &inputs.indices,
            &outputs.objects,
            &outputs.indices,
            &NSNumber::new_u32(procedure.procedure_id),
        )
        .ok_or_else(|| {
            Error::new(
                ErrorCode::RequestFailed,
                format!("_ANERequest creation returned nil for {name:?}"),
            )
        })?;
        Ok((
            spec,
            Self {
                inputs: inputs.ports,
                outputs: outputs.ports,
                request,
            },
        ))
    }
}

/// Fixed-shape runtime backed directly by Apple's private `AppleNeuralEngine.framework`.
///
/// Neither `Send` nor `Sync`: the `_ANEInMemoryModel`, `_ANERequest`s, and `IOSurface`s stay
/// on the thread that opened them.
pub struct AneDirectRuntime {
    functions: Vec<FunctionSpec>,
    // Field drop order after `Drop::drop` unloads `inmem`:
    // `procedures` (requests and IOSurfaces) drop before `empty_options` and `inmem`.
    procedures: Vec<AneProcedure>,
    empty_options: Retained<NSDictionary<NSString, AnyObject>>,
    inmem: Retained<AnyObject>,
    qos: u32,
    classes: &'static AneClasses,
    load_report: LoadReport,
    _not_send_sync: PhantomData<*const ()>,
}

impl AneDirectRuntime {
    /// Opens a compiled Core ML model package (`<name>.mlmodelc`) directly on the Neural Engine.
    pub fn open(model_dir: &Path, config: &AneDirectConfig) -> Result<Self, Error> {
        let mil_path = model_dir.join("model.mil");
        let mil_source = std::fs::read_to_string(&mil_path).map_err(|err| {
            Error::new(
                ErrorCode::Io,
                format!("cannot read {}: {err}", mil_path.display()),
            )
        })?;
        let rewritten = rewrite_mil_for_ane(&mil_source)?;
        let mil_text = rewritten.text;
        let mil_functions = rewritten.functions;

        let weight_path = model_dir.join("weights").join("weight.bin");
        // The descriptor keeps its NSData for the life of the model. Mapping the file
        // avoids retaining a second copy on the heap (850 MB for the 0.6B embedder).
        let weights_file = if weight_path.is_file() {
            Some(weight_path.as_path())
        } else if mil_text.contains(WEIGHT_DICT_KEY) {
            return Err(Error::new(
                ErrorCode::Io,
                format!(
                    "MIL references weights but {} does not exist",
                    weight_path.display()
                ),
            ));
        } else {
            None
        };

        let classes = ane_classes()?;
        let qos = config.qos;
        let max_compiles = config.max_compiles_per_process;

        run_objc(|| {
            let mil_data = NSData::from_vec(mil_text.into_bytes());
            let weights_dict: Retained<NSDictionary<NSString, AnyObject>> = if let Some(path) =
                weights_file
            {
                let ns_path = NSString::from_str(&path.to_string_lossy());
                let w_data = NSData::dataWithContentsOfFile_options_error(
                    &ns_path,
                    NSDataReadingOptions::MappedIfSafe,
                )
                .map_err(|err| {
                    Error::new(
                        ErrorCode::Io,
                        format!("cannot map {}: {}", path.display(), format_ns_error(&err)),
                    )
                })?;
                let k_offset = NSString::from_str("offset");
                let k_data = NSString::from_str("data");
                let k_path = NSString::from_str(WEIGHT_DICT_KEY);
                let zero = NSNumber::new_u64(0);
                let entry: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
                    &[&*k_offset, &*k_data],
                    &[zero.as_ref(), w_data.as_ref()],
                );
                NSDictionary::from_slices(&[&*k_path], &[entry.as_ref()])
            } else {
                NSDictionary::new()
            };

            let desc = msg_model_with_mil(
                classes.descriptor,
                classes.sel_model_with_mil,
                &mil_data,
                &weights_dict,
            )
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::DescriptorFailed,
                    "modelWithMILText:weights:optionsPlist: returned nil",
                )
            })?;

            let inmem = msg_in_memory_model_with_desc(
                classes.in_memory_model,
                classes.sel_in_memory_model_with_desc,
                &desc,
            )
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::DescriptorFailed,
                    "inMemoryModelWithDescriptor: returned nil",
                )
            })?;

            let hex_ns = msg_hex_identifier(&inmem, classes.sel_hex_id).ok_or_else(|| {
                Error::new(
                    ErrorCode::DescriptorFailed,
                    "hexStringIdentifier returned nil",
                )
            })?;
            let hex_id = hex_ns.to_string();
            validate_hex_identifier(&hex_id)?;

            let cached = msg_compiled_model_exists(&inmem, classes.sel_compiled_exists);
            let empty_options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();

            let (compile_ms, staging_guard) = if cached {
                (0.0, None)
            } else {
                acquire_process_compile_slot(max_compiles)?;
                let guard = StagingGuard {
                    dir: ns_temporary_directory().join(&hex_id),
                };
                stage_files(&guard.dir, &mil_data, weights_file)?;

                let t0 = Instant::now();
                msg_compile_or_load(&inmem, classes.sel_compile, qos, &empty_options).map_err(
                    |detail| {
                        Error::new(
                            ErrorCode::CompileFailed,
                            format!("ANE compile failed: {detail}"),
                        )
                    },
                )?;
                (t0.elapsed().as_secs_f64() * 1000.0, Some(guard))
            };

            let t_load = Instant::now();
            let load_res = msg_compile_or_load(&inmem, classes.sel_load, qos, &empty_options);
            let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
            drop(staging_guard);
            load_res.map_err(|detail| {
                Error::new(ErrorCode::LoadFailed, format!("ANE load failed: {detail}"))
            })?;

            let mut unload_guard = UnloadGuard {
                inmem: Some(inmem),
                qos,
                sel_unload: classes.sel_unload,
            };
            let inmem_ref = unload_guard
                .inmem
                .as_ref()
                .ok_or_else(|| Error::new(ErrorCode::LoadFailed, "missing loaded model handle"))?;

            let model_obj = msg_model(inmem_ref, classes.sel_model).ok_or_else(|| {
                Error::new(
                    ErrorCode::AttributeParse,
                    "-[_ANEInMemoryModel model] returned nil",
                )
            })?;
            if !model_obj.class().responds_to(classes.sel_model_attributes) {
                return Err(Error::new(
                    ErrorCode::PrivateClassMissing,
                    "-[_ANEModel modelAttributes] selector missing",
                ));
            }
            let attrs_obj = msg_model_attributes(&model_obj, classes.sel_model_attributes)
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::AttributeParse,
                        "-[_ANEModel modelAttributes] returned nil",
                    )
                })?;

            // SAFETY: `attrs_obj` is the property-list NSDictionary returned by `modelAttributes`.
            let plist_data = unsafe {
                NSPropertyListSerialization::dataWithPropertyList_format_options_error(
                    &attrs_obj,
                    NSPropertyListFormat::BinaryFormat_v1_0,
                    0,
                )
            }
            .map_err(|err| {
                Error::new(
                    ErrorCode::AttributeParse,
                    format!(
                        "serializing modelAttributes failed: {}",
                        format_ns_error(&err)
                    ),
                )
            })?;
            let attrs = parse_ane_attributes(&plist_data.to_vec())?;

            let mut functions = Vec::with_capacity(mil_functions.len());
            let mut procedures = Vec::with_capacity(mil_functions.len());

            for function in &mil_functions {
                let (spec, procedure) = AneProcedure::bind(function, &attrs, classes)?;
                functions.push(spec);
                procedures.push(procedure);
            }

            let inmem = unload_guard
                .disarm()
                .ok_or_else(|| Error::new(ErrorCode::LoadFailed, "missing loaded model handle"))?;

            Ok(Self {
                functions,
                procedures,
                empty_options,
                inmem,
                qos,
                classes,
                load_report: LoadReport {
                    compile_ms,
                    load_ms,
                    cached: Some(cached),
                },
                _not_send_sync: PhantomData,
            })
        })
    }
}

impl FixedShapeRuntime for AneDirectRuntime {
    fn backend(&self) -> BackendKind {
        BackendKind::AneDirect
    }

    fn load_report(&self) -> LoadReport {
        self.load_report
    }

    fn functions(&self) -> &[FunctionSpec] {
        &self.functions
    }

    fn run(
        &mut self,
        function: &str,
        inputs: &[(&str, TensorView<'_>)],
        outputs: &mut [(&str, TensorMut<'_>)],
    ) -> Result<(), Error> {
        let Some(func_idx) = self.functions.iter().position(|f| f.name == function) else {
            return Err(Error::new(
                ErrorCode::UnknownFunction,
                format!("unknown function {function:?}"),
            ));
        };
        let in_order = validate_inputs(&self.functions[func_idx], inputs)?;
        let out_spec_indices = validate_outputs(&self.functions[func_idx], outputs)?;
        let proc = &mut self.procedures[func_idx];

        run_objc(|| {
            for port in &mut proc.inputs {
                port.write(inputs[in_order[port.spec_index]].1)?;
            }

            msg_evaluate(
                &self.inmem,
                self.classes.sel_evaluate,
                self.qos,
                &self.empty_options,
                &proc.request,
            )
            .map_err(|detail| {
                Error::new(
                    ErrorCode::EvaluateFailed,
                    format!("ANE evaluate failed for {function:?}: {detail}"),
                )
            })?;

            for (caller_out_idx, &spec_idx) in out_spec_indices.iter().enumerate() {
                let port = proc
                    .outputs
                    .iter()
                    .find(|p| p.spec_index == spec_idx)
                    .ok_or_else(|| {
                        Error::new(
                            ErrorCode::InvalidOutput,
                            format!("missing ANE output port for index {spec_idx}"),
                        )
                    })?;
                port.read(outputs[caller_out_idx].1.as_bytes_mut())?;
            }

            Ok(())
        })
    }
}

impl Drop for AneDirectRuntime {
    fn drop(&mut self) {
        let _ = run_objc(|| {
            let _ = msg_unload(&self.inmem, self.classes.sel_unload, self.qos);
            Ok(())
        });
    }
}

fn ns_temporary_directory() -> PathBuf {
    // SAFETY: `NSTemporaryDirectory` is a standard Foundation C function returning an
    // autoreleased `NSString *`; we run inside an autorelease pool and retain it immediately.
    let dir = unsafe { Retained::retain_autoreleased(NSTemporaryDirectory()) };
    dir.map(|s| PathBuf::from(s.to_string()))
        .unwrap_or_else(std::env::temp_dir)
}

fn validate_hex_identifier(id: &str) -> Result<(), Error> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains('\0')
        || id == "."
        || id == ".."
    {
        return Err(Error::new(
            ErrorCode::DescriptorFailed,
            format!("unexpected hexStringIdentifier {id:?}"),
        ));
    }
    Ok(())
}

fn stage_files(
    staging_dir: &Path,
    mil_data: &NSData,
    weight_src: Option<&Path>,
) -> Result<(), Error> {
    std::fs::create_dir_all(staging_dir.join("weights")).map_err(|err| {
        Error::new(
            ErrorCode::Io,
            format!(
                "failed to create staging directory {}: {err}",
                staging_dir.display()
            ),
        )
    })?;
    // SAFETY: `mil_data` is an immutable `NSData` created by this thread from owned bytes;
    // nothing mutates it while the slice is borrowed for `std::fs::write`.
    let mil_bytes = unsafe { mil_data.as_bytes_unchecked() };
    std::fs::write(staging_dir.join("model.mil"), mil_bytes)
        .map_err(|err| Error::new(ErrorCode::Io, format!("failed to stage model.mil: {err}")))?;
    if let Some(src) = weight_src {
        std::fs::copy(src, staging_dir.join("weights").join("weight.bin")).map_err(|err| {
            Error::new(
                ErrorCode::Io,
                format!("failed to stage weights/weight.bin: {err}"),
            )
        })?;
    }
    Ok(())
}

fn allocate_surface(byte_count: usize) -> Result<Retained<IOSurface>, Error> {
    if byte_count == 0 || byte_count > isize::MAX as usize {
        return Err(Error::new(
            ErrorCode::SurfaceAllocation,
            format!("invalid IOSurface size {byte_count}"),
        ));
    }
    let count = NSNumber::new_usize(byte_count);
    let one = NSNumber::new_usize(1);
    // SAFETY: Reading Foundation/IOSurface extern static property key pointers.
    let keys = unsafe {
        [
            IOSurfacePropertyKeyWidth,
            IOSurfacePropertyKeyHeight,
            IOSurfacePropertyKeyBytesPerElement,
            IOSurfacePropertyKeyBytesPerRow,
        ]
    };
    let props: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
        &keys,
        &[count.as_ref(), one.as_ref(), one.as_ref(), count.as_ref()],
    );
    let surface = IOSurface::initWithProperties(IOSurface::alloc(), &props).ok_or_else(|| {
        Error::new(
            ErrorCode::SurfaceAllocation,
            format!("IOSurface::initWithProperties returned nil for {byte_count} bytes"),
        )
    })?;
    let alloc_size = usize::try_from(surface.allocationSize()).unwrap_or(0);
    if alloc_size < byte_count {
        return Err(Error::new(
            ErrorCode::SurfaceAllocation,
            format!("IOSurface allocationSize ({alloc_size}) < required ({byte_count})"),
        ));
    }
    {
        let guard = SurfaceLockGuard::lock(&surface, IOSurfaceLockOptions::empty())?;
        // SAFETY: the fresh surface is write-locked and has at least byte_count bytes.
        // Initialize padding too, before exposing the allocation as a byte slice.
        unsafe { guard.base().write_bytes(0, byte_count) };
    }
    Ok(surface)
}

// Objective-C exceptions can unwind through these calls.

fn msg_model_with_mil(
    cls: &'static AnyClass,
    sel: Sel,
    mil: &NSData,
    weights: &NSDictionary<NSString, AnyObject>,
) -> Option<Retained<AnyObject>> {
    // SAFETY: Class and selector were checked via `responds_to`; ABI matches
    // `+[_ANEInMemoryModelDescriptor modelWithMILText:weights:optionsPlist:]` -> autoreleased `id`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            *const AnyObject,
            *const AnyObject,
            *const AnyObject,
        ) -> *mut AnyObject = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(
            ptr::from_ref(cls).cast::<AnyObject>(),
            sel,
            ptr::from_ref(mil).cast::<AnyObject>(),
            ptr::from_ref(weights).cast::<AnyObject>(),
            ptr::null(),
        );
        Retained::retain_autoreleased(raw)
    }
}

fn msg_in_memory_model_with_desc(
    cls: &'static AnyClass,
    sel: Sel,
    desc: &AnyObject,
) -> Option<Retained<AnyObject>> {
    // SAFETY: Class and selector were checked via `responds_to`; ABI matches
    // `+[_ANEInMemoryModel inMemoryModelWithDescriptor:]` -> autoreleased `id`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            *const AnyObject,
        ) -> *mut AnyObject = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(
            ptr::from_ref(cls).cast::<AnyObject>(),
            sel,
            ptr::from_ref(desc),
        );
        Retained::retain_autoreleased(raw)
    }
}

fn msg_hex_identifier(inmem: &AnyObject, sel: Sel) -> Option<Retained<NSString>> {
    // SAFETY: Selector was checked via `responds_to`; ABI matches
    // `-[_ANEInMemoryModel hexStringIdentifier]` -> autoreleased `NSString *`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> *mut NSString =
            std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(ptr::from_ref(inmem), sel);
        Retained::retain_autoreleased(raw)
    }
}

fn msg_compiled_model_exists(inmem: &AnyObject, sel: Sel) -> bool {
    // SAFETY: Selector was checked via `responds_to`; ABI matches
    // `-[_ANEInMemoryModel compiledModelExists]` -> `BOOL`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> Bool =
            std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        send(ptr::from_ref(inmem), sel).as_bool()
    }
}

fn msg_compile_or_load(
    inmem: &AnyObject,
    sel: Sel,
    qos: u32,
    options: &NSDictionary<NSString, AnyObject>,
) -> Result<(), String> {
    let mut err: *mut NSError = ptr::null_mut();
    // SAFETY: Selector was checked via `responds_to`; ABI matches
    // `-[_ANEInMemoryModel (compile|load)WithQoS:options:error:]` -> `BOOL`.
    let ok = unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            u32,
            *const AnyObject,
            *mut *mut NSError,
        ) -> Bool = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        send(
            ptr::from_ref(inmem),
            sel,
            qos,
            ptr::from_ref(options).cast::<AnyObject>(),
            &raw mut err,
        )
    };
    if ok.as_bool() {
        Ok(())
    } else {
        // SAFETY: On failure Objective-C sets `err` to NULL or an autoreleased `NSError *`.
        let detail = unsafe { Retained::retain(err) }
            .map(|e| format_ns_error(&e))
            .unwrap_or_else(|| "no NSError returned".to_owned());
        Err(detail)
    }
}

fn msg_model(inmem: &AnyObject, sel: Sel) -> Option<Retained<AnyObject>> {
    // SAFETY: Selector was checked via `responds_to`; ABI matches
    // `-[_ANEInMemoryModel model]` -> autoreleased `id`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> *mut AnyObject =
            std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(ptr::from_ref(inmem), sel);
        Retained::retain_autoreleased(raw)
    }
}

fn msg_model_attributes(model: &AnyObject, sel: Sel) -> Option<Retained<AnyObject>> {
    // SAFETY: Selector was checked via `model.class().responds_to`; ABI matches
    // `-[_ANEModel modelAttributes]` -> autoreleased `NSDictionary *`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> *mut AnyObject =
            std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(ptr::from_ref(model), sel);
        Retained::retain_autoreleased(raw)
    }
}

fn msg_io_surface_object(
    cls: &'static AnyClass,
    sel: Sel,
    surface: &IOSurface,
) -> Option<Retained<AnyObject>> {
    // SAFETY: Class and selector were checked via `responds_to`; `IOSurface` is toll-free
    // bridged to `IOSurfaceRef`, matching `+[_ANEIOSurfaceObject objectWithIOSurface:]`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            *const c_void,
        ) -> *mut AnyObject = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(
            ptr::from_ref(cls).cast::<AnyObject>(),
            sel,
            ptr::from_ref(surface).cast::<c_void>(),
        );
        Retained::retain_autoreleased(raw)
    }
}

fn msg_request_with_inputs(
    cls: &'static AnyClass,
    sel: Sel,
    inputs: &NSArray<AnyObject>,
    input_indices: &NSArray<NSNumber>,
    outputs: &NSArray<AnyObject>,
    output_indices: &NSArray<NSNumber>,
    proc_id: &NSNumber,
) -> Option<Retained<AnyObject>> {
    // SAFETY: Class and selector were checked via `responds_to`; ABI matches the 7-argument
    // `+[_ANERequest requestWithInputs:inputIndices:outputs:outputIndices:weightsBuffer:perfStats:procedureIndex:]`.
    unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            *const AnyObject,
            *const AnyObject,
            *const AnyObject,
            *const AnyObject,
            *const AnyObject,
            *const AnyObject,
            *const AnyObject,
        ) -> *mut AnyObject = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        let raw = send(
            ptr::from_ref(cls).cast::<AnyObject>(),
            sel,
            ptr::from_ref(inputs).cast::<AnyObject>(),
            ptr::from_ref(input_indices).cast::<AnyObject>(),
            ptr::from_ref(outputs).cast::<AnyObject>(),
            ptr::from_ref(output_indices).cast::<AnyObject>(),
            ptr::null(),
            ptr::null(),
            ptr::from_ref(proc_id).cast::<AnyObject>(),
        );
        Retained::retain_autoreleased(raw)
    }
}

fn msg_evaluate(
    inmem: &AnyObject,
    sel: Sel,
    qos: u32,
    options: &NSDictionary<NSString, AnyObject>,
    request: &AnyObject,
) -> Result<(), String> {
    let mut err: *mut NSError = ptr::null_mut();
    // SAFETY: Selector was checked via `responds_to`; ABI matches
    // `-[_ANEInMemoryModel evaluateWithQoS:options:request:error:]` -> `BOOL`.
    let ok = unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            u32,
            *const AnyObject,
            *const AnyObject,
            *mut *mut NSError,
        ) -> Bool = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        send(
            ptr::from_ref(inmem),
            sel,
            qos,
            ptr::from_ref(options).cast::<AnyObject>(),
            ptr::from_ref(request),
            &raw mut err,
        )
    };
    if ok.as_bool() {
        Ok(())
    } else {
        // SAFETY: On failure Objective-C sets `err` to NULL or an autoreleased `NSError *`.
        let detail = unsafe { Retained::retain(err) }
            .map(|e| format_ns_error(&e))
            .unwrap_or_else(|| "no NSError returned".to_owned());
        Err(detail)
    }
}

fn msg_unload(inmem: &AnyObject, sel: Sel, qos: u32) -> Result<(), String> {
    let mut err: *mut NSError = ptr::null_mut();
    // SAFETY: Selector was checked via `responds_to`; ABI matches
    // `-[_ANEInMemoryModel unloadWithQoS:error:]` -> `BOOL`.
    let ok = unsafe {
        let send: unsafe extern "C-unwind" fn(
            *const AnyObject,
            Sel,
            u32,
            *mut *mut NSError,
        ) -> Bool = std::mem::transmute(objc2::ffi::objc_msgSend as *const ());
        send(ptr::from_ref(inmem), sel, qos, &raw mut err)
    };
    if ok.as_bool() {
        Ok(())
    } else {
        // SAFETY: On failure Objective-C sets `err` to NULL or an autoreleased `NSError *`.
        let detail = unsafe { Retained::retain(err) }
            .map(|e| format_ns_error(&e))
            .unwrap_or_else(|| "no NSError returned".to_owned());
        Err(detail)
    }
}
