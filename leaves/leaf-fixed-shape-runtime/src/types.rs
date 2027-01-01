//! Core types for fixed-shape runtimes: backends, tensor specs, dense buffers, and load reports.

use std::fmt;

use half::f16;

use crate::error::{Error, ErrorCode};

/// Which backend is serving a [`crate::FixedShapeRuntime`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// Direct execution through private `AppleNeuralEngine.framework`.
    AneDirect,
    /// Core ML (`MLModel`, CPU + Neural Engine).
    CoreMl,
    /// Caller-supplied fallback runtime (for example, Candle on CPU or Metal).
    Native,
}

impl BackendKind {
    /// Stable short identifier for logs and reports.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AneDirect => "ane-direct",
            Self::CoreMl => "coreml",
            Self::Native => "native",
        }
    }
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Element type of a model input or output tensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DType {
    F32,
    F16,
    I32,
    I16,
    U16,
    I8,
    U8,
}

impl DType {
    /// Size of one element in bytes.
    pub const fn byte_size(self) -> usize {
        match self {
            Self::F32 | Self::I32 => 4,
            Self::F16 | Self::I16 | Self::U16 => 2,
            Self::I8 | Self::U8 => 1,
        }
    }

    /// Parses a MIL scalar type name (`fp32`, `fp16`, `int32`, ...).
    pub fn from_mil_name(name: &str) -> Option<Self> {
        match name {
            "fp32" => Some(Self::F32),
            "fp16" => Some(Self::F16),
            "int32" => Some(Self::I32),
            "int16" => Some(Self::I16),
            "uint16" => Some(Self::U16),
            "int8" => Some(Self::I8),
            "uint8" => Some(Self::U8),
            _ => None,
        }
    }

    /// Parses an ANE attribute `Type` string (`Float32`, `Float16`, `Int32`, ...).
    pub fn from_ane_type(name: &str) -> Option<Self> {
        match name {
            "Float32" => Some(Self::F32),
            "Float16" => Some(Self::F16),
            "Int32" => Some(Self::I32),
            "Int16" => Some(Self::I16),
            "UInt16" => Some(Self::U16),
            "Int8" => Some(Self::I8),
            "UInt8" => Some(Self::U8),
            _ => None,
        }
    }

    /// Short canonical name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::F32 => "f32",
            Self::F16 => "f16",
            Self::I32 => "i32",
            Self::I16 => "i16",
            Self::U16 => "u16",
            Self::I8 => "i8",
            Self::U8 => "u8",
        }
    }
}

impl fmt::Display for DType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Specification of one input or output tensor of a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TensorSpec {
    pub name: String,
    pub dtype: DType,
    pub shape: Vec<usize>,
}

impl TensorSpec {
    /// Creates a new tensor specification.
    pub fn new(name: impl Into<String>, dtype: DType, shape: Vec<usize>) -> Self {
        Self {
            name: name.into(),
            dtype,
            shape,
        }
    }

    /// Total number of elements, or `None` on overflow or empty/zero dimension.
    pub fn element_count(&self) -> Option<usize> {
        if self.shape.is_empty() {
            return None;
        }
        let mut total: usize = 1;
        for &dim in &self.shape {
            if dim == 0 {
                return None;
            }
            total = total.checked_mul(dim)?;
        }
        Some(total)
    }

    /// Total dense byte length, or `None` on overflow or invalid shape.
    pub fn byte_len(&self) -> Option<usize> {
        self.element_count()?.checked_mul(self.dtype.byte_size())
    }
}

/// Specification of one fixed-shape function offered by a runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSpec {
    pub name: String,
    pub inputs: Vec<TensorSpec>,
    pub outputs: Vec<TensorSpec>,
}

impl FunctionSpec {
    /// Finds an input specification by name.
    pub fn input(&self, name: &str) -> Option<&TensorSpec> {
        self.inputs.iter().find(|spec| spec.name == name)
    }

    /// Finds an output specification by name.
    pub fn output(&self, name: &str) -> Option<&TensorSpec> {
        self.outputs.iter().find(|spec| spec.name == name)
    }
}

