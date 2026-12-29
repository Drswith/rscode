//! Shared rendering and navigation contracts from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//! These checks exercise the native task output, VT, Markdown, diff and DAP
//! surfaces. They do not implement a test controller or fabricate result rows.
#[path = "rokartur/testing_extra/output.rs"]
mod output;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
