//! Minimal read-only ZIP reader (stored + deflate) for GitHub's run-log archives
//! (src/main/util/zip.ts): entries are located through the central directory.

use std::io::Read;

pub struct ZipEntry<'a> {
    pub name: String,
    buf: &'a [u8],
    local: usize,
    method: u16,
    csize: usize,
    max: usize,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

const EOCD: u32 = 0x0605_4b50;
const CEN: u32 = 0x0201_4b50;
const LOC: u32 = 0x0403_4b50;

/// `readZip`: the archive's files (folders left out). Errors carry the original's messages.
pub fn read_zip(buf: &[u8], max_entry_bytes: usize) -> Result<Vec<ZipEntry<'_>>, String> {
    let mut eocd = None;
    if buf.len() >= 22 {
        let lowest = (buf.len() - 22).saturating_sub(65_535);
        let mut i = buf.len() - 22;
        loop {
            if u32_at(buf, i) == Some(EOCD) {
                eocd = Some(i);
                break;
            }
            if i == lowest {
                break;
            }
            i -= 1;
        }
    }
    let eocd = eocd.ok_or("Not a ZIP archive")?;
    let corrupt = || "Corrupt ZIP central directory".to_string();
    let count = u16_at(buf, eocd + 10).ok_or_else(corrupt)?;
    let mut p = u32_at(buf, eocd + 16).ok_or_else(corrupt)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if p + 46 > buf.len() || u32_at(buf, p) != Some(CEN) {
            return Err(corrupt());
        }
        let flags = u16_at(buf, p + 8).unwrap();
        let method = u16_at(buf, p + 10).unwrap();
        let csize = u32_at(buf, p + 20).unwrap() as usize;
        let name_len = u16_at(buf, p + 28).unwrap() as usize;
        let extra_len = u16_at(buf, p + 30).unwrap() as usize;
        let comment_len = u16_at(buf, p + 32).unwrap() as usize;
        let local = u32_at(buf, p + 42).unwrap() as usize;
        let raw = buf.get(p + 46..p + 46 + name_len).ok_or_else(corrupt)?;
        let name = if flags & 0x800 != 0 {
            String::from_utf8_lossy(raw).into_owned()
        } else {
            raw.iter().map(|&b| b as char).collect()
        };
        p += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue;
        }
        out.push(ZipEntry {
            name,
            buf,
            local,
            method,
            csize,
            max: max_entry_bytes,
        });
    }
    Ok(out)
}

impl ZipEntry<'_> {
    pub fn read(&self) -> Result<Vec<u8>, String> {
        let b = self.buf;
        if u32_at(b, self.local) != Some(LOC) {
            return Err(format!("Corrupt ZIP entry {}", self.name));
        }
        let start = self.local
            + 30
            + u16_at(b, self.local + 26).unwrap_or(0) as usize
            + u16_at(b, self.local + 28).unwrap_or(0) as usize;
        let end = (start + self.csize).min(b.len());
        let data = b.get(start.min(end)..end).unwrap_or(&[]);
        match self.method {
            0 => Ok(data[..data.len().min(self.max)].to_vec()),
            8 => {
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(data)
                    .take(self.max as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|e| e.to_string())?;
                if out.len() > self.max {
                    return Err(
                        "Cannot create a Buffer larger than the maximum output length".into(),
                    );
                }
                Ok(out)
            }
            m => Err(format!(
                "Unsupported ZIP compression ({m}) for {}",
                self.name
            )),
        }
    }
}
