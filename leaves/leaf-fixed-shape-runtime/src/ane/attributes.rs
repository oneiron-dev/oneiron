//! Portable parser for `[_ANEModel modelAttributes]` property lists.
//!
//! Extracts every procedure's ID, input/output port layouts (`NetworkStatusList`), and
//! procedure-local symbol indices from `ANEFModelProcedures`.
//!
//! Symbol names repeat across procedures in a multi-function program (every function has
//! `attention_mask`, `x`, `logits@output`, etc.). Each port's request symbol index MUST be
//! looked up in that procedure's own `ANEFModelInputSymbolIndexArray` /
//! `ANEFModelOutputSymbolIndexArray`, never by taking the first match in the global symbol
//! arrays.

use std::collections::HashMap;
use std::io::Cursor;

use plist::{Dictionary, Value};

use crate::ane::layout::SurfaceLayout;
use crate::error::{Error, ErrorCode};
use crate::types::{DType, Port};

/// Parsed description of one input or output port in a procedure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnePortSpec {
    /// Raw ANE symbol name (outputs typically carry the `@output` suffix).
    pub symbol: String,
    /// Logical tensor name with trailing `@output` stripped on outputs.
    pub logical_name: String,
    /// Procedure-local symbol index into `kANEFModelInputSymbolsArrayKey` /
    /// `kANEFModelOutputSymbolsArrayKey`, resolved from `ANEFModelProcedures`.
    pub symbol_index: u32,
    /// Validated 4D surface layout and byte strides.
    pub layout: SurfaceLayout,
}

/// Parsed description of one compiled procedure (function) in a loaded ANE program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AneProcedureSpec {
    pub name: String,
    pub procedure_id: u32,
    pub inputs: Vec<AnePortSpec>,
    pub outputs: Vec<AnePortSpec>,
}

/// All procedures parsed from `[_ANEModel modelAttributes]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AneModelAttributes {
    pub procedures: Vec<AneProcedureSpec>,
}

impl AneModelAttributes {
    /// Looks up a procedure by function name.
    pub fn procedure(&self, name: &str) -> Option<&AneProcedureSpec> {
        self.procedures.iter().find(|p| p.name == name)
    }
}

/// Parses an XML or binary plist dump of `[_ANEModel modelAttributes]`.
pub fn parse_ane_attributes(plist_bytes: &[u8]) -> Result<AneModelAttributes, Error> {
    let root = Value::from_reader(Cursor::new(plist_bytes)).map_err(|err| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("failed to decode ANE modelAttributes plist: {err}"),
        )
    })?;
    let root_dict = root.as_dictionary().ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            "ANE modelAttributes root is not a dictionary",
        )
    })?;

    let mdesc = req_dict(root_dict, "ANEFModelDescription")?;
    let global_in_syms = req_string_array(mdesc, "kANEFModelInputSymbolsArrayKey")?;
    let global_out_syms = req_string_array(mdesc, "kANEFModelOutputSymbolsArrayKey")?;
    let name_to_id = req_dict(mdesc, "kANEFModelProcedureNameToIDMapKey")?;
    let raw_procs = req_array(mdesc, "ANEFModelProcedures")?;

    let mut proc_symbol_indices: HashMap<u32, (Vec<u32>, Vec<u32>)> =
        HashMap::with_capacity(raw_procs.len());
    for (i, entry) in raw_procs.iter().enumerate() {
        let pd = entry.as_dictionary().ok_or_else(|| {
            Error::new(
                ErrorCode::AttributeParse,
                format!("ANEFModelProcedures[{i}] is not a dictionary"),
            )
        })?;
        let proc_id = req_u32(pd, "ANEFModelProcedureID")?;
        let in_indices = req_u32_array(pd, "ANEFModelInputSymbolIndexArray")?;
        let out_indices = req_u32_array(pd, "ANEFModelOutputSymbolIndexArray")?;
        if proc_symbol_indices
            .insert(proc_id, (in_indices, out_indices))
            .is_some()
        {
            return Err(Error::new(
                ErrorCode::AttributeParse,
                format!("duplicate ANEFModelProcedureID {proc_id}"),
            ));
        }
    }

    let networks = req_array(root_dict, "NetworkStatusList")?;
    if networks.is_empty() {
        return Err(Error::new(
            ErrorCode::AttributeParse,
            "NetworkStatusList is empty",
        ));
    }

    let mut procedures = Vec::with_capacity(networks.len());
    for (i, net_val) in networks.iter().enumerate() {
        let net = net_val.as_dictionary().ok_or_else(|| {
            Error::new(
                ErrorCode::AttributeParse,
                format!("NetworkStatusList[{i}] is not a dictionary"),
            )
        })?;
        let name = req_string(net, "Name")?.to_owned();
        let proc_id = req_u32(name_to_id, &name)?;
        let (own_in_indices, own_out_indices) =
            proc_symbol_indices.get(&proc_id).ok_or_else(|| {
                Error::new(
                    ErrorCode::AttributeParse,
                    format!("procedure {name:?} (id {proc_id}) missing from ANEFModelProcedures"),
                )
            })?;

        let raw_inputs = req_array(net, "LiveInputList")?;
        let raw_outputs = req_array(net, "LiveOutputList")?;

        let inputs = parse_ports(
            &name,
            Port::Input,
            raw_inputs,
            own_in_indices,
            &global_in_syms,
        )?;
        let outputs = parse_ports(
            &name,
            Port::Output,
            raw_outputs,
            own_out_indices,
            &global_out_syms,
        )?;
        procedures.push(AneProcedureSpec {
            name,
            procedure_id: proc_id,
            inputs,
            outputs,
        });
    }

    Ok(AneModelAttributes { procedures })
}

