use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::models::BackgroundModel;

const CHUNK_HEADS: usize = 1;
const FLOAT: u32 = 1;
const FLOAT16: u32 = 10;
const INT64: u32 = 7;
const ATTR_INT: u64 = 2;

#[derive(Debug, Clone, Copy)]
pub struct PatchStats {
    pub layers: usize,
    pub nodes: usize,
}

struct Field<'a> {
    number: u32,
    wire: u8,
    raw: &'a [u8],
    payload: &'a [u8],
    varint: u64,
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut result = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes
            .get(*pos)
            .ok_or_else(|| "truncated protobuf varint".to_string())?;
        *pos += 1;
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    Err("protobuf varint is too long".to_string())
}

fn parse_fields<'a>(bytes: &'a [u8]) -> Result<Vec<Field<'a>>, String> {
    let mut fields = Vec::new();
    let mut pos = 0usize;

    while pos < bytes.len() {
        let start = pos;
        let key = read_varint(bytes, &mut pos)?;
        let number = (key >> 3) as u32;
        let wire = (key & 7) as u8;
        if number == 0 {
            return Err("protobuf field number 0 is invalid".to_string());
        }

        let mut payload: &[u8] = &bytes[0..0];
        let mut varint = 0u64;

        match wire {
            0 => {
                varint = read_varint(bytes, &mut pos)?;
            }
            1 => {
                if pos + 8 > bytes.len() {
                    return Err("truncated 64-bit protobuf field".to_string());
                }
                pos += 8;
            }
            2 => {
                let len = read_varint(bytes, &mut pos)? as usize;
                let payload_start = pos;
                let end = payload_start
                    .checked_add(len)
                    .filter(|end| *end <= bytes.len())
                    .ok_or_else(|| "truncated length-delimited protobuf field".to_string())?;
                payload = &bytes[payload_start..end];
                pos = end;
            }
            5 => {
                if pos + 4 > bytes.len() {
                    return Err("truncated 32-bit protobuf field".to_string());
                }
                pos += 4;
            }
            other => {
                return Err(format!("unsupported protobuf wire type {other}"));
            }
        }

        fields.push(Field {
            number,
            wire,
            raw: &bytes[start..pos],
            payload,
            varint,
        });
    }

    Ok(fields)
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn write_key(out: &mut Vec<u8>, number: u32, wire: u8) {
    write_varint(out, (u64::from(number) << 3) | u64::from(wire));
}

fn write_varint_field(out: &mut Vec<u8>, number: u32, value: u64) {
    write_key(out, number, 0);
    write_varint(out, value);
}

fn write_len_field(out: &mut Vec<u8>, number: u32, payload: &[u8]) {
    write_key(out, number, 2);
    write_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn write_string_field(out: &mut Vec<u8>, number: u32, value: &str) {
    write_len_field(out, number, value.as_bytes());
}

fn string_field(field: &Field<'_>) -> Result<String, String> {
    std::str::from_utf8(field.payload)
        .map(|value| value.to_string())
        .map_err(|err| format!("invalid UTF-8 in ONNX proto: {err}"))
}

struct NodeMeta {
    name: String,
    op_type: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
}

struct NodeSpec<'a> {
    raw: Cow<'a, [u8]>,
    meta: NodeMeta,
}

fn parse_node_meta(payload: &[u8]) -> Result<NodeMeta, String> {
    let mut name = String::new();
    let mut op_type = String::new();
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();

    for field in parse_fields(payload)? {
        if field.wire == 2 {
            match field.number {
                1 => inputs.push(string_field(&field)?),
                2 => outputs.push(string_field(&field)?),
                3 => name = string_field(&field)?,
                4 => op_type = string_field(&field)?,
                _ => {}
            }
        }
    }

    Ok(NodeMeta {
        name,
        op_type,
        inputs,
        outputs,
    })
}

struct ValueInfoMeta {
    name: String,
    elem_type: Option<u32>,
    shape: Vec<Option<i64>>,
}

