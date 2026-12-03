//! Pure-Rust Flexbox layout engine with Per-Monitor DPI v2 scaling for Amaterasu.
//!
//! Computes device-independent pixel (DIP) rectangles via [`compute_layout`] and
//! translates them into physical pixel coordinates using [`amaterasu_core::DpiScale`].
//!
//! # Example
//!
//! ```rust
//! use amaterasu_core::{Edges, Size};
//! use amaterasu_layout::{LayoutNode, LayoutStyle, compute_layout};
//!
//! let root = LayoutNode::new(
//!     1,
//!     LayoutStyle {
//!         padding: Edges::all(10.0),
//!         ..Default::default()
//!     },
//!     Size::ZERO,
//! )
//! .with_children(vec![LayoutNode::new(
//!     2,
//!     LayoutStyle {
//!         flex_grow: 1.0,
//!         ..Default::default()
//!     },
//!     Size::ZERO,
//! )]);
//!
//! let result = compute_layout(&root, Size::new(200.0, 100.0));
//! let child = result.rect(2).expect("child layout");
//! assert_eq!(child.width, 180.0);
//! assert_eq!(child.height, 80.0);
//! ```

pub mod engine;
pub mod style;

pub use engine::{LayoutNode, LayoutResult, compute_layout};
pub use style::{AlignItems, Dimension, FlexDirection, JustifyContent, LayoutStyle};
