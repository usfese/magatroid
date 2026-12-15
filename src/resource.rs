//! 同步资源加载、目录挂载与缓存。

mod manager;
mod path;

pub use manager::{Blob, Handle, LoadContext, Resource, ResourceError, ResourceManager};
pub use path::ResourcePath;