fn parse_value_info_meta(payload: &[u8]) -> Result<ValueInfoMeta, String> {
    let mut name = String::new();
    let mut elem_type = None;
    let mut shape = Vec::new();

    for field in parse_fields(payload)? {
        if field.wire != 2 {
            continue;
        }
        if field.number == 1 {
            name = string_field(&field)?;
        } else if field.number == 2 {
            for type_field in parse_fields(field.payload)? {
                if type_field.number != 1 || type_field.wire != 2 {
                    continue;
                }
                for tensor_field in parse_fields(type_field.payload)? {
                    if tensor_field.number == 1 && tensor_field.wire == 0 {
                        elem_type = Some(tensor_field.varint as u32);
                    } else if tensor_field.number == 2 && tensor_field.wire == 2 {
                        for shape_field in parse_fields(tensor_field.payload)? {
                            if shape_field.number != 1 || shape_field.wire != 2 {
                                continue;
                            }
                            let mut dim = None;
                            let mut param_only = false;
                            for dim_field in parse_fields(shape_field.payload)? {
                                if dim_field.number == 1 && dim_field.wire == 0 {
                                    dim = Some(dim_field.varint as i64);
                                } else if dim_field.number == 2 && dim_field.wire == 2 {
                                    param_only = true;
                                }
                            }
                            shape.push(if param_only { None } else { dim });
                        }
                    }
                }
            }
        }
    }

    Ok(ValueInfoMeta {
        name,
        elem_type,
        shape,
    })
}

fn encode_attr_int(name: &str, value: i64) -> Vec<u8> {
    let mut payload = Vec::new();
    write_string_field(&mut payload, 1, name);
    write_varint_field(&mut payload, 20, ATTR_INT);
    write_varint_field(&mut payload, 3, value as u64);
    payload
}

fn encode_node_field(
    op_type: &str,
    name: &str,
    inputs: &[String],
    outputs: &[String],
    int_attrs: &[(&str, i64)],
) -> Vec<u8> {
    let mut payload = Vec::new();
    for input in inputs {
        write_string_field(&mut payload, 1, input);
    }
    for output in outputs {
        write_string_field(&mut payload, 2, output);
    }
    write_string_field(&mut payload, 3, name);
    write_string_field(&mut payload, 4, op_type);
    for (attr_name, attr_value) in int_attrs {
        let attr = encode_attr_int(attr_name, *attr_value);
        write_len_field(&mut payload, 5, &attr);
    }

    let mut raw = Vec::new();
    write_len_field(&mut raw, 1, &payload);
    raw
}

fn encode_value_info_field(name: &str, elem_type: u32, shape: &[i64]) -> Vec<u8> {
    let mut shape_payload = Vec::new();
    for &dim in shape {
        let mut dim_payload = Vec::new();
        write_varint_field(&mut dim_payload, 1, dim as u64);
        write_len_field(&mut shape_payload, 1, &dim_payload);
    }

    let mut tensor_payload = Vec::new();
    write_varint_field(&mut tensor_payload, 1, u64::from(elem_type));
    write_len_field(&mut tensor_payload, 2, &shape_payload);

    let mut type_payload = Vec::new();
    write_len_field(&mut type_payload, 1, &tensor_payload);

    let mut vi_payload = Vec::new();
    write_string_field(&mut vi_payload, 1, name);
    write_len_field(&mut vi_payload, 2, &type_payload);

    let mut raw = Vec::new();
    write_len_field(&mut raw, 13, &vi_payload);
    raw
}

fn encode_split_initializer_field(name: &str, chunk: usize, count: usize) -> Vec<u8> {
    let mut tensor_payload = Vec::new();
    let mut dims_buf = Vec::new();
    write_varint(&mut dims_buf, count as u64);
    write_len_field(&mut tensor_payload, 1, &dims_buf);
    write_varint_field(&mut tensor_payload, 2, u64::from(INT64));

    let mut data_buf = Vec::new();
    for _ in 0..count {
        write_varint(&mut data_buf, chunk as u64);
    }
    write_len_field(&mut tensor_payload, 7, &data_buf);
    write_string_field(&mut tensor_payload, 8, name);

    let mut raw = Vec::new();
    write_len_field(&mut raw, 5, &tensor_payload);
    raw
}

