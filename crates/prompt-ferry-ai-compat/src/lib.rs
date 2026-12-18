pub mod openai_compat;
pub mod stream_text;
pub mod upstream_error;

pub use upstream_error::{MappedInvalid, map_upstream_invalid_request};
