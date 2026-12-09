//! HCI user channel: passive LE scan (legacy and extended) and H4 capture. The only crate allowed to use `unsafe`; runs only inside `bluewatch-hci`.
//!
//! See `RUST_PORT_PLAN.md` §3 for this crate's role.
#![deny(clippy::undocumented_unsafe_blocks, unsafe_op_in_unsafe_fn)]
#![deny(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