struct LayerPatch {
    mm_name: String,
    sm_name: String,
    mm1_name: String,
    chain: Vec<NodeSpec<'static>>,
    new_initializer: Vec<u8>,
    new_value_infos: Vec<Vec<u8>>,
    removed_vi_names: HashSet<String>,
}

fn node_to_spec(raw: Vec<u8>, meta: NodeMeta) -> NodeSpec<'static> {
    NodeSpec {
        raw: Cow::Owned(raw),
        meta,
    }
}

fn require_shape<'a>(
    value_infos: &'a HashMap<String, ValueInfoMeta>,
    name: &str,
    context: &str,
) -> Result<&'a [Option<i64>], String> {
    let info = value_infos
        .get(name)
        .ok_or_else(|| format!("missing value_info for {context} tensor '{name}'"))?;
    if info.elem_type != Some(FLOAT16) {
        return Err(format!(
            "expected FLOAT16 {context} tensor '{name}', found {:?}",
            info.elem_type
        ));
    }
    if info.shape.len() != 4 {
        return Err(format!(
            "unexpected rank for {context} tensor '{name}': {:?}",
            info.shape
        ));
    }
    Ok(&info.shape)
}

fn expected_shape_dim(shape: &[Option<i64>], index: usize, context: &str) -> Result<i64, String> {
    shape
        .get(index)
        .and_then(|dim| *dim)
        .ok_or_else(|| format!("missing static dimension {index} for {context}"))
}

