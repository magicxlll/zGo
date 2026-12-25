//! On-disk snapshot of the index so searches work immediately after launch and rescans only
//! re-read files whose size or modification time changed.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::config::SearchConfig;
use crate::table::FileTable;

const MAGIC: &[u8; 8] = b"ZGOIDX01";
/// Upper bound for one stored string; larger values mean the file is damaged.
const MAX_STRING: u32 = 1 << 20;
const NO_CONTENT: u32 = u32::MAX;

/// Default location of the index snapshot, next to `search.json`.
pub fn cache_path() -> PathBuf {
    SearchConfig::config_path().with_file_name("search_index.bin")
}

/// Settings that decide what the index contains; a snapshot is only valid for the same scope.
fn scope_of(config: &SearchConfig) -> String {
    format!(
        "{:?}|{:?}|{}|{}|{}",
        config.roots,
        config.excluded_dirs,
        config.index_contents,
        config.max_content_kb,
        config.max_files
    )
}

fn put_str(out: &mut impl Write, s: &str) -> io::Result<()> {
    let len = u32::try_from(s.len()).map_err(io::Error::other)?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(s.as_bytes())
}

fn get<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buf = [0u8; N];
    input.read_exact(&mut buf)?;
    Ok(buf)
}

fn get_u32(input: &mut impl Read) -> io::Result<u32> {
    Ok(u32::from_le_bytes(get(input)?))
}

fn get_str(input: &mut impl Read, len: u32) -> io::Result<String> {
    if len > MAX_STRING {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buf = vec![0u8; len as usize];
    input.read_exact(&mut buf)?;
    String::from_utf8(buf).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Atomically writes `table` to `path`, readable only by the current user where supported.
pub fn save_table(path: &Path, config: &SearchConfig, table: &FileTable) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let written = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = BufWriter::new(options.open(&tmp)?);
        file.write_all(MAGIC)?;
        let mut out = BufWriter::new(DeflateEncoder::new(file, Compression::fast()));
        put_str(&mut out, &scope_of(config))?;

        let dirs: Vec<&str> = table.dir_paths().collect();
        out.write_all(&(dirs.len() as u32).to_le_bytes())?;
        for dir in dirs {
            put_str(&mut out, dir)?;
        }
        out.write_all(&(table.len() as u32).to_le_bytes())?;
        for row in table.rows() {
            out.write_all(&row.dir_idx.to_le_bytes())?;
            out.write_all(&row.size.to_le_bytes())?;
            out.write_all(&row.modified_secs.to_le_bytes())?;
            out.write_all(&[u8::from(row.is_dir)])?;
            put_str(&mut out, row.name)?;
            match row.content {
                Some(text) => put_str(&mut out, text)?,
                None => out.write_all(&NO_CONTENT.to_le_bytes())?,
            }
        }
        out.into_inner()
            .map_err(io::IntoInnerError::into_error)?
            .finish()?
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Loads a snapshot written by [`save_table`]; `None` if missing, damaged, or for other settings.
pub fn load_table(path: &Path, config: &SearchConfig) -> Option<FileTable> {
    read_table(path, config).ok()
}

fn read_table(path: &Path, config: &SearchConfig) -> io::Result<FileTable> {
    let mut file = BufReader::new(File::open(path)?);
    if &get::<8>(&mut file)? != MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut input = BufReader::new(DeflateDecoder::new(file));
    let len = get_u32(&mut input)?;
    if get_str(&mut input, len)? != scope_of(config) {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let mut table = FileTable::new();
    let dirs = get_u32(&mut input)?;
    for _ in 0..dirs {
        let len = get_u32(&mut input)?;
        table.push_dir(get_str(&mut input, len)?);
    }
    let rows = get_u32(&mut input)?;
    for _ in 0..rows {
        let dir_idx = get_u32(&mut input)?;
        let size = u64::from_le_bytes(get(&mut input)?);
        let modified_secs = i64::from_le_bytes(get(&mut input)?);
        let is_dir = get::<1>(&mut input)?[0] != 0;
        let name_len = get_u32(&mut input)?;
        let name = get_str(&mut input, name_len)?;
        let content = match get_u32(&mut input)? {
            NO_CONTENT => None,
            len => Some(get_str(&mut input, len)?),
        };
        if dir_idx >= dirs {
            return Err(io::ErrorKind::InvalidData.into());
        }
        table.push_entry(
            dir_idx,
            &name,
            size,
            modified_secs,
            is_dir,
            content.as_deref(),
        );
    }
    Ok(table)
}
