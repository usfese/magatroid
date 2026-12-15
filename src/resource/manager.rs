use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::{HashMap, HashSet},
    error::Error,
    fmt, io,
    ops::Deref,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use super::{ResourcePath, ResourceSource, path::valid_mount};

type CacheKey = (TypeId, PathBuf);
type LoadingKey = (String, CacheKey);

/// 资源加载或挂载失败的原因。
#[derive(Debug)]
pub enum ResourceError {
    InvalidPath(String),
    DuplicateMount(String),
    MountNotFound(String),
    Io { path: PathBuf, source: io::Error },
    Decode { path: ResourcePath, message: String },
    CyclicDependency(ResourcePath),
}

impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(f, "无效资源路径：{path}"),
            Self::DuplicateMount(name) => write!(f, "挂载点已存在：{name}"),
            Self::MountNotFound(name) => write!(f, "挂载点不存在：{name}"),
            Self::Io { path, source } => write!(f, "访问 {} 失败：{source}", path.display()),
            Self::Decode { path, message } => write!(f, "解析 {path} 失败：{message}"),
            Self::CyclicDependency(path) => write!(f, "资源依赖成环：{path}"),
        }
    }
}

impl Error for ResourceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// 可从文件数据同步加载的资源。
pub trait Resource: Any + Send + Sync + Sized {
    /// 解析数据；通过 `context` 加载相对于本文件的依赖。
    fn load(context: &mut LoadContext<'_>, bytes: Vec<u8>) -> Result<Self, ResourceError>;
}

/// 共享资源的类型化句柄。
#[derive(Debug)]
pub struct Handle<T>(Arc<T>);

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Deref for Handle<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> Handle<T> {
    /// 判断两个句柄是否指向同一个资源。
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// 未解析的文件字节。
#[derive(Debug)]
pub struct Blob(Vec<u8>);

impl Blob {
    /// 借用文件内容。
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Resource for Blob {
    fn load(_: &mut LoadContext<'_>, bytes: Vec<u8>) -> Result<Self, ResourceError> {
        Ok(Self(bytes))
    }
}

impl Resource for String {
    fn load(context: &mut LoadContext<'_>, bytes: Vec<u8>) -> Result<Self, ResourceError> {
        String::from_utf8(bytes).map_err(|error| ResourceError::Decode {
            path: context.path.clone(),
            message: error.to_string(),
        })
    }
}

struct Mount {
    source: Box<dyn ResourceSource>,
    cache: HashMap<CacheKey, Arc<dyn Any + Send + Sync>>,
}

/// 管理挂载来源和已加载资源。资源加载在调用线程同步进行。
#[derive(Default)]
pub struct ResourceManager {
    mounts: HashMap<String, Mount>,
    loading: Rc<RefCell<HashSet<LoadingKey>>>,
}

/// 供资源加载器访问当前路径及其依赖。
pub struct LoadContext<'a> {
    manager: &'a mut ResourceManager,
    path: ResourcePath,
}

impl LoadContext<'_> {
    /// 返回正在加载的资源路径。
    pub fn path(&self) -> &ResourcePath {
        &self.path
    }

    /// 相对于当前文件所在目录加载依赖。
    pub fn load_relative<T: Resource>(&mut self, path: &str) -> Result<Handle<T>, ResourceError> {
        let path = self.path.resolve(path)?;
        self.manager.load_path(&path)
    }
}

struct LoadingGuard {
    loading: Rc<RefCell<HashSet<LoadingKey>>>,
    key: LoadingKey,
}

impl Drop for LoadingGuard {
    fn drop(&mut self) {
        self.loading.borrow_mut().remove(&self.key);
    }
}

impl ResourceManager {
    /// 创建没有挂载点的资源管理器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 挂载资源来源；名称只能包含 ASCII 字母、数字、下划线和连字符。
    pub fn mount<S: ResourceSource + 'static>(
        &mut self,
        name: &str,
        source: S,
    ) -> Result<(), ResourceError> {
        if !valid_mount(name) {
            return Err(ResourceError::InvalidPath(name.into()));
        }
        if self.mounts.contains_key(name) {
            return Err(ResourceError::DuplicateMount(name.into()));
        }
        self.mounts.insert(
            name.into(),
            Mount {
                source: Box::new(source),
                cache: HashMap::new(),
            },
        );
        Ok(())
    }

    /// 卸载来源并丢弃其缓存；已持有的资源句柄仍然有效。
    pub fn unmount(&mut self, name: &str) -> bool {
        self.mounts.remove(name).is_some()
    }

    /// 同步加载资源；同一挂载点、路径和类型的请求共享缓存。
    pub fn load<T: Resource>(&mut self, path: &str) -> Result<Handle<T>, ResourceError> {
        self.load_path(&ResourcePath::parse(path)?)
    }

