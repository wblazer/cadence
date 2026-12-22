use anyhow::{Result, ensure};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
};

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
    offset: u32,
    name: String,
    size: u32,
    written: u32,
    crc: u32,
}

impl Member {
    fn start(&self) -> u64 {
        self.offset as u64 + 30 + self.name.len() as u64
    }

    fn header(&self, central: bool) -> Vec<u8> {
        let mut h = Vec::with_capacity(46 + self.name.len());
        if central {
            h.extend(b"PK\x01\x02");
            let unix_creator = 0x0314u16;
            h.extend(unix_creator.to_le_bytes());
        } else {
            h.extend(b"PK\x03\x04");
        }
        let utf8 = 1 << 11;
        let jan_1_1980 = 0x21;
        for field in [20u16, utf8, 0, 0, jan_1_1980] {
            h.extend(field.to_le_bytes());
        }
        h.extend((!self.crc).to_le_bytes());
        h.extend(self.size.to_le_bytes());
        h.extend(self.size.to_le_bytes());
        h.extend((self.name.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        if central {
            h.extend([0; 6]);
            h.extend((0o100644u32 << 16).to_le_bytes());
            h.extend(self.offset.to_le_bytes());
        }
        h.extend(self.name.as_bytes());
        h
    }
}

pub(super) struct Archive<'a> {
    file: &'a mut File,
    entries: Vec<Member>,
    next: u64,
}

impl<'a> Archive<'a> {
    pub fn new(file: &'a mut File) -> Result<Self> {
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() == 0,
            "Expected an empty temporary file"
        );
        Ok(Self {
            file,
            entries: Vec::new(),
            next: 0,
        })
    }

    pub fn reserve(&mut self, name: &str, size: u64) -> Result<usize> {
        let end = self.next + 30 + name.len() as u64 + size;
        ensure!(end < u32::MAX as u64, "Stem ZIP exceeds 4 GiB");
        let index = self.entries.len();
        self.entries.push(Member {
            offset: self.next as u32,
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
        self.file
            .seek(SeekFrom::Start(m.start() + m.written as u64))?;
        self.file.write_all(data)?;
        m.crc = crc32(m.crc, data);
        m.written += data.len() as u32;
        Ok(())
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let index = self.reserve(name, data.len() as u64)?;
        self.append(index, data)
    }

    pub fn finish(self) -> Result<()> {
        ensure!(
            self.file.metadata()?.len() == self.next,
            "Incomplete or non-seekable stem archive"
        );
        ensure!(
            self.entries.len() < u16::MAX as usize,
            "Too many files for a standard stem ZIP. Solo fewer outputs."
        );
        let count = self.entries.len() as u16;
        let mut directory = Vec::new();
        for m in self.entries {
            ensure!(m.written == m.size, "Incomplete ZIP entry: {}", m.name);
            self.file.seek(SeekFrom::Start(m.offset.into()))?;
            self.file.write_all(&m.header(false))?;
            directory.extend(m.header(true));
        }
        let length = directory.len() as u32;
        directory.extend(b"PK\x05\x06");
        directory.extend([0; 4]);
        directory.extend(count.to_le_bytes());
        directory.extend(count.to_le_bytes());
        directory.extend(length.to_le_bytes());
        directory.extend((self.next as u32).to_le_bytes());
        directory.extend(0u16.to_le_bytes());
        let size = self.next + directory.len() as u64;
        ensure!(size < u32::MAX as u64, "Stem ZIP exceeds 4 GiB");
        self.file.seek(SeekFrom::Start(self.next))?;
        self.file.write_all(&directory)?;
        self.file.flush()?;
        ensure!(
            self.file.metadata()?.len() == size,
            "Incorrect stem archive length"
        );
        Ok(())
    }
}

#[test]
fn standard_crc_across_blocks() {
    assert_eq!(!crc32(crc32(!0, b"1234"), b"56789"), 0xcbf43926);
}
