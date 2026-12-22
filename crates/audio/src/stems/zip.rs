use anyhow::{Result, ensure};
use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
};

#[cfg(test)]
mod tests;

pub(super) const OFFSET_LIMIT: u64 = u32::MAX as u64;
#[cfg(unix)]
const SPACE_INTERVAL: u64 = 64 << 20;

const CRC: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut v = i as u32;
        let mut bit = 0;
        while bit < 8 {
            v = (v >> 1) ^ ((v & 1) * 0xedb88320);
            bit += 1;
        }
        table[i] = v;
        i += 1;
    }
    table
};

fn crc32(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc = CRC[((crc as u8) ^ b) as usize] ^ (crc >> 8);
    }
    crc
}

struct Member {
    offset: u64,
    wide: bool,
    name: String,
    size: u32,
    written: u32,
    crc: u32,
}

impl Member {
    fn start(&self) -> u64 {
        self.offset + 30 + self.name.len() as u64
    }

    fn header(&self, central: bool) -> Vec<u8> {
        let version = if self.wide { 45u16 } else { 20 };
        let extra = if central && self.wide { 12u16 } else { 0 };
        let mut h = Vec::with_capacity(46 + self.name.len() + extra as usize);
        if central {
            h.extend(b"PK\x01\x02");
            let unix_creator = 0x0300 | version;
            h.extend(unix_creator.to_le_bytes());
        } else {
            h.extend(b"PK\x03\x04");
        }
        let utf8 = 1 << 11;
        let jan_1_1980 = 0x21;
        for field in [version, utf8, 0, 0, jan_1_1980] {
            h.extend(field.to_le_bytes());
        }
        h.extend((!self.crc).to_le_bytes());
        h.extend(self.size.to_le_bytes());
        h.extend(self.size.to_le_bytes());
        h.extend((self.name.len() as u16).to_le_bytes());
        h.extend(extra.to_le_bytes());
        if central {
            h.extend([0; 6]);
            h.extend((0o100644u32 << 16).to_le_bytes());
            let offset = if self.wide {
                u32::MAX
            } else {
                self.offset as u32
            };
            h.extend(offset.to_le_bytes());
        }
        h.extend(self.name.as_bytes());
        if extra != 0 {
            h.extend(1u16.to_le_bytes());
            h.extend(8u16.to_le_bytes());
            h.extend(self.offset.to_le_bytes());
        }
        h
    }
}

fn footer(count: u64, length: u64, start: u64, wide: bool) -> (Vec<u8>, bool) {
    let end = start + length;
    let zip64 = wide || count >= u16::MAX as u64 || end + 22 >= OFFSET_LIMIT;
    let mut out = Vec::with_capacity(98);
    if zip64 {
        out.extend(b"PK\x06\x06");
        out.extend(44u64.to_le_bytes());
        out.extend(0x032du16.to_le_bytes());
        out.extend(45u16.to_le_bytes());
        out.extend([0; 8]);
        for value in [count, count, length, start] {
            out.extend(value.to_le_bytes());
        }
        out.extend(b"PK\x06\x07");
        out.extend([0; 4]);
        out.extend(end.to_le_bytes());
        out.extend(1u32.to_le_bytes());
    }
    let count = count.min(u16::MAX as u64) as u16;
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((length.min(OFFSET_LIMIT) as u32).to_le_bytes());
    out.extend((start.min(OFFSET_LIMIT) as u32).to_le_bytes());
    out.extend(0u16.to_le_bytes());
    (out, zip64)
}

pub(super) struct Archive<'a> {
    file: &'a mut File,
    entries: Vec<Member>,
    next: u64,
    budget: u64,
    written: u64,
    pub(super) offset_limit: u64,
}

impl<'a> Archive<'a> {
    pub fn new(file: &'a mut File, budget: u64) -> Result<Self> {
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() == 0,
            "Expected an empty temporary file"
        );
        Ok(Self {
            file,
            entries: Vec::new(),
            next: 0,
            budget: budget.min(i64::MAX as u64),
            written: 0,
            offset_limit: OFFSET_LIMIT,
        })
    }

    pub fn reserve(&mut self, name: &str, size: u64) -> Result<usize> {
        ensure!(name.len() <= u16::MAX as usize, "Stem file name too long");
        ensure!(size < OFFSET_LIMIT, "Individual ZIP member exceeds 4 GiB");
        let end = self.next + 30 + name.len() as u64 + size;
        ensure!(end <= self.budget, "Stem ZIP exceeds the approved size");
        let index = self.entries.len();
        self.entries.push(Member {
            offset: self.next,
            wide: self.next >= self.offset_limit,
            name: name.into(),
            size: size as u32,
            written: 0,
            crc: !0,
        });
        self.next = end;
        Ok(index)
    }

    pub fn append(&mut self, index: usize, data: &[u8]) -> Result<()> {
        let m = &mut self.entries[index];
        ensure!(
            data.len() <= (m.size - m.written) as usize,
            "Too much data for {}",
            m.name
        );
        let written = self.written + data.len() as u64;
        #[cfg(unix)]
        if self.budget >= OFFSET_LIMIT && self.written / SPACE_INTERVAL != written / SPACE_INTERVAL
        {
            ensure!(
                super::plan::file_space(self.file)? >= self.budget - self.written,
                "Not enough free space to finish the stem ZIP"
            );
        }
        self.file
            .seek(SeekFrom::Start(m.start() + m.written as u64))?;
        self.file.write_all(data)?;
        self.written = written;
        m.crc = crc32(m.crc, data);
        m.written += data.len() as u32;
        Ok(())
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let index = self.reserve(name, data.len() as u64)?;
        self.append(index, data)
    }

    pub fn finish(self) -> Result<bool> {
        ensure!(
            self.file.metadata()?.len() == self.next,
            "Incomplete or non-seekable stem archive"
        );
        let mut length = 0u64;
        for m in &self.entries {
            ensure!(m.written == m.size, "Incomplete ZIP entry: {}", m.name);
            self.file.seek(SeekFrom::Start(m.offset))?;
            self.file.write_all(&m.header(false))?;
            length += 46 + m.name.len() as u64 + if m.wide { 12 } else { 0 };
        }
        let (footer, zip64) = footer(
            self.entries.len() as u64,
            length,
            self.next,
            self.entries.last().is_some_and(|m| m.wide),
        );
        let size = self.next + length + footer.len() as u64;
        ensure!(size <= self.budget, "Stem ZIP exceeds the approved size");
        self.file.seek(SeekFrom::Start(self.next))?;
        let mut directory = BufWriter::new(&mut *self.file);
        for m in self.entries {
            directory.write_all(&m.header(true))?;
        }
        directory.write_all(&footer)?;
        directory.flush()?;
        drop(directory);
        ensure!(
            self.file.metadata()?.len() == size,
            "Incorrect stem archive length"
        );
        Ok(zip64)
    }
}

#[test]
fn standard_crc_across_blocks() {
    assert_eq!(!crc32(crc32(!0, b"1234"), b"56789"), 0xcbf43926);
}
