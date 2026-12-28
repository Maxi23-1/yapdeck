//! HTTP access shared by every source.

mod cache;
mod guard;
mod http;

pub(crate) use cache::Cache;
pub(crate) use guard::{has_suffix, parse_public};
pub(crate) use http::{hash, too_large, Http};
