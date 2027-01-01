//! Line-by-line Core ML MIL parser and direct-ANE interface rewriter.
//!
//! Apple's private `_ANEInMemoryModel` compiler rejects `int32` function inputs
//! ("MIL validation failed", `InvalidMILProgram`). When an `int32` input's every
//! use inside a function is `cast(dtype = <const string "fp16">, x = name)`,
//! rewriting its signature parameter from `tensor<int32, [...]>` to
//! `tensor<fp32, [...]>` allows compilation with bit-identical results (the
//! runtime widens caller `i32` values to `f32` when writing the IOSurface).
//! Any other `int32` input is refused with [`ErrorCode::UnsupportedInt32Input`].
//!
//! Parsing runs line by line without regexes and splices only the exact `int32`
//! type tokens in function signatures, leaving every other byte unchanged.

use std::collections::{HashMap, HashSet};

use crate::error::{Error, ErrorCode};
use crate::types::{DType, FunctionSpec, TensorSpec};

/// One function discovered in a MIL program, with its original logical I/O interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilFunction {
    pub name: String,
    pub inputs: Vec<TensorSpec>,
    pub outputs: Vec<TensorSpec>,
    /// Names of `int32` inputs rewritten to `fp32` in the ANE MIL text.
    pub promoted_int32_inputs: Vec<String>,
}

impl MilFunction {
    /// Converts this MIL function metadata into a runtime [`FunctionSpec`].
    pub fn to_function_spec(&self) -> FunctionSpec {
        FunctionSpec {
            name: self.name.clone(),
            inputs: self.inputs.clone(),
            outputs: self.outputs.clone(),
        }
    }
}

/// Result of rewriting a MIL program for the direct ANE compiler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilRewriteResult {
    /// Rewritten MIL text; byte-for-byte identical to the input except for
    /// `int32` -> `fp32` on promoted function inputs.
    pub text: String,
    /// Functions in declaration order, with their original logical types and shapes.
    pub functions: Vec<MilFunction>,
}

/// Parses function names from MIL text line by line without applying ANE rewrite rules.
///
/// Used by the Core ML backend to discover the functions packaged inside a `.mlmodelc`.
pub fn parse_mil_function_names(mil: &str) -> Result<Vec<String>, Error> {
    let mut names = Vec::new();
    let mut depth = 0;
    for (_, code) in code_lines(mil) {
        if depth == 0 {
            let Some(rest) = code.trim().strip_prefix("func ") else {
                continue;
            };
            names.push(parse_func_header_name(rest)?.to_owned());
        }
        let (opens, closes) = count_braces(code);
        depth = (depth + opens).saturating_sub(closes);
    }

    if names.is_empty() {
        return Err(Error::new(
            ErrorCode::MilParse,
            "MIL program contains no function definitions",
        ));
    }
    Ok(names)
}

/// Validates and rewrites a MIL program's function interfaces for the direct ANE compiler.
///
/// Rewrites each `tensor<int32, [...]> name` function input to `tensor<fp32, [...]> name`
/// if and only if every use of `name` inside that function is
/// `cast(dtype = <const string "fp16">, x = name)`. Refuses any other `int32` input with
/// [`ErrorCode::UnsupportedInt32Input`]. Keeps every other byte of `mil` unchanged.
pub fn rewrite_mil_for_ane(mil: &str) -> Result<MilRewriteResult, Error> {
    let mut functions = Vec::new();
    let mut replacements: Vec<(usize, usize)> = Vec::new();
    let mut current: Option<ActiveFunction> = None;

    for (line_offset, code) in code_lines(mil) {
        let trimmed = code.trim();

        if let Some(mut active) = current.take() {
            if active.brace_depth == 1 && trimmed.starts_with('}') {
                let (func, func_replacements) = active.finish(trimmed)?;
                functions.push(func);
                replacements.extend(func_replacements);
                continue;
            }

            active.process_body_line(code)?;
            let (opens, closes) = count_braces(code);
            active.brace_depth = (active.brace_depth + opens).saturating_sub(closes);
            if active.brace_depth == 0 {
                return Err(Error::new(
                    ErrorCode::MilParse,
                    format!(
                        "function {:?} closed without return tuple `}} -> (...)`",
                        active.name
                    ),
                ));
            }
            current = Some(active);
        } else if trimmed.starts_with("func ") {
            current = Some(ActiveFunction::parse_header(line_offset, code)?);
        }
    }

    if let Some(active) = current {
        return Err(Error::new(
            ErrorCode::MilParse,
            format!("unterminated MIL function {:?}", active.name),
        ));
    }

    if functions.is_empty() {
        return Err(Error::new(
            ErrorCode::MilParse,
            "MIL program contains no function definitions",
        ));
    }

    replacements.sort_by_key(|&(start, _)| start);
    let mut out = String::with_capacity(mil.len());
    let mut cursor = 0usize;
    for (start, end) in replacements {
        debug_assert!(start >= cursor && end <= mil.len());
        out.push_str(&mil[cursor..start]);
        out.push_str("fp32");
        cursor = end;
    }
    out.push_str(&mil[cursor..]);

    Ok(MilRewriteResult {
        text: out,
        functions,
    })
}

