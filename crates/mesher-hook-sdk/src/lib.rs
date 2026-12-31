// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! **Deprecated: use [`mesher_intake_sdk`].** What mesher called a hook is
//! now an *intake*, and the SDK took the new name.
//!
//! This crate only re-exports the new one, so a hook written against it
//! keeps compiling with no change. To move it, depend on
//! `mesher-intake-sdk` and write `mesher_intake_sdk` where the source says
//! `mesher_hook_sdk`: every type and function keeps its name, and the wasm
//! interface is the same.

pub use mesher_intake_sdk::*;
