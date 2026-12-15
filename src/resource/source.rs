//! 可挂载的目录和 ZIP 资源来源。

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use zip::ZipArchive;
use zip::result::ZipError;

/// 按相对路径读取资源的来源。
pub trait ResourceSource {
    /// 读取资源的完整内容。
    ///
    /// 路径须由调用方验证为非空相对路径。
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>>;
}

/// 以固定目录为根的资源来源。
///
/// 符号链接可以指向根目录之外，不能作为不可信路径的安全沙箱。
pub struct DirectorySource {
    root: PathBuf,
}

impl DirectorySource {
    /// 打开目录，并固定其绝对根路径。
    ///
    /// 目录不存在或无法访问时返回相应的 I/O 错误。
    pub fn new(path: impl AsRef<Path>) -> io::Result<Self> {
        let root = fs::canonicalize(path)?;
        if !fs::metadata(&root)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "资源根路径不是目录",
            ));
        }
        Ok(Self { root })
    }
}

impl ResourceSource for DirectorySource {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(self.root.join(path))
    }
}

/// 保持归档目录已解析状态的 ZIP 资源来源。
///
/// 支持未压缩和 Deflate 条目；读取时将整个条目载入内存。
pub struct ZipSource {
    archive: ZipArchive<File>,
}

impl ZipSource {
    /// 打开 ZIP 文件并解析归档目录。
    ///
    /// 文件无法打开或归档无效时返回相应错误。
    pub fn new(path: impl AsRef<Path>) -> io::Result<Self> {
        let archive = ZipArchive::new(File::open(path)?).map_err(zip_error)?;
        Ok(Self { archive })
    }
}

impl ResourceSource for ZipSource {
    fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        let mut name = String::new();
        for component in path.components() {
            let part = component.as_os_str().to_str().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "ZIP 条目路径不是有效的 UTF-8")
            })?;
            if !name.is_empty() {
                name.push('/');
            }
            name.push_str(part);
        }
        let mut entry = self.archive.by_name(&name).map_err(zip_error)?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

fn zip_error(error: ZipError) -> io::Error {
    match error {
        ZipError::Io(error) => error,
        ZipError::FileNotFound => io::Error::new(io::ErrorKind::NotFound, error),
        error => io::Error::new(io::ErrorKind::InvalidData, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            loop {
                let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir()
                    .join(format!("magatroid-source-{}-{id}", std::process::id()));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("无法创建测试目录：{error}"),
                }
            }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn directory_reads_relative_path_and_reports_missing() {
        let dir = TestDir::new();
        fs::create_dir(dir.0.join("nested")).unwrap();
        fs::write(dir.0.join("nested/data"), "目录内容\0").unwrap();
        let mut source = DirectorySource::new(&dir.0).unwrap();
        assert_eq!(
            source.read(Path::new("nested/data")).unwrap(),
            "目录内容\0".as_bytes()
        );
        assert_eq!(
            source.read(Path::new("missing")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn zip_reads_stored_and_deflated_entries_and_reports_missing() {
        let dir = TestDir::new();
        let path = dir.0.join("resources.zip");
        let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
        for (name, method, data) in [
            (
                "nested/stored",
                CompressionMethod::Stored,
                "未压缩内容".as_bytes(),
            ),
            (
                "nested/deflated",
                CompressionMethod::Deflated,
                "压缩内容压缩内容压缩内容".as_bytes(),
            ),
        ] {
            writer
                .start_file(
                    name,
                    SimpleFileOptions::default().compression_method(method),
                )
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();

        let mut source = ZipSource::new(&path).unwrap();
        assert_eq!(
            source
                .read(Path::new("nested").join("stored").as_path())
                .unwrap(),
            "未压缩内容".as_bytes()
        );
        assert_eq!(
            source
                .read(Path::new("nested").join("deflated").as_path())
                .unwrap(),
            "压缩内容压缩内容压缩内容".as_bytes()
        );
        assert_eq!(
            source.read(Path::new("missing")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn zip_rejects_corrupt_archive_with_error_cause() {
        let dir = TestDir::new();
        let path = dir.0.join("broken.zip");
        fs::write(&path, "不是 ZIP 归档").unwrap();
        let error = match ZipSource::new(&path) {
            Ok(_) => panic!("损坏的归档不应打开成功"),
            Err(error) => error,
        };
        assert_ne!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.get_ref().is_some());
    }
}