    fn load_path<T: Resource>(&mut self, path: &ResourcePath) -> Result<Handle<T>, ResourceError> {
        let key = (TypeId::of::<T>(), path.relative().to_owned());
        let mount = self
            .mounts
            .get_mut(path.mount())
            .ok_or_else(|| ResourceError::MountNotFound(path.mount().into()))?;
        if let Some(value) = mount.cache.get(&key) {
            let value = Arc::clone(value)
                .downcast::<T>()
                .expect("资源缓存类型与键不一致");
            return Ok(Handle(value));
        }
        let loading_key = (path.mount().to_owned(), key.clone());
        if !self.loading.borrow_mut().insert(loading_key.clone()) {
            return Err(ResourceError::CyclicDependency(path.clone()));
        }
        let _guard = LoadingGuard {
            loading: Rc::clone(&self.loading),
            key: loading_key,
        };
        let bytes = mount
            .source
            .read(path.relative())
            .map_err(|source| ResourceError::Io {
                path: PathBuf::from(path.to_string()),
                source,
            })?;
        let mut context = LoadContext {
            manager: self,
            path: path.clone(),
        };
        let value = Arc::new(T::load(&mut context, bytes)?);
        let mount = context
            .manager
            .mounts
            .get_mut(path.mount())
            .expect("加载期间挂载点不可变更");
        mount.cache.insert(key, value.clone());
        Ok(Handle(value))
    }

