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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadReport {
    /// Time spent compiling the model in milliseconds (`0.0` when cached or not separately measurable).
    pub compile_ms: f64,
    /// Time spent loading the compiled model in milliseconds.
    pub load_ms: f64,
    /// Whether the backend reused an existing compiled artifact (`None` when the backend does not expose cache state).
    pub cached: Option<bool>,
}

impl Default for LoadReport {
    fn default() -> Self {
        Self {
            compile_ms: 0.0,
            load_ms: 0.0,
            cached: None,
        }
    }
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
        // SAFETY: All supported scalar types (f32, half::f16 which is repr(transparent) over u16,
        // i32, i16, u16, i8, u8) have no padding bytes or uninitialized bits, and u8 has alignment 1.
        match *self {
            Self::F32(s) => unsafe {
                std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
            },
            Self::F16(s) => unsafe {
                std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
            },
            Self::I32(s) => unsafe {
                std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
            },
            Self::I16(s) => unsafe {
                std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
            },
            Self::U16(s) => unsafe {
                std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
            },
            Self::I8(s) => unsafe {
                std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
            },
            Self::U8(s) => s,
        }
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
        // SAFETY: Every bit pattern is valid for f32, half::f16 (repr(transparent) over u16),
        // i32, i16, u16, i8, and u8; none has padding bytes, and u8 has alignment 1.
        match self {
            Self::F32(s) => unsafe {
                let len = std::mem::size_of_val(&**s);
                std::slice::from_raw_parts_mut(s.as_mut_ptr().cast::<u8>(), len)
            },
            Self::F16(s) => unsafe {
                let len = std::mem::size_of_val(&**s);
                std::slice::from_raw_parts_mut(s.as_mut_ptr().cast::<u8>(), len)
            },
            Self::I32(s) => unsafe {
                let len = std::mem::size_of_val(&**s);
                std::slice::from_raw_parts_mut(s.as_mut_ptr().cast::<u8>(), len)
            },
            Self::I16(s) => unsafe {
                let len = std::mem::size_of_val(&**s);
                std::slice::from_raw_parts_mut(s.as_mut_ptr().cast::<u8>(), len)
            },
            Self::U16(s) => unsafe {
                let len = std::mem::size_of_val(&**s);
                std::slice::from_raw_parts_mut(s.as_mut_ptr().cast::<u8>(), len)
            },
            Self::I8(s) => unsafe {
                let len = std::mem::size_of_val(&**s);
                std::slice::from_raw_parts_mut(s.as_mut_ptr().cast::<u8>(), len)
            },
            Self::U8(s) => &mut **s,
        }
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
        match self {
            Self::F32(v) => v.len(),
            Self::F16(v) => v.len(),
            Self::I32(v) => v.len(),
            Self::I16(v) => v.len(),
            Self::U16(v) => v.len(),
            Self::I8(v) => v.len(),
            Self::U8(v) => v.len(),
        }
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
        match self {
            Self::F32(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Self::F16(v) => v.iter().map(|&x| f64::from(x.to_f32())).collect(),
            Self::I32(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Self::I16(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Self::U16(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Self::I8(v) => v.iter().map(|&x| f64::from(x)).collect(),
            Self::U8(v) => v.iter().map(|&x| f64::from(x)).collect(),
        }
    }
}

/// Validates caller inputs against `spec`: every declared input must be provided once with
/// matching dtype and element count. Returns the index into `inputs` for each declared input.
pub fn validate_inputs(
    spec: &FunctionSpec,
    inputs: &[(&str, TensorView<'_>)],
) -> Result<Vec<usize>, Error> {
    let mut matched = vec![None; spec.inputs.len()];
    for (caller_idx, &(name, view)) in inputs.iter().enumerate() {
        let Some(pos) = spec.inputs.iter().position(|s| s.name == name) else {
            return Err(Error::new(
                ErrorCode::InvalidInput,
                format!("unknown input {name:?} for function {:?}", spec.name),
            ));
        };
        if matched[pos].is_some() {
            return Err(Error::new(
                ErrorCode::InvalidInput,
                format!("duplicate input {name:?} for function {:?}", spec.name),
            ));
        }
        let expected = &spec.inputs[pos];
        if view.dtype() != expected.dtype {
            return Err(Error::new(
                ErrorCode::InvalidInput,
                format!(
                    "input {name:?} of {:?} expects {}, got {}",
                    spec.name,
                    expected.dtype,
                    view.dtype()
                ),
            ));
        }
        let expected_len = expected.element_count().ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("invalid declared shape for input {name:?}"),
            )
        })?;
        if view.len() != expected_len {
            return Err(Error::new(
                ErrorCode::InvalidInput,
                format!(
                    "input {name:?} of {:?} expects {expected_len} elements ({:?}), got {}",
                    spec.name,
                    expected.shape,
                    view.len()
                ),
            ));
        }
        matched[pos] = Some(caller_idx);
    }
    let mut order = Vec::with_capacity(spec.inputs.len());
    for (pos, idx) in matched.into_iter().enumerate() {
        match idx {
            Some(caller_idx) => order.push(caller_idx),
            None => {
                return Err(Error::new(
                    ErrorCode::InvalidInput,
                    format!(
                        "missing input {:?} for function {:?}",
                        spec.inputs[pos].name, spec.name
                    ),
                ));
            }
        }
    }
    Ok(order)
}

/// Validates caller outputs against `spec`: every requested output must exist, appear at most
/// once, and match the declared dtype and element count. Returns the index into `spec.outputs`
/// for each caller output entry.
pub fn validate_outputs(
    spec: &FunctionSpec,
    outputs: &[(&str, TensorMut<'_>)],
) -> Result<Vec<usize>, Error> {
    let mut seen = vec![false; spec.outputs.len()];
    let mut spec_indices = Vec::with_capacity(outputs.len());
    for (name, buf) in outputs {
        let Some(pos) = spec.outputs.iter().position(|s| s.name == *name) else {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                format!("unknown output {name:?} for function {:?}", spec.name),
            ));
        };
        if seen[pos] {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                format!("duplicate output {name:?} for function {:?}", spec.name),
            ));
        }
        seen[pos] = true;
        let expected = &spec.outputs[pos];
        if buf.dtype() != expected.dtype {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                format!(
                    "output {name:?} of {:?} expects {}, got {}",
                    spec.name,
                    expected.dtype,
                    buf.dtype()
                ),
            ));
        }
        let expected_len = expected.element_count().ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("invalid declared shape for output {name:?}"),
            )
        })?;
        if buf.len() != expected_len {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                format!(
                    "output {name:?} of {:?} expects {expected_len} elements ({:?}), got {}",
                    spec.name,
                    expected.shape,
                    buf.len()
                ),
            ));
        }
        spec_indices.push(pos);
    }
    Ok(spec_indices)
}