struct Int32InputState {
    name: String,
    dtype_span: (usize, usize),
    cast_to_fp16: bool,
}

struct ActiveFunction {
    name: String,
    inputs: Vec<TensorSpec>,
    int32_inputs: Vec<Int32InputState>,
    fp16_dtype_consts: HashSet<String>,
    local_tensors: HashMap<String, (DType, Vec<usize>)>,
    brace_depth: usize,
}

impl ActiveFunction {
    fn parse_header(line_offset: usize, code: &str) -> Result<Self, Error> {
        let leading_ws = code.len() - code.trim_start().len();
        let after_func = &code[leading_ws + "func ".len()..];
        let after_func_offset = line_offset + leading_ws + "func ".len();

        let open_paren_rel = after_func.find('(').ok_or_else(|| {
            Error::new(
                ErrorCode::MilParse,
                "MIL function header missing parameter list `(`",
            )
        })?;
        let close_paren_rel = find_matching_delim(after_func, open_paren_rel, b'(', b')')
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::MilParse,
                    "MIL function header missing closing `)`",
                )
            })?;

        let name = parse_func_header_name(&after_func[..open_paren_rel + 1])?.to_owned();
        let params_str = &after_func[open_paren_rel + 1..close_paren_rel];
        let params_offset = after_func_offset + open_paren_rel + 1;

        let mut inputs = Vec::new();
        let mut int32_inputs = Vec::new();
        let mut seen_names = HashSet::new();

        for (rel_start, part) in comma_fields(params_str) {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let trim_lead = part.len() - part.trim_start().len();
            let param_abs_offset = params_offset + rel_start + trim_lead;
            let (spec, int32_span) = parse_param(param_abs_offset, trimmed, &name)?;
            if !seen_names.insert(spec.name.clone()) {
                return Err(Error::new(
                    ErrorCode::MilParse,
                    format!("duplicate input {:?} in MIL function {:?}", spec.name, name),
                ));
            }
            if let Some(span) = int32_span {
                debug_assert_eq!(&code[span.0 - line_offset..span.1 - line_offset], "int32");
                int32_inputs.push(Int32InputState {
                    name: spec.name.clone(),
                    dtype_span: span,
                    cast_to_fp16: false,
                });
            }
            inputs.push(spec);
        }

        let after_close = &after_func[close_paren_rel + 1..];
        let (opens, closes) = count_braces(after_close);
        let brace_depth = opens.saturating_sub(closes);
        if brace_depth == 0 {
            return Err(Error::new(
                ErrorCode::MilParse,
                format!("MIL function {name:?} header missing opening `{{`"),
            ));
        }

        Ok(Self {
            name,
            inputs,
            int32_inputs,
            fp16_dtype_consts: HashSet::new(),
            local_tensors: HashMap::new(),
            brace_depth,
        })
    }

    fn process_body_line(&mut self, code: &str) -> Result<(), Error> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return Ok(());
        }

        if let Some(eq_idx) = separators(trimmed, b'=').next() {
            let lhs = trimmed[..eq_idx].trim();
            let rhs = trimmed[eq_idx + 1..].trim();
            self.record_lhs_types(lhs);
            self.record_fp16_string_const(lhs, rhs);

            if !self.int32_inputs.is_empty() {
                self.check_rhs_int32_uses(rhs)?;
            }
        } else if !self.int32_inputs.is_empty() {
            self.refuse_any_int32_ident(trimmed)?;
        }

        Ok(())
    }

    fn record_lhs_types(&mut self, lhs: &str) {
        if lhs.starts_with("tensor") {
            if let Some((name, dtype, shape)) = try_parse_tensor_decl(lhs) {
                self.local_tensors.insert(name.to_owned(), (dtype, shape));
            }
        } else if lhs.starts_with('(') && lhs.ends_with(')') {
            let inner = &lhs[1..lhs.len() - 1];
            for (_, part) in comma_fields(inner) {
                let part = part.trim();
                if let Some((name, dtype, shape)) = try_parse_tensor_decl(part) {
                    self.local_tensors.insert(name.to_owned(), (dtype, shape));
                }
            }
        }
    }

    fn record_fp16_string_const(&mut self, lhs: &str, rhs: &str) {
        let Some(var_name) = lhs
            .strip_prefix("string")
            .and_then(|rest| rest.starts_with(char::is_whitespace).then(|| rest.trim()))
        else {
            return;
        };
        if !is_valid_ident(var_name) {
            return;
        }
        let rhs_no_semi = rhs.trim_end_matches(';').trim();
        let Some((call_part, Some(attrs_part))) = split_call_and_attrs(rhs_no_semi) else {
            return;
        };
        let Some((op_name, args_part)) = parse_op_call(call_part) else {
            return;
        };
        if op_name != "const" || !args_part.trim().is_empty() {
            return;
        }
        for (_, item) in comma_fields(attrs_part) {
            if let Some(eq_pos) = separators(item, b'=').next() {
                let key = item[..eq_pos].trim();
                let val = item[eq_pos + 1..].trim();
                if key == "val" && is_fp16_string_literal(val) {
                    self.fp16_dtype_consts.insert(var_name.to_owned());
                    return;
                }
            }
        }
    }

    fn check_rhs_int32_uses(&mut self, rhs: &str) -> Result<(), Error> {
        let rhs_no_semi = rhs.trim_end_matches(';').trim();
        let Some((call_part, _attrs)) = split_call_and_attrs(rhs_no_semi) else {
            // Unrecognized RHS shape: conservatively scan all identifiers outside string literals.
            return self.refuse_any_int32_ident(rhs_no_semi);
        };
        let Some((op_name, args_part)) = parse_op_call(call_part) else {
            return self.refuse_any_int32_ident(call_part);
        };

        let mut parsed_args: Vec<(&str, &str)> = Vec::new();
        for (_, item) in comma_fields(args_part) {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let Some(eq_pos) = separators(item, b'=').next() else {
                return self.refuse_any_int32_ident(args_part);
            };
            let key = item[..eq_pos].trim();
            let val = item[eq_pos + 1..].trim();
            parsed_args.push((key, val));
        }

        // Only values mention inputs. In add(x = x_h), the keyword x is not a use of x.
        let mut uses = parsed_args
            .iter()
            .flat_map(|&(key, value)| identifiers(value).map(move |name| (key, name)))
            .filter(|&(_, name)| self.is_int32_input(name));
        let Some((key, target_name)) = uses.next() else {
            return Ok(());
        };
        if op_name != "cast" {
            return Err(Error::new(
                ErrorCode::UnsupportedInt32Input,
                format!(
                    "int32 input {target_name:?} in function {:?} is used by op {op_name:?} (only cast to fp16 is allowed)",
                    self.name
                ),
            ));
        }

        if key != "x" || uses.next().is_some() {
            return Err(Error::new(
                ErrorCode::UnsupportedInt32Input,
                format!(
                    "int32 input {target_name:?} in function {:?} has an unsupported cast argument pattern",
                    self.name
                ),
            ));
        }
        let argument = |key| {
            parsed_args
                .iter()
                .find_map(|&(k, v)| (k == key).then_some(v))
        };
        let dtype_val = argument("dtype");
        let dtype_is_fp16 = dtype_val
            .is_some_and(|dv| self.fp16_dtype_consts.contains(dv) || is_fp16_string_literal(dv));

        if argument("x") == Some(target_name) && dtype_is_fp16 {
            if let Some(state) = self.int32_inputs.iter_mut().find(|s| s.name == target_name) {
                state.cast_to_fp16 = true;
            }
            Ok(())
        } else {
            Err(Error::new(
                ErrorCode::UnsupportedInt32Input,
                format!(
                    "int32 input {target_name:?} in function {:?} is cast to {:?}, not a const string \"fp16\"",
                    self.name, dtype_val
                ),
            ))
        }
    }

    fn refuse_any_int32_ident(&self, text: &str) -> Result<(), Error> {
        for ident in identifiers(text) {
            if self.is_int32_input(ident) {
                return Err(Error::new(
                    ErrorCode::UnsupportedInt32Input,
                    format!(
                        "int32 input {ident:?} in function {:?} is used outside a cast to fp16",
                        self.name
                    ),
                ));
            }
        }
        Ok(())
    }

    fn is_int32_input(&self, ident: &str) -> bool {
        self.int32_inputs.iter().any(|s| s.name == ident)
    }

    fn finish(self, return_line: &str) -> Result<(MilFunction, Vec<(usize, usize)>), Error> {
        let after_brace = return_line
            .strip_prefix('}')
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::MilParse,
                    format!("expected closing `}}` for function {:?}", self.name),
                )
            })?
            .trim();
        let after_arrow = after_brace
            .strip_prefix("->")
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::MilParse,
                    format!("expected `}} -> (...)` for function {:?}", self.name),
                )
            })?
            .trim()
            .trim_end_matches(';')
            .trim();
        if !after_arrow.starts_with('(') || !after_arrow.ends_with(')') {
            return Err(Error::new(
                ErrorCode::MilParse,
                format!("malformed return tuple in function {:?}", self.name),
            ));
        }

        let inner = &after_arrow[1..after_arrow.len() - 1];
        let mut outputs = Vec::new();
        for (_, part) in comma_fields(inner) {
            let out_name = part.trim();
            if out_name.is_empty() {
                continue;
            }
            if self.is_int32_input(out_name) {
                return Err(Error::new(
                    ErrorCode::UnsupportedInt32Input,
                    format!(
                        "int32 input {out_name:?} in function {:?} is returned directly as an output",
                        self.name
                    ),
                ));
            }
            let (dtype, shape) = self
                .local_tensors
                .get(out_name)
                .cloned()
                .or_else(|| {
                    self.inputs
                        .iter()
                        .find(|i| i.name == out_name)
                        .map(|i| (i.dtype, i.shape.clone()))
                })
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::MilParse,
                        format!(
                            "cannot determine type and shape of output {out_name:?} in function {:?}",
                            self.name
                        ),
                    )
                })?;
            outputs.push(TensorSpec::new(out_name, dtype, shape));
        }

        let mut replacements = Vec::with_capacity(self.int32_inputs.len());
        let mut promoted = Vec::with_capacity(self.int32_inputs.len());
        for input in self.int32_inputs {
            if !input.cast_to_fp16 {
                return Err(Error::new(
                    ErrorCode::UnsupportedInt32Input,
                    format!(
                        "int32 input {:?} in function {:?} is never cast to const string \"fp16\"",
                        input.name, self.name
                    ),
                ));
            }
            replacements.push(input.dtype_span);
            promoted.push(input.name);
        }

        Ok((
            MilFunction {
                name: self.name,
                inputs: self.inputs,
                outputs,
                promoted_int32_inputs: promoted,
            },
            replacements,
        ))
    }
}