fn build_layer_patches<'a>(
    original_nodes: &[NodeSpec<'a>],
    value_infos: &HashMap<String, ValueInfoMeta>,
) -> Result<Vec<LayerPatch>, String> {
    let mut node_by_name = HashMap::new();
    for node in original_nodes {
        if !node.meta.name.is_empty() {
            node_by_name.insert(node.meta.name.as_str(), node);
        }
    }

    let mut layer_ids = Vec::new();
    for node in original_nodes {
        if node.meta.op_type != "MatMul" {
            continue;
        }
        let Some(rest) = node.meta.name.strip_prefix("/model/encoder/model/layer.") else {
            continue;
        };
        let Some((id_text, tail)) = rest.split_once('/') else {
            continue;
        };
        if tail != "attention/MatMul" {
            continue;
        }
        let Ok(layer_id) = id_text.parse::<u32>() else {
            continue;
        };
        layer_ids.push(layer_id);
    }
    layer_ids.sort_unstable();
    layer_ids.dedup();
    if layer_ids.is_empty() {
        return Err("model does not contain the expected BEN3 attention layers".to_string());
    }

    let mut patches = Vec::with_capacity(layer_ids.len());
    let mut expected_dims: Option<(i64, i64, i64)> = None;

    for layer_id in layer_ids {
        let prefix = format!("/model/encoder/model/layer.{layer_id}/attention");
        let mm_name = format!("{prefix}/MatMul");
        let sm_name = format!("{prefix}/Softmax");
        let mm1_name = format!("{prefix}/MatMul_1");
        let mm = node_by_name
            .get(mm_name.as_str())
            .ok_or_else(|| format!("missing node '{mm_name}'"))?;
        let sm = node_by_name
            .get(sm_name.as_str())
            .ok_or_else(|| format!("missing node '{sm_name}'"))?;
        let mm1 = node_by_name
            .get(mm1_name.as_str())
            .ok_or_else(|| format!("missing node '{mm1_name}'"))?;

        if mm.meta.inputs.len() < 2 || mm1.meta.inputs.len() < 2 || mm1.meta.outputs.is_empty() {
            return Err(format!("unexpected attention node wiring in '{prefix}'"));
        }
        let q_name = mm.meta.inputs[0].clone();
        let k_name = mm.meta.inputs[1].clone();
        let v_name = mm1.meta.inputs[1].clone();
        let out_name = mm1.meta.outputs[0].clone();
        if sm.meta.inputs.first().map(String::as_str) != Some(mm.meta.outputs[0].as_str()) {
            return Err(format!("unexpected Softmax input in '{prefix}'"));
        }
        if sm.meta.outputs.is_empty() {
            return Err(format!("unexpected Softmax output in '{prefix}'"));
        }

        let q_shape = require_shape(value_infos, &q_name, "Q")?;
        let k_shape = require_shape(value_infos, &k_name, "K")?;
        let v_shape = require_shape(value_infos, &v_name, "V")?;
        let heads = expected_shape_dim(q_shape, 1, "Q")?;
        let seq_len = expected_shape_dim(q_shape, 2, "Q")?;
        let head_dim = expected_shape_dim(q_shape, 3, "Q")?;
        let dims = (heads, seq_len, head_dim);
        if let Some(previous) = expected_dims {
            if previous != dims {
                return Err(format!(
                    "inconsistent attention shapes across layers: {previous:?} vs {dims:?}"
                ));
            }
        } else {
            expected_dims = Some(dims);
        }
        if heads <= 0
            || seq_len <= 0
            || head_dim <= 0
            || heads % CHUNK_HEADS as i64 != 0
            || expected_shape_dim(k_shape, 1, "K")? != heads
            || expected_shape_dim(k_shape, 2, "K")? != head_dim
            || expected_shape_dim(k_shape, 3, "K")? != seq_len
            || expected_shape_dim(v_shape, 1, "V")? != heads
            || expected_shape_dim(v_shape, 2, "V")? != seq_len
            || expected_shape_dim(v_shape, 3, "V")? != head_dim
        {
            return Err(format!("unsupported BEN3 attention shapes in '{prefix}'"));
        }

        let head_count = heads as usize;
        let chunks = head_count / CHUNK_HEADS;
        let split_init = format!("{prefix}/bgremover/split_sizes");
        let mut chain = Vec::new();
        let mut new_value_infos = Vec::new();

        let mut q_chunks = Vec::with_capacity(chunks);
        let mut k_chunks = Vec::with_capacity(chunks);
        let mut v_chunks = Vec::with_capacity(chunks);
        for i in 0..chunks {
            let q_chunk = format!("{prefix}/bgremover/q_chunk_{i}");
            let k_chunk = format!("{prefix}/bgremover/k_chunk_{i}");
            let v_chunk = format!("{prefix}/bgremover/v_chunk_{i}");
            for (name, elem, shape) in [
                (
                    &q_chunk,
                    FLOAT16,
                    [1, CHUNK_HEADS as i64, seq_len, head_dim],
                ),
                (
                    &k_chunk,
                    FLOAT16,
                    [1, CHUNK_HEADS as i64, head_dim, seq_len],
                ),
                (
                    &v_chunk,
                    FLOAT16,
                    [1, CHUNK_HEADS as i64, seq_len, head_dim],
                ),
            ] {
                new_value_infos.push(encode_value_info_field(
                    name,
                    elem,
                    &shape.map(|dim| dim * 1),
                ));
            }
            q_chunks.push(q_chunk);
            k_chunks.push(k_chunk);
            v_chunks.push(v_chunk);
        }

        let q_split_name = format!("{prefix}/bgremover/q_split");
        let k_split_name = format!("{prefix}/bgremover/k_split");
        let v_split_name = format!("{prefix}/bgremover/v_split");
        chain.push(node_to_spec(
            encode_node_field(
                "Split",
                &q_split_name,
                &[q_name.clone(), split_init.clone()],
                &q_chunks,
                &[("axis", 1)],
            ),
            NodeMeta {
                name: q_split_name,
                op_type: "Split".to_string(),
                inputs: vec![q_name.clone(), split_init.clone()],
                outputs: q_chunks.clone(),
            },
        ));
        chain.push(node_to_spec(
            encode_node_field(
                "Split",
                &k_split_name,
                &[k_name.clone(), split_init.clone()],
                &k_chunks,
                &[("axis", 1)],
            ),
            NodeMeta {
                name: k_split_name,
                op_type: "Split".to_string(),
                inputs: vec![k_name.clone(), split_init.clone()],
                outputs: k_chunks.clone(),
            },
        ));
        chain.push(node_to_spec(
            encode_node_field(
                "Split",
                &v_split_name,
                &[v_name.clone(), split_init.clone()],
                &v_chunks,
                &[("axis", 1)],
            ),
            NodeMeta {
                name: v_split_name,
                op_type: "Split".to_string(),
                inputs: vec![v_name.clone(), split_init.clone()],
                outputs: v_chunks.clone(),
            },
        ));

        let mut chunk_outputs = Vec::with_capacity(chunks);
        for i in 0..chunks {
            let q32 = format!("{prefix}/bgremover/q_f32_{i}");
            let k32 = format!("{prefix}/bgremover/k_f32_{i}");
            let logits = format!("{prefix}/bgremover/logits_f32_{i}");
            let probs32 = format!("{prefix}/bgremover/probs_f32_{i}");
            let probs16 = format!("{prefix}/bgremover/probs_f16_{i}");
            let attn = format!("{prefix}/bgremover/head_out_{i}");

            for (name, elem, shape) in [
                (&q32, FLOAT, [1, CHUNK_HEADS as i64, seq_len, head_dim]),
                (&k32, FLOAT, [1, CHUNK_HEADS as i64, head_dim, seq_len]),
                (&logits, FLOAT, [1, CHUNK_HEADS as i64, seq_len, seq_len]),
                (&probs32, FLOAT, [1, CHUNK_HEADS as i64, seq_len, seq_len]),
                (&probs16, FLOAT16, [1, CHUNK_HEADS as i64, seq_len, seq_len]),
                (&attn, FLOAT16, [1, CHUNK_HEADS as i64, seq_len, head_dim]),
            ] {
                new_value_infos.push(encode_value_info_field(name, elem, &shape));
            }

            let cast_q_name = format!("{prefix}/bgremover/cast_q32_{i}");
            chain.push(node_to_spec(
                encode_node_field(
                    "Cast",
                    &cast_q_name,
                    &[q_chunks[i].clone()],
                    &[q32.clone()],
                    &[("to", i64::from(FLOAT))],
                ),
                NodeMeta {
                    name: cast_q_name,
                    op_type: "Cast".to_string(),
                    inputs: vec![q_chunks[i].clone()],
                    outputs: vec![q32.clone()],
                },
            ));
            let cast_k_name = format!("{prefix}/bgremover/cast_k32_{i}");
            chain.push(node_to_spec(
                encode_node_field(
                    "Cast",
                    &cast_k_name,
                    &[k_chunks[i].clone()],
                    &[k32.clone()],
                    &[("to", i64::from(FLOAT))],
                ),
                NodeMeta {
                    name: cast_k_name,
                    op_type: "Cast".to_string(),
                    inputs: vec![k_chunks[i].clone()],
                    outputs: vec![k32.clone()],
                },
            ));
            let matmul_name = format!("{prefix}/bgremover/head_matmul_{i}");
            chain.push(node_to_spec(
                encode_node_field(
                    "MatMul",
                    &matmul_name,
                    &[q32.clone(), k32.clone()],
                    &[logits.clone()],
                    &[],
                ),
                NodeMeta {
                    name: matmul_name,
                    op_type: "MatMul".to_string(),
                    inputs: vec![q32.clone(), k32.clone()],
                    outputs: vec![logits.clone()],
                },
            ));
            let softmax_name = format!("{prefix}/bgremover/head_softmax_{i}");
            chain.push(node_to_spec(
                encode_node_field(
                    "Softmax",
                    &softmax_name,
                    &[logits.clone()],
                    &[probs32.clone()],
                    &[("axis", -1)],
                ),
                NodeMeta {
                    name: softmax_name,
                    op_type: "Softmax".to_string(),
                    inputs: vec![logits.clone()],
                    outputs: vec![probs32.clone()],
                },
            ));
            let cast_probs_name = format!("{prefix}/bgremover/cast_probs16_{i}");
            chain.push(node_to_spec(
                encode_node_field(
                    "Cast",
                    &cast_probs_name,
                    &[probs32.clone()],
                    &[probs16.clone()],
                    &[("to", i64::from(FLOAT16))],
                ),
                NodeMeta {
                    name: cast_probs_name,
                    op_type: "Cast".to_string(),
                    inputs: vec![probs32.clone()],
                    outputs: vec![probs16.clone()],
                },
            ));
            let matmul1_name = format!("{prefix}/bgremover/head_matmul1_{i}");
            chain.push(node_to_spec(
                encode_node_field(
                    "MatMul",
                    &matmul1_name,
                    &[probs16.clone(), v_chunks[i].clone()],
                    &[attn.clone()],
                    &[],
                ),
                NodeMeta {
                    name: matmul1_name,
                    op_type: "MatMul".to_string(),
                    inputs: vec![probs16.clone(), v_chunks[i].clone()],
                    outputs: vec![attn.clone()],
                },
            ));

            chunk_outputs.push(attn);
        }

        let concat_name = format!("{prefix}/bgremover/concat_heads");
        chain.push(node_to_spec(
            encode_node_field(
                "Concat",
                &concat_name,
                &chunk_outputs,
                &[out_name.clone()],
                &[("axis", 1)],
            ),
            NodeMeta {
                name: concat_name,
                op_type: "Concat".to_string(),
                inputs: chunk_outputs,
                outputs: vec![out_name.clone()],
            },
        ));

        let mut removed_vi_names = HashSet::new();
        removed_vi_names.insert(format!("{prefix}/MatMul_output_0"));
        removed_vi_names.insert(format!("{prefix}/Softmax_output_0"));

        patches.push(LayerPatch {
            new_initializer: encode_split_initializer_field(&split_init, CHUNK_HEADS, chunks),
            mm_name,
            sm_name,
            mm1_name,
            chain,
            new_value_infos,
            removed_vi_names,
        });
    }

    Ok(patches)
}

