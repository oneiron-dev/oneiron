//! Direct Apple Neural Engine runtime using private `AppleNeuralEngine.framework` classes.
//!
//! Compiled only on macOS aarch64 when the `ane-direct` Cargo feature is enabled.
//! Follows the exact call order verified in `inputs/harness/ane_mil_runtime.m`:
//! 1. `dlopen` `AppleNeuralEngine.framework` and check all required private classes/selectors.
//! 2. Rewrite `model.mil` (`int32` inputs cast only to const `"fp16"` -> `fp32`).
//! 3. Create `_ANEInMemoryModelDescriptor` and `_ANEInMemoryModel`.
//! 4. Check `compiledModelExists`; if not cached, check process compile budget, stage
//!    `model.mil` and `weights/weight.bin` under `NSTemporaryDirectory()/<hexStringIdentifier>`,
//!    and call `compileWithQoS:options:error:`.
//! 5. Call `loadWithQoS:options:error:` and remove the staging directory.
//! 6. Read `[model modelAttributes]`, parse `ANEFModelDescription` and `NetworkStatusList`,
//!    validate layouts, resolve per-procedure symbol indices, allocate IOSurfaces, and build
//!    one `_ANERequest` per procedure.
//! 7. Evaluate via `evaluateWithQoS:options:request:error:` with strided host<->IOSurface copies.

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
use crate::ane::attributes::parse_ane_attributes;
use crate::ane::layout::SurfaceLayout;
use crate::ane::limits::{AneDirectConfig, acquire_process_compile_slot};
use crate::error::{Error, ErrorCode};
use crate::mil::rewrite_mil_for_ane;
use crate::objc_util::{format_ns_error, run_objc};
use crate::types::{
    BackendKind, DType, FunctionSpec, LoadReport, TensorMut, TensorView, validate_inputs,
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

    let sel_model_with_mil = req_class_sel(
        descriptor,
        "_ANEInMemoryModelDescriptor",
        c"modelWithMILText:weights:optionsPlist:",
    )?;
    let sel_in_memory_model_with_desc = req_class_sel(
        in_memory_model,
        "_ANEInMemoryModel",
        c"inMemoryModelWithDescriptor:",
    )?;
    let sel_hex_id = req_inst_sel(in_memory_model, "_ANEInMemoryModel", c"hexStringIdentifier")?;
    let sel_compiled_exists = req_inst_sel(
        in_memory_model,
        "_ANEInMemoryModel",
        c"compiledModelExists",
    )?;
    let sel_compile = req_inst_sel(
        in_memory_model,
        "_ANEInMemoryModel",
        c"compileWithQoS:options:error:",
    )?;
    let sel_load = req_inst_sel(
        in_memory_model,
        "_ANEInMemoryModel",
        c"loadWithQoS:options:error:",
    )?;
    let sel_model = req_inst_sel(in_memory_model, "_ANEInMemoryModel", c"model")?;
    let sel_model_attributes = Sel::register(c"modelAttributes");
    let sel_object_with_surface = req_class_sel(
        io_surface_object,
        "_ANEIOSurfaceObject",
        c"objectWithIOSurface:",
    )?;
    let sel_request_with_inputs = req_class_sel(
        request,
        "_ANERequest",
        c"requestWithInputs:inputIndices:outputs:outputIndices:weightsBuffer:perfStats:procedureIndex:",
    )?;
    let sel_evaluate = req_inst_sel(
        in_memory_model,
        "_ANEInMemoryModel",
        c"evaluateWithQoS:options:request:error:",
    )?;
    let sel_unload = req_inst_sel(
        in_memory_model,
        "_ANEInMemoryModel",
        c"unloadWithQoS:error:",
    )?;

    Ok(AneClasses {
        descriptor,
        in_memory_model,
        io_surface_object,
        request,
        sel_model_with_mil,
        sel_in_memory_model_with_desc,
        sel_hex_id,
        sel_compiled_exists,
        sel_compile,
        sel_load,
        sel_model,
        sel_model_attributes,
        sel_object_with_surface,
        sel_request_with_inputs,
        sel_evaluate,
        sel_unload,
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

fn req_class_sel(cls: &'static AnyClass, cls_name: &str, sel_name: &CStr) -> Result<Sel, Error> {
    let sel = Sel::register(sel_name);
    if !cls.metaclass().responds_to(sel) {
        return Err(Error::new(
            ErrorCode::PrivateClassMissing,
            format!("+[{cls_name} {}] not found", sel_name.to_string_lossy()),
        ));
    }
    Ok(sel)
}

fn req_inst_sel(cls: &'static AnyClass, cls_name: &str, sel_name: &CStr) -> Result<Sel, Error> {
    let sel = Sel::register(sel_name);
    if !cls.responds_to(sel) {
        return Err(Error::new(
            ErrorCode::PrivateClassMissing,
            format!("-[{cls_name} {}] not found", sel_name.to_string_lossy()),
        ));
    }
    Ok(sel)
}

/// Removes a temporary staging directory when dropped.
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
    fn lock(surface: &'a IOSurface, read_only: bool) -> Result<Self, Error> {
        let options = if read_only {
            IOSurfaceLockOptions::ReadOnly
        } else {
            IOSurfaceLockOptions::empty()
        };
        let status = surface.lockWithOptions_seed(options, ptr::null_mut());
        if status != 0 {
            return Err(Error::new(
                ErrorCode::SurfaceAllocation,
                format!("IOSurface lockWithOptions failed with status {status}"),
            ));
        }
        Ok(Self { surface, options })
    }

    fn as_slice(&self, len: usize) -> &[u8] {
        let base = self.surface.baseAddress().as_ptr().cast::<u8>();
        // SAFETY: The surface is locked for reading, `len <= surface.allocationSize()` was
        // checked when the surface was allocated, and this runtime is single-threaded (`!Sync`).
        unsafe { std::slice::from_raw_parts(base, len) }
    }

    fn as_slice_mut(&mut self, len: usize) -> &mut [u8] {
        let base = self.surface.baseAddress().as_ptr().cast::<u8>();
        // SAFETY: The surface is locked for writing, `len <= surface.allocationSize()` was
        // checked when the surface was allocated, and `&mut self` guarantees exclusive access.
        unsafe { std::slice::from_raw_parts_mut(base, len) }
    }
}

impl Drop for SurfaceLockGuard<'_> {
    fn drop(&mut self) {
        let _ = self
            .surface
            .unlockWithOptions_seed(self.options, ptr::null_mut());
    }
}

struct AneInputPort {
    spec_index: usize,
    promoted_from_i32: bool,
    layout: SurfaceLayout,
    surface: Retained<IOSurface>,
}

struct AneOutputPort {
    spec_index: usize,
    layout: SurfaceLayout,
    surface: Retained<IOSurface>,
}

struct AneProcedure {
    inputs: Vec<AneInputPort>,
    outputs: Vec<AneOutputPort>,
    request: Retained<AnyObject>,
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
        // The weight file is mapped, not read onto the heap: the descriptor keeps its NSData for the
        // life of the loaded model, and a heap copy stayed resident (850 MB for the 0.6B embedder).
        let weights_file = if weight_path.is_file() {
            Some(weight_path.clone())
        } else if mil_text.contains(WEIGHT_DICT_KEY) {
            return Err(Error::new(
                ErrorCode::Io,
                format!("MIL references weights but {} does not exist", weight_path.display()),
            ));
        } else {
            None
        };

        let classes = ane_classes()?;
        let qos = config.qos;
        let max_compiles = config.max_compiles_per_process;

        run_objc(|| {
            let mil_data = NSData::from_vec(mil_text.into_bytes());
            let weights_dict: Retained<NSDictionary<NSString, AnyObject>> =
                if let Some(path) = &weights_file {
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
                    let entry: Retained<NSDictionary<NSString, AnyObject>> =
                        NSDictionary::from_slices(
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

            let mut staging_guard: Option<StagingGuard> = None;
            let compile_ms = if cached {
                0.0
            } else {
                acquire_process_compile_slot(max_compiles)?;
                let staging_dir = ns_temporary_directory().join(&hex_id);
                let guard = StagingGuard {
                    dir: staging_dir.clone(),
                };
                staging_guard = Some(guard);

                stage_files(
                    &staging_dir,
                    &mil_data,
                    weight_path.is_file().then_some(weight_path.as_path()),
                )?;

                let t0 = Instant::now();
                msg_compile_or_load(&inmem, classes.sel_compile, qos, &empty_options).map_err(
                    |detail| Error::new(ErrorCode::CompileFailed, format!("ANE compile failed: {detail}")),
                )?;
                t0.elapsed().as_secs_f64() * 1000.0
            };

            let t_load = Instant::now();
            let load_res = msg_compile_or_load(&inmem, classes.sel_load, qos, &empty_options);
            let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
            // Remove staging directory immediately after load (whether load succeeded or failed).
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
                Error::new(ErrorCode::AttributeParse, "-[_ANEInMemoryModel model] returned nil")
            })?;
            if !model_obj.class().responds_to(classes.sel_model_attributes) {
                return Err(Error::new(
                    ErrorCode::PrivateClassMissing,
                    "-[_ANEModel modelAttributes] selector missing",
                ));
            }
            let attrs_obj =
                msg_model_attributes(&model_obj, classes.sel_model_attributes).ok_or_else(|| {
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
                    format!("serializing modelAttributes failed: {}", format_ns_error(&err)),
                )
            })?;
            let attrs = parse_ane_attributes(&plist_data.to_vec())?;

            let mut functions = Vec::with_capacity(mil_functions.len());
            let mut procedures = Vec::with_capacity(mil_functions.len());

            for mil_fn in &mil_functions {
                let mut func_spec = mil_fn.to_function_spec();
                func_spec.inputs.sort_by(|a, b| a.name.cmp(&b.name));
                func_spec.outputs.sort_by(|a, b| a.name.cmp(&b.name));

                let ane_proc = attrs.procedure(&mil_fn.name).ok_or_else(|| {
                    Error::new(
                        ErrorCode::AttributeParse,
                        format!("function {:?} missing from ANE NetworkStatusList", mil_fn.name),
                    )
                })?;
                if ane_proc.inputs.len() != func_spec.inputs.len() {
                    return Err(Error::new(
                        ErrorCode::UnsupportedLayout,
                        format!(
                            "function {:?} input count mismatch: MIL {}, ANE {}",
                            mil_fn.name,
                            func_spec.inputs.len(),
                            ane_proc.inputs.len()
                        ),
                    ));
                }
                if ane_proc.outputs.len() != func_spec.outputs.len() {
                    return Err(Error::new(
                        ErrorCode::UnsupportedLayout,
                        format!(
                            "function {:?} output count mismatch: MIL {}, ANE {}",
                            mil_fn.name,
                            func_spec.outputs.len(),
                            ane_proc.outputs.len()
                        ),
                    ));
                }

                let mut proc_inputs = Vec::with_capacity(ane_proc.inputs.len());
                let mut req_in_objs = Vec::with_capacity(ane_proc.inputs.len());
                let mut req_in_indices = Vec::with_capacity(ane_proc.inputs.len());
                for port in &ane_proc.inputs {
                    let Some(spec_index) = func_spec
                        .inputs
                        .iter()
                        .position(|spec| spec.name == port.logical_name)
                    else {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "ANE input {:?} of {:?} not found in MIL signature",
                                port.logical_name, mil_fn.name
                            ),
                        ));
                    };
                    let mil_spec = &func_spec.inputs[spec_index];
                    let promoted = mil_fn
                        .promoted_int32_inputs
                        .iter()
                        .any(|name| name == &port.logical_name);
                    let expected_ane_dtype = if promoted {
                        DType::F32
                    } else {
                        mil_spec.dtype
                    };
                    if port.layout.dtype != expected_ane_dtype {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "input {:?} of {:?} expects ANE dtype {}, got {}",
                                port.logical_name,
                                mil_fn.name,
                                expected_ane_dtype,
                                port.layout.dtype
                            ),
                        ));
                    }
                    if !port.layout.matches_logical_shape(&mil_spec.shape) {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "input {:?} of {:?} shape {:?} incompatible with ANE ({}, {}, {}, {})",
                                port.logical_name,
                                mil_fn.name,
                                mil_spec.shape,
                                port.layout.batches,
                                port.layout.channels,
                                port.layout.height,
                                port.layout.width
                            ),
                        ));
                    }
                    let surface = allocate_surface(port.layout.total_bytes)?;
                    let io_obj = msg_io_surface_object(
                        classes.io_surface_object,
                        classes.sel_object_with_surface,
                        &surface,
                    )
                    .ok_or_else(|| {
                        Error::new(
                            ErrorCode::RequestFailed,
                            format!(
                                "_ANEIOSurfaceObject::objectWithIOSurface: returned nil for input {:?}",
                                port.symbol
                            ),
                        )
                    })?;
                    req_in_objs.push(io_obj);
                    req_in_indices.push(NSNumber::new_u32(port.symbol_index));
                    proc_inputs.push(AneInputPort {
                        spec_index,
                        promoted_from_i32: promoted,
                        layout: port.layout.clone(),
                        surface,
                    });
                }

                let mut proc_outputs = Vec::with_capacity(ane_proc.outputs.len());
                let mut req_out_objs = Vec::with_capacity(ane_proc.outputs.len());
                let mut req_out_indices = Vec::with_capacity(ane_proc.outputs.len());
                for port in &ane_proc.outputs {
                    let Some(spec_index) = func_spec
                        .outputs
                        .iter()
                        .position(|spec| spec.name == port.logical_name)
                    else {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "ANE output {:?} of {:?} not found in MIL signature",
                                port.logical_name, mil_fn.name
                            ),
                        ));
                    };
                    let mil_spec = &func_spec.outputs[spec_index];
                    if port.layout.dtype != mil_spec.dtype {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "output {:?} of {:?} expects ANE dtype {}, got {}",
                                port.logical_name, mil_fn.name, mil_spec.dtype, port.layout.dtype
                            ),
                        ));
                    }
                    if !port.layout.matches_logical_shape(&mil_spec.shape) {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "output {:?} of {:?} shape {:?} incompatible with ANE ({}, {}, {}, {})",
                                port.logical_name,
                                mil_fn.name,
                                mil_spec.shape,
                                port.layout.batches,
                                port.layout.channels,
                                port.layout.height,
                                port.layout.width
                            ),
                        ));
                    }
                    let surface = allocate_surface(port.layout.total_bytes)?;
                    let io_obj = msg_io_surface_object(
                        classes.io_surface_object,
                        classes.sel_object_with_surface,
                        &surface,
                    )
                    .ok_or_else(|| {
                        Error::new(
                            ErrorCode::RequestFailed,
                            format!(
                                "_ANEIOSurfaceObject::objectWithIOSurface: returned nil for output {:?}",
                                port.symbol
                            ),
                        )
                    })?;
                    req_out_objs.push(io_obj);
                    req_out_indices.push(NSNumber::new_u32(port.symbol_index));
                    proc_outputs.push(AneOutputPort {
                        spec_index,
                        layout: port.layout.clone(),
                        surface,
                    });
                }

                let ns_inputs = NSArray::from_retained_slice(&req_in_objs);
                let ns_in_indices = NSArray::from_retained_slice(&req_in_indices);
                let ns_outputs = NSArray::from_retained_slice(&req_out_objs);
                let ns_out_indices = NSArray::from_retained_slice(&req_out_indices);
                let ns_proc_id = NSNumber::new_u32(ane_proc.procedure_id);

                let req = msg_request_with_inputs(
                    classes.request,
                    classes.sel_request_with_inputs,
                    &ns_inputs,
                    &ns_in_indices,
                    &ns_outputs,
                    &ns_out_indices,
                    &ns_proc_id,
                )
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::RequestFailed,
                        format!("_ANERequest creation returned nil for {:?}", mil_fn.name),
                    )
                })?;

                functions.push(func_spec);
                procedures.push(AneProcedure {
                    inputs: proc_inputs,
                    outputs: proc_outputs,
                    request: req,
                });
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
        let proc = &self.procedures[func_idx];

        run_objc(|| {
            for port in &proc.inputs {
                let caller_view = inputs[in_order[port.spec_index]].1;
                let mut guard = SurfaceLockGuard::lock(&port.surface, false)?;
                let dst = guard.as_slice_mut(port.layout.total_bytes);
                if port.promoted_from_i32 {
                    match caller_view {
                        TensorView::I32(vals) => {
                            port.layout.write_i32_as_f32_to_surface(vals, dst)?;
                        }
                        other => {
                            return Err(Error::new(
                                ErrorCode::InvalidInput,
                                format!(
                                    "promoted int32 input expects i32, got {}",
                                    other.dtype()
                                ),
                            ));
                        }
                    }
                } else {
                    port.layout
                        .write_dense_to_surface(caller_view.as_bytes(), dst)?;
                }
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
                let guard = SurfaceLockGuard::lock(&port.surface, true)?;
                let src = guard.as_slice(port.layout.total_bytes);
                port.layout
                    .read_surface_to_dense(src, outputs[caller_out_idx].1.as_bytes_mut())?;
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
    std::fs::write(staging_dir.join("model.mil"), mil_bytes).map_err(|err| {
        Error::new(
            ErrorCode::Io,
            format!("failed to stage model.mil: {err}"),
        )
    })?;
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
    // Zero-initialize so any padding bytes between row_bytes and row_stride are deterministic.
    {
        let mut guard = SurfaceLockGuard::lock(&surface, false)?;
        guard.as_slice_mut(byte_count).fill(0);
    }
    Ok(surface)
}

// --- Focused private objc_msgSend wrappers (aarch64 Apple ABI, "C-unwind" for NSException) ---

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
