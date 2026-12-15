use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

use super::ResourceError;

/// 挂载点内的资源路径，例如 `game:/models/hero.gltf`。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourcePath {
    mount: String,
    relative: PathBuf,
}

impl ResourcePath {
    /// 解析资源路径。路径必须包含挂载点，且不能越过挂载根目录。
    pub fn parse(value: &str) -> Result<Self, ResourceError> {
        let (mount, path) = value
            .split_once(":/")
            .ok_or_else(|| ResourceError::InvalidPath(value.into()))?;
        if !valid_mount(mount) {
            return Err(ResourceError::InvalidPath(value.into()));
        }
        Ok(Self {
            mount: mount.into(),
            relative: normalize(PathBuf::new(), path)?,
        })
    }

    /// 从当前文件所在目录解析相对依赖路径。
    pub fn resolve(&self, relative: &str) -> Result<Self, ResourceError> {
        let base = self.relative.parent().unwrap_or(Path::new(""));
        Ok(Self {
            mount: self.mount.clone(),
            relative: normalize(base.to_path_buf(), relative)?,
        })
    }

    /// 返回挂载点名称。
    pub fn mount(&self) -> &str {
        &self.mount
    }

    /// 返回挂载点内的相对路径。
    pub fn relative(&self) -> &Path {
        &self.relative
    }
}

impl fmt::Display for ResourcePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:/{}", self.mount, self.relative.display())
    }
}

pub(super) fn valid_mount(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn normalize(mut base: PathBuf, path: &str) -> Result<PathBuf, ResourceError> {
    if path.is_empty() || path.contains(['\\', ':']) {
        return Err(ResourceError::InvalidPath(path.into()));
    }
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => base.push(part),
            Component::CurDir => {}
            Component::ParentDir if base.pop() => {}
            _ => return Err(ResourceError::InvalidPath(path.into())),
        }
    }
    if base.as_os_str().is_empty() {
        return Err(ResourceError::InvalidPath(path.into()));
    }
    Ok(base)
}
