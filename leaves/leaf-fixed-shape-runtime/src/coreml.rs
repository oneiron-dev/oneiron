//! Core ML fixed-shape runtime (`MLModel` per function, CPU + Neural Engine).
//!
//! Configuration is portable across targets; [`CoreMlRuntime`] is compiled on macOS aarch64.

/// Configuration for the Core ML backend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreMlConfig {
    /// Optional explicit list of function names to load from the `.mlmodelc` package.
    /// When `None`, functions are discovered from `<model_dir>/model.mil` (or a single
    /// default `"main"` function if `model.mil` is absent).
    pub functions: Option<Vec<String>>,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub use macos::CoreMlRuntime;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod macos {
    use std::marker::PhantomData;
    use std::path::Path;
    use std::ptr::NonNull;
    use std::time::Instant;

    use objc2::AnyThread;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, ProtocolObject};
    use objc2_core_ml::{
        MLComputeUnits, MLDictionaryFeatureProvider, MLFeatureDescription, MLFeatureProvider,
        MLFeatureType, MLFeatureValue, MLModel, MLModelConfiguration, MLMultiArray,
        MLMultiArrayDataType,
    };
    use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};

    use crate::FixedShapeRuntime;
    use crate::coreml::CoreMlConfig;
    use crate::error::{Error, ErrorCode};
    use crate::mil::parse_mil_function_names;
    use crate::objc_util::{format_ns_error, run_objc};
    use crate::types::{
        BackendKind, DType, FunctionSpec, LoadReport, TensorMut, TensorSpec, TensorView,
        validate_inputs, validate_outputs,
    };

    /// One heap-allocated, first-major Core ML multi-array whose shape, strides, count, and
    /// buffer alignment were validated once at allocation time.
    struct CheckedMultiArray {
        array: Retained<MLMultiArray>,
        data: NonNull<u8>,
        dtype: DType,
        shape: Vec<usize>,
        byte_len: usize,
    }

    impl CheckedMultiArray {
        fn allocate(spec: &TensorSpec) -> Result<Self, Error> {
            let ml_dtype = to_ml_dtype(spec.dtype)?;
            let expected_elems = spec.element_count().ok_or_else(|| {
                Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("invalid shape {:?} for {:?}", spec.shape, spec.name),
                )
            })?;
            let byte_len = spec.byte_len().ok_or_else(|| {
                Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("byte length overflow for {:?}", spec.name),
                )
            })?;

            let ns_dims: Vec<Retained<NSNumber>> = spec
                .shape
                .iter()
                .copied()
                .map(NSNumber::new_usize)
                .collect();
            let ns_shape = NSArray::from_retained_slice(&ns_dims);
            let fresh = MLMultiArray::alloc();
            // SAFETY: Initializing a freshly allocated `MLMultiArray` with validated dimensions
            // and a supported Core ML data type.
            let array = unsafe {
                MLMultiArray::initWithShape_dataType_error(fresh, &ns_shape, ml_dtype)
            }
            .map_err(|err| {
                Error::new(
                    ErrorCode::RequestFailed,
                    format!(
                        "MLMultiArray allocation failed for {:?}: {}",
                        spec.name,
                        format_ns_error(&err)
                    ),
                )
            })?;

            let data = verify_heap_array(&array, &spec.shape, spec.dtype, expected_elems)?;
            Ok(Self {
                array,
                data,
                dtype: spec.dtype,
                shape: spec.shape.clone(),
                byte_len,
            })
        }

        fn write_bytes(&mut self, src: &[u8]) -> Result<(), Error> {
            if src.len() != self.byte_len {
                return Err(Error::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "Core ML input byte length {} does not match expected {}",
                        src.len(),
                        self.byte_len
                    ),
                ));
            }
            // SAFETY: `self.data` points to `self.byte_len` contiguous bytes inside `self.array`,
            // verified first-major at allocation time; `&mut self` prevents concurrent access.
            unsafe {
                std::ptr::copy_nonoverlapping(src.as_ptr(), self.data.as_ptr(), self.byte_len);
            }
            Ok(())
        }

        fn read_bytes(&self, dst: &mut [u8]) -> Result<(), Error> {
            if dst.len() != self.byte_len {
                return Err(Error::new(
                    ErrorCode::InvalidOutput,
                    format!(
                        "Core ML output byte length {} does not match expected {}",
                        dst.len(),
                        self.byte_len
                    ),
                ));
            }
            // SAFETY: `self.data` points to `self.byte_len` contiguous bytes inside `self.array`,
            // freshly populated by `transferToMultiArray`; `dst` does not overlap `self.array`.
            unsafe {
                std::ptr::copy_nonoverlapping(self.data.as_ptr(), dst.as_mut_ptr(), self.byte_len);
            }
            Ok(())
        }
    }

    struct CoreMlOutputSlot {
        ns_name: Retained<NSString>,
        scratch: CheckedMultiArray,
    }

    struct LoadedFunction {
        model: Retained<MLModel>,
        input_arrays: Vec<CheckedMultiArray>,
        provider: Retained<MLDictionaryFeatureProvider>,
        outputs: Vec<CoreMlOutputSlot>,
    }

    /// Fixed-shape runtime backed by Core ML (`MLModel` per function, CPU + Neural Engine).
    ///
    /// Neither `Send` nor `Sync`: all Core ML objects stay on the thread that loaded them.
    pub struct CoreMlRuntime {
        functions: Vec<FunctionSpec>,
        loaded: Vec<LoadedFunction>,
        load_report: LoadReport,
        _not_send_sync: PhantomData<*const ()>,
    }

    impl CoreMlRuntime {
        /// Opens a compiled `.mlmodelc` directory, loading one `MLModel` per function with
        /// `MLComputeUnits::CPUAndNeuralEngine`.
        pub fn open(model_dir: &Path, config: &CoreMlConfig) -> Result<Self, Error> {
            if !model_dir.is_dir() {
                return Err(Error::new(
                    ErrorCode::Io,
                    format!("model directory does not exist: {}", model_dir.display()),
                ));
            }

            let (func_names, explicit_functions) = match &config.functions {
                Some(names) => {
                    if names.is_empty() {
                        return Err(Error::new(
                            ErrorCode::InvalidInput,
                            "CoreMlConfig.functions must not be empty",
                        ));
                    }
                    (names.clone(), true)
                }
                None => {
                    let mil_path = model_dir.join("model.mil");
                    if mil_path.is_file() {
                        let mil_text = std::fs::read_to_string(&mil_path).map_err(|err| {
                            Error::new(
                                ErrorCode::Io,
                                format!("cannot read {}: {err}", mil_path.display()),
                            )
                        })?;
                        (parse_mil_function_names(&mil_text)?, false)
                    } else {
                        (vec!["main".to_owned()], false)
                    }
                }
            };

            let single_default_main =
                !explicit_functions && func_names.len() == 1 && func_names[0] == "main";

            run_objc(|| {
                let url = NSURL::from_directory_path(model_dir).ok_or_else(|| {
                    Error::new(
                        ErrorCode::Io,
                        format!("cannot construct NSURL for {}", model_dir.display()),
                    )
                })?;

                let mut functions = Vec::with_capacity(func_names.len());
                let mut loaded = Vec::with_capacity(func_names.len());
                let t_total = Instant::now();

                for func_name in &func_names {
                    let model = if single_default_main {
                        load_ml_model(&url, None)
                            .or_else(|_| load_ml_model(&url, Some(func_name)))
                    } else {
                        load_ml_model(&url, Some(func_name))
                    }
                    .map_err(|err| {
                        Error::new(
                            ErrorCode::LoadFailed,
                            format!(
                                "Core ML failed to load function {func_name:?}: {}",
                                format_ns_error(&err)
                            ),
                        )
                    })?;

                    // SAFETY: Reading metadata of an `MLModel` this thread owns.
                    let desc = unsafe { model.modelDescription() };
                    // SAFETY: Reading immutable feature description dictionaries from `desc`.
                    let in_descs = unsafe { desc.inputDescriptionsByName() };
                    // SAFETY: As above.
                    let out_descs = unsafe { desc.outputDescriptionsByName() };

                    let input_specs = parse_feature_specs(&in_descs, func_name, "input")?;
                    let output_specs = parse_feature_specs(&out_descs, func_name, "output")?;

                    let mut input_arrays = Vec::with_capacity(input_specs.len());
                    let mut ns_keys = Vec::with_capacity(input_specs.len());
                    let mut feature_vals: Vec<Retained<AnyObject>> =
                        Vec::with_capacity(input_specs.len());
                    for spec in &input_specs {
                        let checked = CheckedMultiArray::allocate(spec)?;
                        // SAFETY: Wrapping an `MLMultiArray` this thread owns; `MLFeatureValue` retains it.
                        let fv = unsafe { MLFeatureValue::featureValueWithMultiArray(&checked.array) };
                        ns_keys.push(NSString::from_str(&spec.name));
                        feature_vals.push(fv.into());
                        input_arrays.push(checked);
                    }
                    let key_refs: Vec<&NSString> = ns_keys.iter().map(|s| &**s).collect();
                    let dict: Retained<NSDictionary<NSString, AnyObject>> =
                        NSDictionary::from_retained_objects(&key_refs, &feature_vals);
                    let fresh_provider = MLDictionaryFeatureProvider::alloc();
                    // SAFETY: Initializing a fresh feature provider over valid `MLFeatureValue` entries.
                    let provider = unsafe {
                        MLDictionaryFeatureProvider::initWithDictionary_error(
                            fresh_provider,
                            &dict,
                        )
                    }
                    .map_err(|err| {
                        Error::new(
                            ErrorCode::RequestFailed,
                            format!(
                                "Core ML feature provider creation failed for {func_name:?}: {}",
                                format_ns_error(&err)
                            ),
                        )
                    })?;

                    let mut output_slots = Vec::with_capacity(output_specs.len());
                    for spec in &output_specs {
                        output_slots.push(CoreMlOutputSlot {
                            ns_name: NSString::from_str(&spec.name),
                            scratch: CheckedMultiArray::allocate(spec)?,
                        });
                    }

                    functions.push(FunctionSpec {
                        name: func_name.clone(),
                        inputs: input_specs,
                        outputs: output_specs,
                    });
                    loaded.push(LoadedFunction {
                        model,
                        input_arrays,
                        provider,
                        outputs: output_slots,
                    });
                }

                let load_ms = t_total.elapsed().as_secs_f64() * 1000.0;
                Ok(Self {
                    functions,
                    loaded,
                    load_report: LoadReport {
                        compile_ms: 0.0,
                        load_ms,
                        cached: None,
                    },
                    _not_send_sync: PhantomData,
                })
            })
        }
    }

    impl FixedShapeRuntime for CoreMlRuntime {
        fn backend(&self) -> BackendKind {
            BackendKind::CoreMl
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
            let loaded = &mut self.loaded[func_idx];

            run_objc(|| {
                for (spec_idx, &caller_idx) in in_order.iter().enumerate() {
                    loaded.input_arrays[spec_idx].write_bytes(inputs[caller_idx].1.as_bytes())?;
                }

                let input_provider: &ProtocolObject<dyn MLFeatureProvider> =
                    ProtocolObject::from_ref(&*loaded.provider);
                // SAFETY: `loaded.provider` retains all input arrays for the duration of this
                // synchronous prediction on the owning thread.
                let answer = unsafe { loaded.model.predictionFromFeatures_error(input_provider) }
                    .map_err(|err| {
                        Error::new(
                            ErrorCode::EvaluateFailed,
                            format!(
                                "Core ML prediction failed for {function:?}: {}",
                                format_ns_error(&err)
                            ),
                        )
                    })?;

                for (caller_out_idx, &spec_idx) in out_spec_indices.iter().enumerate() {
                    let slot = &loaded.outputs[spec_idx];
                    // SAFETY: Lookup on the prediction output provider owned by this autorelease pool.
                    let value = unsafe { answer.featureValueForName(&slot.ns_name) }.ok_or_else(
                        || {
                            Error::new(
                                ErrorCode::EvaluateFailed,
                                format!(
                                    "Core ML prediction for {function:?} omitted output {:?}",
                                    outputs[caller_out_idx].0
                                ),
                            )
                        },
                    )?;
                    // SAFETY: Reading the multi-array view of `value`.
                    let source = unsafe { value.multiArrayValue() }.ok_or_else(|| {
                        Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "Core ML output {:?} of {function:?} is not a multi-array",
                                outputs[caller_out_idx].0
                            ),
                        )
                    })?;
                    // SAFETY: Reading output array metadata.
                    let (src_dtype, src_shape) = unsafe { (source.dataType(), source.shape()) };
                    let expected_dtype = to_ml_dtype(slot.scratch.dtype)?;
                    if src_dtype != expected_dtype {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "Core ML output {:?} dtype mismatch",
                                outputs[caller_out_idx].0
                            ),
                        ));
                    }
                    let got_shape = ns_sizes(&src_shape).ok_or_else(|| {
                        Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "Core ML output {:?} has negative dimension",
                                outputs[caller_out_idx].0
                            ),
                        )
                    })?;
                    if got_shape != slot.scratch.shape {
                        return Err(Error::new(
                            ErrorCode::UnsupportedLayout,
                            format!(
                                "Core ML output {:?} shape {:?} != expected {:?}",
                                outputs[caller_out_idx].0, got_shape, slot.scratch.shape
                            ),
                        ));
                    }
                    // SAFETY: Both arrays live on this thread and have identical shape and dtype;
                    // Core ML's `transferToMultiArray:` copies strided/IOSurface-backed data into
                    // our contiguous heap scratch array.
                    unsafe { source.transferToMultiArray(&slot.scratch.array) };
                    slot.scratch
                        .read_bytes(outputs[caller_out_idx].1.as_bytes_mut())?;
                }

                Ok(())
            })
        }
    }

    fn load_ml_model(
        url: &NSURL,
        function_name: Option<&str>,
    ) -> Result<Retained<MLModel>, Retained<NSError>> {
        // SAFETY: Fresh `MLModelConfiguration` configured on this thread before loading.
        let configuration = unsafe {
            let cfg = MLModelConfiguration::new();
            cfg.setComputeUnits(MLComputeUnits::CPUAndNeuralEngine);
            if let Some(name) = function_name {
                let ns_name = NSString::from_str(name);
                cfg.setFunctionName(Some(&ns_name));
            }
            cfg
        };
        // SAFETY: `url` points to a validated `.mlmodelc` directory and `configuration` is complete.
        unsafe { MLModel::modelWithContentsOfURL_configuration_error(url, &configuration) }
    }

    fn parse_feature_specs(
        dict: &NSDictionary<NSString, MLFeatureDescription>,
        func_name: &str,
        role: &str,
    ) -> Result<Vec<TensorSpec>, Error> {
        let mut keys: Vec<(String, Retained<NSString>)> = dict
            .allKeys()
            .to_vec()
            .into_iter()
            .map(|k| (k.to_string(), k))
            .collect();
        keys.sort_by(|a, b| a.0.cmp(&b.0));

        let mut specs = Vec::with_capacity(keys.len());
        for (name, ns_key) in keys {
            let feature = dict.objectForKey(&ns_key).ok_or_else(|| {
                Error::new(
                    ErrorCode::AttributeParse,
                    format!("missing {role} feature {name:?} in {func_name:?}"),
                )
            })?;
            // SAFETY: Reading metadata of an `MLFeatureDescription` owned by the loaded model.
            let (kind, constraint) = unsafe { (feature.r#type(), feature.multiArrayConstraint()) };
            if kind != MLFeatureType::MultiArray {
                return Err(Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("Core ML {role} {name:?} of {func_name:?} is not a MultiArray"),
                ));
            }
            let constraint = constraint.ok_or_else(|| {
                Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("Core ML {role} {name:?} of {func_name:?} has no MultiArray constraint"),
                )
            })?;
            // SAFETY: Reading constraint metadata.
            let (ml_dtype, ns_shape) = unsafe { (constraint.dataType(), constraint.shape()) };
            let dtype = from_ml_dtype(ml_dtype).ok_or_else(|| {
                Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("Core ML {role} {name:?} of {func_name:?} has unsupported dtype"),
                )
            })?;
            let shape = ns_sizes(&ns_shape).ok_or_else(|| {
                Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("Core ML {role} {name:?} of {func_name:?} has non-positive dimension"),
                )
            })?;
            if shape.is_empty() || shape.contains(&0) {
                return Err(Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!(
                        "Core ML {role} {name:?} of {func_name:?} has non-fixed shape {shape:?}"
                    ),
                ));
            }
            specs.push(TensorSpec::new(name, dtype, shape));
        }
        Ok(specs)
    }

    #[allow(
        deprecated,
        reason = "heap-allocated MLMultiArray owned by this thread; its buffer pointer needs no access handler"
    )]
    fn verify_heap_array(
        array: &MLMultiArray,
        expected_shape: &[usize],
        dtype: DType,
        expected_elems: usize,
    ) -> Result<NonNull<u8>, Error> {
        let expected_ml_dtype = to_ml_dtype(dtype)?;
        // SAFETY: Reading metadata of an `MLMultiArray` this thread allocated.
        let (got_dtype, got_shape, got_strides, got_count) = unsafe {
            (
                array.dataType(),
                array.shape(),
                array.strides(),
                array.count(),
            )
        };
        let count = usize::try_from(got_count).map_err(|_| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                "Core ML array reported negative element count",
            )
        })?;
        let shape = ns_sizes(&got_shape);
        let strides = ns_sizes(&got_strides);
        let expected_strides = first_major_strides(expected_shape);

        if got_dtype != expected_ml_dtype
            || shape.as_deref() != Some(expected_shape)
            || strides.as_deref() != Some(expected_strides.as_slice())
            || count != expected_elems
        {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "Core ML allocated array layout mismatch: shape {shape:?}, strides {strides:?}, count {count}"
                ),
            ));
        }

        // SAFETY: Address of the array's backing heap buffer, valid while `array` is retained.
        let data = unsafe { array.dataPointer() }.cast::<u8>();
        let align = dtype.byte_size();
        if (data.as_ptr() as usize) % align != 0 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("Core ML array buffer not aligned to {align} bytes for {dtype}"),
            ));
        }
        Ok(data)
    }

    fn first_major_strides(shape: &[usize]) -> Vec<usize> {
        let mut strides = Vec::with_capacity(shape.len());
        let mut stride = 1usize;
        for &dim in shape.iter().rev() {
            strides.push(stride);
            stride *= dim;
        }
        strides.reverse();
        strides
    }

    fn ns_sizes(numbers: &NSArray<NSNumber>) -> Option<Vec<usize>> {
        numbers
            .to_vec()
            .iter()
            .map(|n| usize::try_from(n.as_isize()).ok())
            .collect()
    }

    fn to_ml_dtype(dtype: DType) -> Result<MLMultiArrayDataType, Error> {
        match dtype {
            DType::F32 => Ok(MLMultiArrayDataType::Float32),
            DType::F16 => Ok(MLMultiArrayDataType::Float16),
            DType::I32 => Ok(MLMultiArrayDataType::Int32),
            other => Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("Core ML backend does not support element type {other}"),
            )),
        }
    }

    fn from_ml_dtype(dtype: MLMultiArrayDataType) -> Option<DType> {
        if dtype == MLMultiArrayDataType::Float32 {
            Some(DType::F32)
        } else if dtype == MLMultiArrayDataType::Float16 {
            Some(DType::F16)
        } else if dtype == MLMultiArrayDataType::Int32 {
            Some(DType::I32)
        } else {
            None
        }
    }
}
