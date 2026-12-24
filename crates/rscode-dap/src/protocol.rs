//! Pure JSON-to-event decoders for Debug Adapter Protocol (DAP) responses and events.

use std::path::PathBuf;

use serde_json::Value;

use crate::launch::strip_windows_verbatim_str;
use crate::{DapBreakpoint, DapEvent, DapScope, DapStackFrame, DapThread, DapVariable};

pub(crate) fn extract_error_message(msg: &Value) -> String {
    msg.get("body")
        .and_then(|b| b.get("error"))
        .and_then(|e| e.get("format"))
        .and_then(Value::as_str)
        .or_else(|| msg.get("message").and_then(Value::as_str))
        .unwrap_or("DAP request failed")
        .to_owned()
}

pub(crate) fn parse_breakpoints(body: &Value) -> Vec<DapBreakpoint> {
    body.get("breakpoints")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| DapBreakpoint {
                    id: v.get("id").and_then(Value::as_i64),
                    verified: v.get("verified").and_then(Value::as_bool).unwrap_or(false),
                    message: v.get("message").and_then(Value::as_str).map(str::to_owned),
                    line: v
                        .get("line")
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok()),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_threads(body: &Value) -> Vec<DapThread> {
    body.get("threads")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|t| DapThread {
                    id: t.get("id").and_then(Value::as_i64).unwrap_or(0),
                    name: t
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("thread")
                        .to_owned(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_stack_frames(body: &Value) -> Vec<DapStackFrame> {
    body.get("stackFrames")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| DapStackFrame {
                    id: v.get("id").and_then(Value::as_i64).unwrap_or(0),
                    name: v
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("<frame>")
                        .to_owned(),
                    source: v
                        .get("source")
                        .and_then(|s| s.get("path"))
                        .and_then(Value::as_str)
                        .map(|p| PathBuf::from(strip_windows_verbatim_str(p))),
                    line: v
                        .get("line")
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(0),
                    col: v
                        .get("column")
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_scopes(body: &Value) -> Vec<DapScope> {
    body.get("scopes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| DapScope {
                    name: v
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Scope")
                        .to_owned(),
                    variables_ref: v
                        .get("variablesReference")
                        .and_then(Value::as_i64)
                        .unwrap_or(0),
                    expensive: v.get("expensive").and_then(Value::as_bool).unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_variables(body: &Value) -> Vec<DapVariable> {
    body.get("variables")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| DapVariable {
                    name: v
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    value: v
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    var_type: v.get("type").and_then(Value::as_str).map(str::to_owned),
                    variables_ref: v
                        .get("variablesReference")
                        .and_then(Value::as_i64)
                        .unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn parse_evaluate(req_id: u64, body: &Value) -> DapEvent {
    DapEvent::EvaluateResolved {
        req_id,
        result: body
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        var_type: body.get("type").and_then(Value::as_str).map(str::to_owned),
        variables_ref: body
            .get("variablesReference")
            .and_then(Value::as_i64)
            .unwrap_or(0),
    }
}

pub(crate) fn parse_stopped_event(body: &Value) -> DapEvent {
    DapEvent::Stopped {
        thread_id: body.get("threadId").and_then(Value::as_i64).unwrap_or(0),
        reason: body
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("stopped")
            .to_owned(),
        description: body
            .get("description")
            .or_else(|| body.get("text"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        source: body
            .get("source")
            .and_then(|s| s.get("path"))
            .and_then(Value::as_str)
            .map(|p| PathBuf::from(strip_windows_verbatim_str(p))),
        line: body
            .get("line")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok()),
        col: body
            .get("column")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok()),
    }
}

pub(crate) fn parse_output_event(body: &Value) -> DapEvent {
    DapEvent::Output {
        category: body
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("console")
            .to_owned(),
        text: body
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    }
}