/// Timing and cache report produced when a backend opens a model.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadReport {
    /// Time spent compiling the model in milliseconds (`0.0` when cached or not separately measurable).
    pub compile_ms: f64,
    /// Time spent loading the compiled model in milliseconds.
    pub load_ms: f64,
    /// Whether the backend reused an existing compiled artifact (`None` when the backend does not expose cache state).
    pub cached: Option<bool>,
}

/// Immutable borrowed dense row-major host tensor buffer.
#[derive(Clone, Copy, Debug)]
pub enum TensorView<'a> {
    F32(&'a [f32]),
    F16(&'a [f16]),
    I32(&'a [i32]),
    I16(&'a [i16]),
    U16(&'a [u16]),
    I8(&'a [i8]),
    U8(&'a [u8]),
}

impl<'a> TensorView<'a> {
    /// Element type of this view.
    pub const fn dtype(&self) -> DType {
        match self {
            Self::F32(_) => DType::F32,
            Self::F16(_) => DType::F16,
            Self::I32(_) => DType::I32,
            Self::I16(_) => DType::I16,
            Self::U16(_) => DType::U16,
            Self::I8(_) => DType::I8,
            Self::U8(_) => DType::U8,
        }
    }

    /// Number of elements in this view.
    pub const fn len(&self) -> usize {
        match self {
            Self::F32(s) => s.len(),
            Self::F16(s) => s.len(),
            Self::I32(s) => s.len(),
            Self::I16(s) => s.len(),
            Self::U16(s) => s.len(),
            Self::I8(s) => s.len(),
            Self::U8(s) => s.len(),
        }
    }

    /// Whether this view has zero elements.
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Raw native-endian byte representation of this contiguous buffer.
    pub fn as_bytes(&self) -> &'a [u8] {
        fn parts<T>(values: &[T]) -> (*const u8, usize) {
            (values.as_ptr().cast(), size_of_val(values))
        }
        let (ptr, len) = match *self {
            Self::F32(s) => parts(s),
            Self::F16(s) => parts(s),
            Self::I32(s) => parts(s),
            Self::I16(s) => parts(s),
            Self::U16(s) => parts(s),
            Self::I8(s) => parts(s),
            Self::U8(s) => return s,
        };
        // SAFETY: These scalars (including f16, transparent over u16) have no padding.
        // The byte count comes from the same slice, borrowed for 'a. u8 has alignment 1.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }
}

/// Mutable borrowed dense row-major host tensor buffer.
#[derive(Debug)]
pub enum TensorMut<'a> {
    F32(&'a mut [f32]),
    F16(&'a mut [f16]),
    I32(&'a mut [i32]),
    I16(&'a mut [i16]),
    U16(&'a mut [u16]),
    I8(&'a mut [i8]),
    U8(&'a mut [u8]),
}

impl<'a> TensorMut<'a> {
    /// Element type of this buffer.
    pub const fn dtype(&self) -> DType {
        match self {
            Self::F32(_) => DType::F32,
            Self::F16(_) => DType::F16,
            Self::I32(_) => DType::I32,
            Self::I16(_) => DType::I16,
            Self::U16(_) => DType::U16,
            Self::I8(_) => DType::I8,
            Self::U8(_) => DType::U8,
        }
    }

    /// Number of elements in this buffer.
    pub const fn len(&self) -> usize {
        match self {
            Self::F32(s) => s.len(),
            Self::F16(s) => s.len(),
            Self::I32(s) => s.len(),
            Self::I16(s) => s.len(),
            Self::U16(s) => s.len(),
            Self::I8(s) => s.len(),
            Self::U8(s) => s.len(),
        }
    }

    /// Whether this buffer has zero elements.
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Mutable raw native-endian byte view of this contiguous buffer.
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        fn parts<T>(values: &mut [T]) -> (*mut u8, usize) {
            let len = size_of_val(values);
            (values.as_mut_ptr().cast(), len)
        }
        let (ptr, len) = match self {
            Self::F32(s) => parts(s),
            Self::F16(s) => parts(s),
            Self::I32(s) => parts(s),
            Self::I16(s) => parts(s),
            Self::U16(s) => parts(s),
            Self::I8(s) => parts(s),
            Self::U8(s) => return s,
        };
        // SAFETY: Every bit pattern is valid for these padding-free scalars, including
        // f16 (transparent over u16). The view retains exclusive access to exactly
        // the original slice's bytes for this borrow. u8 has alignment 1.
        unsafe { std::slice::from_raw_parts_mut(ptr, len) }
    }
}

/// Owned dense row-major host tensor buffer.
#[derive(Clone, Debug, PartialEq)]
pub enum TensorBuf {
    F32(Vec<f32>),
    F16(Vec<f16>),
    I32(Vec<i32>),
    I16(Vec<i16>),
    U16(Vec<u16>),
    I8(Vec<i8>),
    U8(Vec<u8>),
}

impl TensorBuf {
    /// Allocates a zero-filled buffer matching `spec`.
    pub fn zeros(spec: &TensorSpec) -> Result<Self, Error> {
        let count = spec.element_count().ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("invalid shape {:?} for tensor {:?}", spec.shape, spec.name),
            )
        })?;
        Ok(Self::zeros_with_dtype(spec.dtype, count))
    }

    /// Allocates a zero-filled buffer of `count` elements of `dtype`.
    pub fn zeros_with_dtype(dtype: DType, count: usize) -> Self {
        match dtype {
            DType::F32 => Self::F32(vec![0.0; count]),
            DType::F16 => Self::F16(vec![f16::ZERO; count]),
            DType::I32 => Self::I32(vec![0; count]),
            DType::I16 => Self::I16(vec![0; count]),
            DType::U16 => Self::U16(vec![0; count]),
            DType::I8 => Self::I8(vec![0; count]),
            DType::U8 => Self::U8(vec![0; count]),
        }
    }

    /// Constructs a float16 buffer from raw IEEE 754 binary16 bit patterns.
    pub fn from_f16_bits(bits: Vec<u16>) -> Self {
        Self::F16(bits.into_iter().map(f16::from_bits).collect())
    }

    /// Element type of this buffer.
    pub const fn dtype(&self) -> DType {
        match self {
            Self::F32(_) => DType::F32,
            Self::F16(_) => DType::F16,
            Self::I32(_) => DType::I32,
            Self::I16(_) => DType::I16,
            Self::U16(_) => DType::U16,
            Self::I8(_) => DType::I8,
            Self::U8(_) => DType::U8,
        }
    }

    /// Number of elements in this buffer.
    pub fn len(&self) -> usize {
        self.as_view().len()
    }

    /// Whether this buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Borrows this buffer as a [`TensorView`].
    pub fn as_view(&self) -> TensorView<'_> {
        match self {
            Self::F32(v) => TensorView::F32(v),
            Self::F16(v) => TensorView::F16(v),
            Self::I32(v) => TensorView::I32(v),
            Self::I16(v) => TensorView::I16(v),
            Self::U16(v) => TensorView::U16(v),
            Self::I8(v) => TensorView::I8(v),
            Self::U8(v) => TensorView::U8(v),
        }
    }

    /// Mutably borrows this buffer as a [`TensorMut`].
    pub fn as_mut(&mut self) -> TensorMut<'_> {
        match self {
            Self::F32(v) => TensorMut::F32(v),
            Self::F16(v) => TensorMut::F16(v),
            Self::I32(v) => TensorMut::I32(v),
            Self::I16(v) => TensorMut::I16(v),
            Self::U16(v) => TensorMut::U16(v),
            Self::I8(v) => TensorMut::I8(v),
            Self::U8(v) => TensorMut::U8(v),
        }
    }

    /// Returns `true` if every element is finite (integers are always finite).
    pub fn all_finite(&self) -> bool {
        match self {
            Self::F32(v) => v.iter().all(|x| x.is_finite()),
            Self::F16(v) => v.iter().all(|x| x.is_finite()),
            Self::I32(_) | Self::I16(_) | Self::U16(_) | Self::I8(_) | Self::U8(_) => true,
        }
    }

    /// Widens every element to `f64` for comparison metrics.
    pub fn to_f64_vec(&self) -> Vec<f64> {
        (0..self.len()).map(|i| self.value_at(i)).collect()
    }

    pub(crate) fn value_at(&self, i: usize) -> f64 {
        match self {
            Self::F32(v) => f64::from(v[i]),
            Self::F16(v) => f64::from(v[i].to_f32()),
            Self::I32(v) => f64::from(v[i]),
            Self::I16(v) => f64::from(v[i]),
            Self::U16(v) => f64::from(v[i]),
            Self::I8(v) => f64::from(v[i]),
            Self::U8(v) => f64::from(v[i]),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Port {
    Input,
    Output,
}

impl Port {
    pub(crate) fn specs(self, function: &FunctionSpec) -> &[TensorSpec] {
        match self {
            Self::Input => &function.inputs,
            Self::Output => &function.outputs,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
        }
    }

    pub(crate) fn invalid(self) -> ErrorCode {
        match self {
            Self::Input => ErrorCode::InvalidInput,
            Self::Output => ErrorCode::InvalidOutput,
        }
    }
}

impl FunctionSpec {
    fn validate_tensor(
        &self,
        port: Port,
        name: &str,
        dtype: DType,
        len: usize,
        seen: impl FnOnce(usize) -> bool,
    ) -> Result<usize, Error> {
        let declarations = port.specs(self);
        let kind = port.label();
        let code = port.invalid();
        let invalid = |issue: &str| {
            Error::new(
                code,
                format!("{issue} {kind} {name:?} for function {:?}", self.name),
            )
        };
        let pos = declarations
            .iter()
            .position(|spec| spec.name == name)
            .ok_or_else(|| invalid("unknown"))?;
        if seen(pos) {
            return Err(invalid("duplicate"));
        }
        let expected = &declarations[pos];
        if dtype != expected.dtype {
            return Err(Error::new(
                code,
                format!(
                    "{kind} {name:?} of {:?} expects {}, got {dtype}",
                    self.name, expected.dtype
                ),
            ));
        }
        let expected_len = expected.element_count().ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("invalid declared shape for {kind} {name:?}"),
            )
        })?;
        if len != expected_len {
            return Err(Error::new(
                code,
                format!(
                    "{kind} {name:?} of {:?} expects {expected_len} elements ({:?}), got {len}",
                    self.name, expected.shape
                ),
            ));
        }
        Ok(pos)
    }
}

/// Inputs are required exactly once. Return caller indices in declaration order.
pub fn validate_inputs(
    spec: &FunctionSpec,
    inputs: &[(&str, TensorView<'_>)],
) -> Result<Vec<usize>, Error> {
    let mut order = vec![None; spec.inputs.len()];
    for (index, &(name, view)) in inputs.iter().enumerate() {
        let pos = spec.validate_tensor(Port::Input, name, view.dtype(), view.len(), |i| {
            order[i].is_some()
        })?;
        order[pos] = Some(index);
    }
    order
        .into_iter()
        .zip(&spec.inputs)
        .map(|(index, input)| {
            index.ok_or_else(|| {
                Error::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "missing input {:?} for function {:?}",
                        input.name, spec.name
                    ),
                )
            })
        })
        .collect()
}

/// Outputs may be omitted. Return declaration indices in the caller's order.
pub fn validate_outputs(
    spec: &FunctionSpec,
    outputs: &[(&str, TensorMut<'_>)],
) -> Result<Vec<usize>, Error> {
    let mut seen = vec![false; spec.outputs.len()];
    outputs
        .iter()
        .map(|(name, buf)| {
            let pos =
                spec.validate_tensor(Port::Output, name, buf.dtype(), buf.len(), |i| seen[i])?;
            seen[pos] = true;
            Ok(pos)
        })
        .collect()
}