/// Keep original byte offsets, including CRLF, so only input types are rewritten.
fn code_lines(mil: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut offset = 0;
    mil.split_inclusive('\n').map(move |line| {
        let start = offset;
        offset += line.len();
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let comment =
            code_bytes(line).find(|&(i, b)| b == b'/' && line.as_bytes().get(i + 1) == Some(&b'/'));
        (start, comment.map_or(line, |(i, _)| &line[..i]))
    })
}

fn parse_func_header_name(after_func: &str) -> Result<&str, Error> {
    let before_paren = after_func.split('(').next().unwrap_or(after_func).trim();
    let name = before_paren
        .split('<')
        .next()
        .unwrap_or(before_paren)
        .trim();
    if !is_valid_ident(name) {
        return Err(Error::new(
            ErrorCode::MilParse,
            format!("invalid MIL function name {name:?}"),
        ));
    }
    Ok(name)
}

fn parse_param(
    abs_offset: usize,
    param: &str,
    func_name: &str,
) -> Result<(TensorSpec, Option<(usize, usize)>), Error> {
    let Some(after_tensor) = param.strip_prefix("tensor") else {
        let mut parts = param.split_whitespace();
        if parts.next() == Some("int32") {
            let var = parts.next().unwrap_or("<unnamed>");
            return Err(Error::new(
                ErrorCode::UnsupportedInt32Input,
                format!("scalar int32 input {var:?} in function {func_name:?} is not supported"),
            ));
        }
        return Err(Error::new(
            ErrorCode::MilParse,
            format!("non-tensor input {param:?} in function {func_name:?}"),
        ));
    };

    let open_rel = after_tensor.find('<').ok_or_else(|| {
        Error::new(
            ErrorCode::MilParse,
            format!("malformed tensor parameter {param:?} in function {func_name:?}"),
        )
    })?;
    let open_idx = "tensor".len() + open_rel;
    let close_idx = find_matching_delim(param, open_idx, b'<', b'>').ok_or_else(|| {
        Error::new(
            ErrorCode::MilParse,
            format!("unclosed tensor type in {param:?} of function {func_name:?}"),
        )
    })?;

    let type_inner = &param[open_idx + 1..close_idx];
    let type_inner_offset = abs_offset + open_idx + 1;
    let comma_idx = separators(type_inner, b',').next().ok_or_else(|| {
        Error::new(
            ErrorCode::MilParse,
            format!("missing shape in tensor parameter {param:?} of function {func_name:?}"),
        )
    })?;

    let dtype_raw = &type_inner[..comma_idx];
    let dtype_lead = dtype_raw.len() - dtype_raw.trim_start().len();
    let dtype_str = dtype_raw.trim();
    let dtype_start = type_inner_offset + dtype_lead;
    let dtype_end = dtype_start + dtype_str.len();

    let dtype = DType::from_mil_name(dtype_str).ok_or_else(|| {
        Error::new(
            ErrorCode::UnsupportedLayout,
            format!("unsupported MIL input dtype {dtype_str:?} in function {func_name:?}"),
        )
    })?;

    let shape = parse_shape(type_inner[comma_idx + 1..].trim(), func_name)?;
    let var_name = param[close_idx + 1..].trim();
    if !is_valid_ident(var_name) {
        return Err(Error::new(
            ErrorCode::MilParse,
            format!("invalid input name {var_name:?} in function {func_name:?}"),
        ));
    }

    let int32_span = if dtype == DType::I32 {
        Some((dtype_start, dtype_end))
    } else {
        None
    };

    Ok((TensorSpec::new(var_name, dtype, shape), int32_span))
}