fn parse_ports(
    proc_name: &str,
    port: Port,
    raw: &[Value],
    own_indices: &[u32],
    global_symbols: &[String],
) -> Result<Vec<AnePortSpec>, Error> {
    let list = match port {
        Port::Input => "LiveInputList",
        Port::Output => "LiveOutputList",
    };
    let mut ports = Vec::with_capacity(raw.len());
    for (index, value) in raw.iter().enumerate() {
        let dict = value.as_dictionary().ok_or_else(|| {
            Error::new(
                ErrorCode::AttributeParse,
                format!("procedure {proc_name:?} {list}[{index}] is not a dictionary"),
            )
        })?;
        let symbol = req_string(dict, "Symbol")?.to_owned();
        let type_name = req_string(dict, "Type")?;
        let dtype = DType::from_ane_type(type_name).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "procedure {proc_name:?} port {symbol:?} has unknown element type {type_name:?}"
                ),
            )
        })?;

        let layout = SurfaceLayout::from_ane_fields(
            &symbol,
            dtype,
            req_usize(dict, "Batches")?,
            req_usize(dict, "Channels")?,
            req_usize(dict, "Height")?,
            req_usize(dict, "Width")?,
            req_usize(dict, "Depth")?,
            req_usize(dict, "Interleave")?,
            req_usize(dict, "BatchStride")?,
            req_usize(dict, "PlaneStride")?,
            req_usize(dict, "RowStride")?,
        )?;
        let symbol_index =
            resolve_procedure_symbol_index(proc_name, own_indices, global_symbols, &symbol)?;
        let logical_name = match port {
            Port::Input => symbol.clone(),
            Port::Output => symbol.strip_suffix("@output").unwrap_or(&symbol).to_owned(),
        };
        ports.push(AnePortSpec {
            symbol,
            logical_name,
            symbol_index,
            layout,
        });
    }
    Ok(ports)
}

/// Resolves `symbol` using ONLY the procedure's own symbol index list.
fn resolve_procedure_symbol_index(
    proc_name: &str,
    own_indices: &[u32],
    global_symbols: &[String],
    symbol: &str,
) -> Result<u32, Error> {
    for &idx in own_indices {
        let Some(sym) = global_symbols.get(idx as usize) else {
            return Err(Error::new(
                ErrorCode::AttributeParse,
                format!(
                    "procedure {proc_name:?} symbol index {idx} out of bounds (global table len {})",
                    global_symbols.len()
                ),
            ));
        };
        if sym == symbol {
            return Ok(idx);
        }
    }
    Err(Error::new(
        ErrorCode::AttributeParse,
        format!("symbol {symbol:?} not found in procedure {proc_name:?}'s own symbol index array"),
    ))
}

fn req_dict<'a>(dict: &'a Dictionary, key: &str) -> Result<&'a Dictionary, Error> {
    dict.get(key).and_then(Value::as_dictionary).ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("missing or non-dictionary key {key:?}"),
        )
    })
}

fn req_array<'a>(dict: &'a Dictionary, key: &str) -> Result<&'a [Value], Error> {
    dict.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::AttributeParse,
                format!("missing or non-array key {key:?}"),
            )
        })
}

fn req_string<'a>(dict: &'a Dictionary, key: &str) -> Result<&'a str, Error> {
    dict.get(key).and_then(Value::as_string).ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("missing or non-string key {key:?}"),
        )
    })
}

fn req_string_array(dict: &Dictionary, key: &str) -> Result<Vec<String>, Error> {
    let arr = req_array(dict, key)?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, val) in arr.iter().enumerate() {
        let s = val.as_string().ok_or_else(|| {
            Error::new(
                ErrorCode::AttributeParse,
                format!("{key}[{i}] is not a string"),
            )
        })?;
        out.push(s.to_owned());
    }
    Ok(out)
}

fn req_u32(dict: &Dictionary, key: &str) -> Result<u32, Error> {
    let val = dict.get(key).ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("missing integer key {key:?}"),
        )
    })?;
    value_to_u32(val, key)
}

fn req_usize(dict: &Dictionary, key: &str) -> Result<usize, Error> {
    let val = dict.get(key).ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("missing integer key {key:?}"),
        )
    })?;
    let u = val.as_unsigned_integer().ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("key {key:?} is not a non-negative integer"),
        )
    })?;
    usize::try_from(u).map_err(|_| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("key {key:?} integer {u} overflows usize"),
        )
    })
}

fn req_u32_array(dict: &Dictionary, key: &str) -> Result<Vec<u32>, Error> {
    let arr = req_array(dict, key)?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, val) in arr.iter().enumerate() {
        out.push(value_to_u32(val, &format!("{key}[{i}]"))?);
    }
    Ok(out)
}

fn value_to_u32(val: &Value, key: &str) -> Result<u32, Error> {
    let u = val.as_unsigned_integer().ok_or_else(|| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("key {key:?} is not a non-negative integer"),
        )
    })?;
    u32::try_from(u).map_err(|_| {
        Error::new(
            ErrorCode::AttributeParse,
            format!("key {key:?} integer {u} overflows u32"),
        )
    })
}