fn map_patch_error(_model: BackgroundModel, err: String) -> String {
    format!("failed to prepare GPU-compatible BEN3 model: {err}")
}

pub fn patch_model_file(
    src: &Path,
    dst: &Path,
    model: BackgroundModel,
) -> Result<PatchStats, String> {
    let inner = || -> Result<PatchStats, String> {
        let data =
            std::fs::read(src).map_err(|err| format!("failed to read source model: {err}"))?;
        let model_fields = parse_fields(&data)?;
        let graph_field = model_fields
            .iter()
            .find(|field| field.number == 7 && field.wire == 2)
            .ok_or_else(|| "model proto has no graph".to_string())?;
        let graph_fields = parse_fields(graph_field.payload)?;

        let mut original_nodes = Vec::new();
        let mut init_fields: Vec<Cow<'_, [u8]>> = Vec::new();
        let mut init_names: HashSet<String> = HashSet::new();
        let mut value_info_raw: Vec<(String, &[u8])> = Vec::new();
        let mut value_info_meta: HashMap<String, ValueInfoMeta> = HashMap::new();
        let mut graph_input_names: HashSet<String> = HashSet::new();
        let mut other_fields: Vec<&[u8]> = Vec::new();

        for field in &graph_fields {
            match (field.number, field.wire) {
                (1, 2) => {
                    let meta = parse_node_meta(field.payload)?;
                    original_nodes.push(NodeSpec {
                        raw: Cow::Borrowed(field.raw),
                        meta,
                    });
                }
                (5, 2) => {
                    init_fields.push(Cow::Borrowed(field.raw));
                    let meta = parse_fields(field.payload)?;
                    if let Some(name_field) = meta.iter().find(|f| f.number == 8 && f.wire == 2) {
                        init_names.insert(string_field(name_field)?);
                    }
                }
                (13, 2) => {
                    let meta = parse_value_info_meta(field.payload)?;
                    value_info_raw.push((meta.name.clone(), field.raw));
                    value_info_meta.insert(meta.name.clone(), meta);
                }
                (11, 2) => {
                    let meta = parse_value_info_meta(field.payload)?;
                    graph_input_names.insert(meta.name);
                    other_fields.push(field.raw);
                }
                _ => other_fields.push(field.raw),
            }
        }

        let patches = build_layer_patches(&original_nodes, &value_info_meta)?;
        let patch_by_mm_name: HashMap<&str, &LayerPatch> = patches
            .iter()
            .map(|patch| (patch.mm_name.as_str(), patch))
            .collect();
        let removed_node_names: HashSet<&str> = patches
            .iter()
            .flat_map(|patch| {
                [
                    patch.mm_name.as_str(),
                    patch.sm_name.as_str(),
                    patch.mm1_name.as_str(),
                ]
            })
            .collect();
        let removed_vi_names: HashSet<&str> = patches
            .iter()
            .flat_map(|patch| patch.removed_vi_names.iter().map(String::as_str))
            .collect();

        let mut nodes: Vec<NodeSpec> = Vec::new();
        for node in original_nodes {
            if let Some(patch) = patch_by_mm_name.get(node.meta.name.as_str()) {
                nodes.extend(patch.chain.iter().map(|new_node| NodeSpec {
                    raw: Cow::Borrowed(new_node.raw.as_ref()),
                    meta: NodeMeta {
                        name: new_node.meta.name.clone(),
                        op_type: new_node.meta.op_type.clone(),
                        inputs: new_node.meta.inputs.clone(),
                        outputs: new_node.meta.outputs.clone(),
                    },
                }));
                continue;
            }
            if removed_node_names.contains(node.meta.name.as_str()) {
                continue;
            }
            nodes.push(node);
        }

        let mut initializers: Vec<Cow<'_, [u8]>> = init_fields;
        for patch in &patches {
            let fields = parse_fields(&patch.new_initializer)?;
            if let Some(field) = fields.first() {
                let payload = parse_fields(field.payload)?;
                if let Some(name_field) = payload.iter().find(|f| f.number == 8 && f.wire == 2) {
                    init_names.insert(string_field(name_field)?);
                }
            }
            initializers.push(Cow::Owned(patch.new_initializer.clone()));
        }

        let mut value_infos: Vec<Cow<'_, [u8]>> = value_info_raw
            .into_iter()
            .filter(|(name, _)| !removed_vi_names.contains(name.as_str()))
            .map(|(_, raw)| Cow::Borrowed(raw))
            .collect();
        for patch in &patches {
            for vi in &patch.new_value_infos {
                value_infos.push(Cow::Owned(vi.clone()));
            }
        }

        let mut init_names = init_names;
        init_names.extend(graph_input_names);

        let mut produced_by: HashMap<String, usize> = HashMap::new();
        for (idx, node) in nodes.iter().enumerate() {
            for output in &node.meta.outputs {
                if output.is_empty() {
                    continue;
                }
                if produced_by.insert(output.clone(), idx).is_some() {
                    return Err(format!("duplicate tensor output '{output}' after patching"));
                }
            }
        }

        let mut indeg = vec![0usize; nodes.len()];
        let mut outgoing = vec![Vec::new(); nodes.len()];
        for (idx, node) in nodes.iter().enumerate() {
            let mut deps = HashSet::new();
            for input in &node.meta.inputs {
                if input.is_empty() || init_names.contains(input) {
                    continue;
                }
                let Some(&dep) = produced_by.get(input) else {
                    return Err(format!(
                        "missing producer for tensor '{input}' used by '{}'",
                        node.meta.name
                    ));
                };
                if dep != idx {
                    deps.insert(dep);
                }
            }
            indeg[idx] = deps.len();
            for dep in deps {
                outgoing[dep].push(idx);
            }
        }

        let mut heap: BinaryHeap<Reverse<usize>> = indeg
            .iter()
            .enumerate()
            .filter_map(|(idx, &deg)| (deg == 0).then_some(Reverse(idx)))
            .collect();
        let mut order = Vec::with_capacity(nodes.len());
        while let Some(Reverse(idx)) = heap.pop() {
            order.push(idx);
            for &next in &outgoing[idx] {
                indeg[next] -= 1;
                if indeg[next] == 0 {
                    heap.push(Reverse(next));
                }
            }
        }
        if order.len() != nodes.len() {
            return Err("patched graph contains a cycle".to_string());
        }
        let sorted_nodes: Vec<&NodeSpec> = order.iter().map(|&idx| &nodes[idx]).collect();

        let nodes_len: usize = sorted_nodes.iter().map(|node| node.raw.len()).sum();
        let other_len: usize = other_fields.iter().map(|raw| raw.len()).sum();
        let initializers_len: usize = initializers.iter().map(|raw| raw.len()).sum();
        let value_infos_len: usize = value_infos.iter().map(|raw| raw.len()).sum();
        let graph_payload_len = nodes_len + other_len + initializers_len + value_infos_len;

        let parent = dst
            .parent()
            .ok_or_else(|| "destination model path has no parent directory".to_string())?;
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create model directory: {err}"))?;
        let filename = dst
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "invalid destination model filename".to_string())?;
        let tmp_path = dst.with_file_name(format!("{filename}.patch.tmp"));
        let _ = std::fs::remove_file(&tmp_path);

        let write_result = (|| -> Result<(), String> {
            let file = File::create(&tmp_path)
                .map_err(|err| format!("failed to create patched model file: {err}"))?;
            let mut writer = BufWriter::new(file);
            for field in &model_fields {
                if field.number == 7 && field.wire == 2 {
                    let mut key = Vec::new();
                    write_key(&mut key, 7, 2);
                    write_varint(&mut key, graph_payload_len as u64);
                    writer
                        .write_all(&key)
                        .map_err(|err| format!("failed to write patched model: {err}"))?;
                    for node in &sorted_nodes {
                        writer
                            .write_all(&node.raw)
                            .map_err(|err| format!("failed to write patched model: {err}"))?;
                    }
                    for raw in &other_fields {
                        writer
                            .write_all(raw)
                            .map_err(|err| format!("failed to write patched model: {err}"))?;
                    }
                    for raw in &initializers {
                        writer
                            .write_all(raw)
                            .map_err(|err| format!("failed to write patched model: {err}"))?;
                    }
                    for raw in &value_infos {
                        writer
                            .write_all(raw)
                            .map_err(|err| format!("failed to write patched model: {err}"))?;
                    }
                } else {
                    writer
                        .write_all(field.raw)
                        .map_err(|err| format!("failed to write patched model: {err}"))?;
                }
            }
            writer
                .flush()
                .map_err(|err| format!("failed to flush patched model: {err}"))?;
            writer
                .into_inner()
                .map_err(|err| format!("failed to finalize patched model: {err}"))?
                .sync_all()
                .map_err(|err| format!("failed to sync patched model: {err}"))?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }

        match std::fs::remove_file(dst) {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(format!("failed to replace existing model file: {err}"));
            }
        }
        std::fs::rename(&tmp_path, dst).map_err(|err| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("failed to finalize patched model file: {err}")
        })?;

        Ok(PatchStats {
            layers: patches.len(),
            nodes: sorted_nodes.len(),
        })
    };

    inner().map_err(|err| map_patch_error(model, err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_split_initializer_with_expected_fields() {
        let raw = encode_split_initializer_field("split", 1, 12);
        let fields = parse_fields(&raw).unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].number, 5);
        let tensor = parse_fields(fields[0].payload).unwrap();
        let name = tensor
            .iter()
            .find(|f| f.number == 8 && f.wire == 2)
            .unwrap();
        assert_eq!(string_field(name).unwrap(), "split");
        let data_type = tensor
            .iter()
            .find(|f| f.number == 2 && f.wire == 0)
            .unwrap();
        assert_eq!(data_type.varint, u64::from(INT64));
    }

    #[test]
    fn encodes_value_info_shape() {
        let raw = encode_value_info_field("x", FLOAT, &[1, 12, 4, 5]);
        let fields = parse_fields(&raw).unwrap();
        assert_eq!(fields[0].number, 13);
        let meta = parse_value_info_meta(fields[0].payload).unwrap();
        assert_eq!(meta.name, "x");
        assert_eq!(meta.elem_type, Some(FLOAT));
        assert_eq!(meta.shape, vec![Some(1), Some(12), Some(4), Some(5)]);
    }

    #[test]
    fn patches_external_ben3_model_when_configured() {
        let Ok(src) = std::env::var("BEN3_MODEL_PATCH_TEST_SRC") else {
            return;
        };
        let dst =
            std::env::var("BEN3_MODEL_PATCH_TEST_DST").unwrap_or_else(|_| format!("{src}.patched"));
        let stats = patch_model_file(Path::new(&src), Path::new(&dst), BackgroundModel::Ben3)
            .expect("patch should succeed");
        assert_eq!(stats.layers, 11);
        assert!(Path::new(&dst).is_file());
    }
}