fn try_parse_tensor_decl(decl: &str) -> Option<(&str, DType, Vec<usize>)> {
    let after_tensor = decl.strip_prefix("tensor")?;
    let open_rel = after_tensor.find('<')?;
    let open_idx = "tensor".len() + open_rel;
    let close_idx = find_matching_delim(decl, open_idx, b'<', b'>')?;
    let inner = &decl[open_idx + 1..close_idx];
    let comma_idx = separators(inner, b',').next()?;
    let dtype = DType::from_mil_name(inner[..comma_idx].trim())?;
    let shape = parse_shape(inner[comma_idx + 1..].trim(), "").ok()?;
    let var_name = decl[close_idx + 1..].trim();
    if !is_valid_ident(var_name) {
        return None;
    }
    Some((var_name, dtype, shape))
}

fn parse_shape(raw: &str, func_name: &str) -> Result<Vec<usize>, Error> {
    if !raw.starts_with('[') || !raw.ends_with(']') {
        return Err(Error::new(
            ErrorCode::MilParse,
            format!("invalid tensor shape {raw:?} in function {func_name:?}"),
        ));
    }
    let inner = raw[1..raw.len() - 1].trim();
    if inner.is_empty() {
        return Err(Error::new(
            ErrorCode::MilParse,
            format!("empty tensor shape in function {func_name:?}"),
        ));
    }
    let mut dims = Vec::new();
    for part in inner.split(',') {
        let d: usize = part.trim().parse().map_err(|_| {
            Error::new(
                ErrorCode::MilParse,
                format!("non-fixed dimension {part:?} in function {func_name:?}"),
            )
        })?;
        if d == 0 {
            return Err(Error::new(
                ErrorCode::MilParse,
                format!("zero dimension in shape {raw:?} of function {func_name:?}"),
            ));
        }
        dims.push(d);
    }
    Ok(dims)
}