    /// 清理不再被外部句柄或其他资源引用的缓存项，返回清理数量。
    pub fn clear_unused(&mut self) -> usize {
        let mut total = 0;
        loop {
            let mut removed = 0;
            for mount in self.mounts.values_mut() {
                let before = mount.cache.len();
                mount.cache.retain(|_, value| Arc::strong_count(value) > 1);
                removed += before - mount.cache.len();
            }
            total += removed;
            if removed == 0 {
                return total;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource::DirectorySource;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("magatroid-resource-{}-{id}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn write(&self, path: &str, contents: &[u8]) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    struct Material {
        texture: Handle<Blob>,
    }

    impl Resource for Material {
        fn load(context: &mut LoadContext<'_>, bytes: Vec<u8>) -> Result<Self, ResourceError> {
            let path = std::str::from_utf8(&bytes).map_err(|error| ResourceError::Decode {
                path: context.path().clone(),
                message: error.to_string(),
            })?;
            Ok(Self {
                texture: context.load_relative(path)?,
            })
        }
    }

    struct Recursive;

    impl Resource for Recursive {
        fn load(context: &mut LoadContext<'_>, bytes: Vec<u8>) -> Result<Self, ResourceError> {
            let path = std::str::from_utf8(&bytes).map_err(|error| ResourceError::Decode {
                path: context.path().clone(),
                message: error.to_string(),
            })?;
            context.load_relative::<Recursive>(path)?;
            Ok(Self)
        }
    }

    #[test]
    fn loads_relative_dependencies_and_clears_unused_cache() {
        let dir = TestDir::new();
        dir.write("models/hero.mat", b"../textures/body.bin");
        dir.write("textures/body.bin", b"texture");
        let mut manager = ResourceManager::new();
        manager
            .mount("game", DirectorySource::new(&dir.0).unwrap())
            .unwrap();
        let model = manager.load::<Material>("game:/models/hero.mat").unwrap();
        let texture = manager.load::<Blob>("game:/textures/./body.bin").unwrap();
        assert_eq!(model.texture.as_bytes(), b"texture");
        assert!(model.texture.ptr_eq(&texture));
        assert_eq!(manager.clear_unused(), 0);
        drop((model, texture));
        assert_eq!(manager.clear_unused(), 2);
        dir.write("textures/body.bin", b"changed");
        assert_eq!(
            manager
                .load::<Blob>("game:/textures/body.bin")
                .unwrap()
                .as_bytes(),
            b"changed"
        );
    }

    #[test]
    fn unmount_retains_handles_and_remount_does_not_reuse_old_cache() {
        let first = TestDir::new();
        let second = TestDir::new();
        first.write("asset", b"first");
        second.write("asset", b"second");
        let mut manager = ResourceManager::new();
        manager
            .mount("game", DirectorySource::new(&first.0).unwrap())
            .unwrap();
        assert!(matches!(
            manager.mount("game", DirectorySource::new(&second.0).unwrap()),
            Err(ResourceError::DuplicateMount(_))
        ));
        let old = manager.load::<Blob>("game:/asset").unwrap();
        assert!(manager.unmount("game"));
        assert!(matches!(
            manager.load::<Blob>("game:/asset"),
            Err(ResourceError::MountNotFound(_))
        ));
        manager
            .mount("game", DirectorySource::new(&second.0).unwrap())
            .unwrap();
        let new = manager.load::<Blob>("game:/asset").unwrap();
        assert_eq!(old.as_bytes(), b"first");
        assert_eq!(new.as_bytes(), b"second");
        assert!(!old.ptr_eq(&new));
    }

    #[test]
    fn zip_source_loads_dependencies_and_remounts_without_stale_cache() {
        use crate::resource::ZipSource;
        use std::io::Write;
        use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

        let dir = TestDir::new();
        let archive = dir.0.join("assets.zip");
        let mut writer = ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file("models/hero.mat", options).unwrap();
        writer.write_all(b"../textures/body.bin").unwrap();
        writer.start_file("textures/body.bin", options).unwrap();
        writer.write_all(b"zip-texture").unwrap();
        writer.finish().unwrap();

        dir.write("textures/body.bin", b"directory-texture");
        let mut manager = ResourceManager::new();
        manager
            .mount("game", ZipSource::new(&archive).unwrap())
            .unwrap();
        let model = manager.load::<Material>("game:/models/hero.mat").unwrap();
        let texture = manager.load::<Blob>("game:/textures/body.bin").unwrap();
        assert!(model.texture.ptr_eq(&texture));
        assert_eq!(texture.as_bytes(), b"zip-texture");
        assert!(
            matches!(manager.load::<Blob>("game:/missing"), Err(ResourceError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound)
        );

        assert!(manager.unmount("game"));
        manager
            .mount("game", DirectorySource::new(&dir.0).unwrap())
            .unwrap();
        let new = manager.load::<Blob>("game:/textures/body.bin").unwrap();
        assert_eq!(new.as_bytes(), b"directory-texture");
        assert_eq!(texture.as_bytes(), b"zip-texture");
        assert!(!texture.ptr_eq(&new));
    }

    #[test]
    fn custom_source_is_used_only_on_cache_miss() {
        use std::cell::Cell;
        use std::path::Path;

        struct MemorySource(Rc<Cell<usize>>);
        impl ResourceSource for MemorySource {
            fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
                self.0.set(self.0.get() + 1);
                if path == Path::new("value") {
                    Ok(b"memory".to_vec())
                } else {
                    Err(io::ErrorKind::NotFound.into())
                }
            }
        }

        let reads = Rc::new(Cell::new(0));
        let mut manager = ResourceManager::new();
        manager
            .mount("memory", MemorySource(Rc::clone(&reads)))
            .unwrap();
        let first = manager.load::<Blob>("memory:/value").unwrap();
        let second = manager.load::<Blob>("memory:/value").unwrap();
        assert!(first.ptr_eq(&second));
        assert_eq!(first.as_bytes(), b"memory");
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn load_failure_does_not_poison_cache() {
        let dir = TestDir::new();
        dir.write("asset.mat", b"missing");
        let mut manager = ResourceManager::new();
        manager
            .mount("game", DirectorySource::new(&dir.0).unwrap())
            .unwrap();
        assert!(matches!(
            manager.load::<Material>("game:/asset.mat"),
            Err(ResourceError::Io { .. })
        ));
        dir.write("missing", b"ready");
        assert_eq!(
            manager
                .load::<Material>("game:/asset.mat")
                .unwrap()
                .texture
                .as_bytes(),
            b"ready"
        );
    }

    #[test]
    fn cycles_are_reported_and_can_be_retried() {
        let dir = TestDir::new();
        dir.write("one", b"two");
        dir.write("two", b"one");
        let mut manager = ResourceManager::new();
        manager
            .mount("game", DirectorySource::new(&dir.0).unwrap())
            .unwrap();
        assert!(matches!(
            manager.load::<Recursive>("game:/one"),
            Err(ResourceError::CyclicDependency(_))
        ));
        assert!(matches!(
            manager.load::<Recursive>("game:/one"),
            Err(ResourceError::CyclicDependency(_))
        ));
    }

    #[test]
    fn invalid_paths_and_invalid_utf8_are_rejected() {
        let dir = TestDir::new();
        dir.write("binary", &[0xff]);
        let mut manager = ResourceManager::new();
        manager
            .mount("game", DirectorySource::new(&dir.0).unwrap())
            .unwrap();
        for path in [
            "game:/../secret",
            "game://absolute",
            "game:/",
            "game:/a\\\\b",
            "game:/a:foo",
        ] {
            assert!(
                matches!(
                    manager.load::<Blob>(path),
                    Err(ResourceError::InvalidPath(_))
                ),
                "{path}"
            );
        }
        assert!(matches!(
            manager.load::<String>("game:/binary"),
            Err(ResourceError::Decode { .. })
        ));
        assert_eq!(
            manager.load::<Blob>("game:/binary").unwrap().as_bytes(),
            &[0xff]
        );
    }
}