/// Splits `op(args)[attrs]` into `(call_part, Some(attrs_inner))`, or `(rhs, None)`.
fn split_call_and_attrs(rhs: &str) -> Option<(&str, Option<&str>)> {
    let trimmed = rhs.trim();
    if trimmed.ends_with(']') {
        let open_bracket = find_matching_open_bracket(trimmed)?;
        let call_part = trimmed[..open_bracket].trim();
        let attrs_inner = &trimmed[open_bracket + 1..trimmed.len() - 1];
        Some((call_part, Some(attrs_inner)))
    } else {
        Some((trimmed, None))
    }
}

/// Parses `op_name(args)` into `(op_name, args_inner)`.
fn parse_op_call(call: &str) -> Option<(&str, &str)> {
    let open = call.find('(')?;
    if !call.ends_with(')') {
        return None;
    }
    let close = find_matching_delim(call, open, b'(', b')')?;
    if close != call.len() - 1 {
        return None;
    }
    let op_name = call[..open].trim();
    if !is_valid_ident(op_name) {
        return None;
    }
    Some((op_name, &call[open + 1..close]))
}

/// Checks whether `expr` is `string("fp16")` (with optional whitespace).
fn is_fp16_string_literal(expr: &str) -> bool {
    let trimmed = expr.trim();
    let Some(rest) = trimmed.strip_prefix("string") else {
        return false;
    };
    let rest = rest.trim();
    let Some(inner) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return false;
    };
    inner.trim() == "\"fp16\""
}

/// Quoted attributes may contain escaped quotes, comment markers and delimiters.
fn code_bytes(text: &str) -> impl Iterator<Item = (usize, u8)> {
    let mut bytes = text.bytes().enumerate();
    std::iter::from_fn(move || {
        loop {
            let (index, byte) = bytes.next()?;
            if byte != b'"' {
                return Some((index, byte));
            }
            loop {
                match bytes.next()?.1 {
                    b'\\' => {
                        bytes.next()?;
                    }
                    b'"' => break,
                    _ => {}
                }
            }
        }
    })
}

fn count_braces(code: &str) -> (usize, usize) {
    let mut opens = 0;
    let mut closes = 0;
    for (_, byte) in code_bytes(code) {
        match byte {
            b'{' => opens += 1,
            b'}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

fn find_matching_delim(s: &str, open_idx: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    for (index, byte) in code_bytes(&s[open_idx..]) {
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(open_idx + index);
            }
        }
    }
    None
}

fn find_matching_open_bracket(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut start = None;
    for (index, byte) in code_bytes(s) {
        if byte == b'[' {
            if depth == 0 {
                start = Some(index);
            }
            depth += 1;
        } else if byte == b']' {
            depth = depth.checked_sub(1)?;
            if depth == 0 && index == s.len() - 1 {
                return start;
            }
        }
    }
    None
}

fn separators(s: &str, separator: u8) -> impl Iterator<Item = usize> {
    let (mut paren, mut bracket, mut angle) = (0usize, 0usize, 0usize);
    code_bytes(s).filter_map(move |(index, byte)| {
        match byte {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'<' => angle += 1,
            b'>' => angle = angle.saturating_sub(1),
            _ if byte == separator && paren == 0 && bracket == 0 && angle == 0 => {
                return Some(index);
            }
            _ => {}
        }
        None
    })
}

fn comma_fields(s: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    separators(s, b',').chain([s.len()]).map(move |end| {
        let field = (start, &s[start..end]);
        start = end + 1;
        field
    })
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_valid_ident(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && is_ident_start(bytes[0])
        && bytes[1..].iter().all(|&b| is_ident_continue(b))
}

fn identifiers(src: &str) -> impl Iterator<Item = &str> {
    let mut bytes = code_bytes(src).peekable();
    std::iter::from_fn(move || {
        let (start, _) = bytes.find(|&(_, byte)| is_ident_start(byte))?;
        let mut end = start + 1;
        while bytes
            .next_if(|&(i, byte)| i == end && is_ident_continue(byte))
            .is_some()
        {
            end += 1;
        }
        Some(&src[start..end])
    })
}
