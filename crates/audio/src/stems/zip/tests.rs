use super::*;

fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn sentinel_offsets_use_only_the_offset_extra_field() {
    let mut file = tempfile::tempfile().unwrap();
    for offset in [OFFSET_LIMIT - 1, OFFSET_LIMIT, OFFSET_LIMIT + 1, 1 << 41] {
        let mut zip = Archive::new(&mut file, u64::MAX).unwrap();
        zip.next = offset;
        zip.reserve("A", 77).unwrap();
        let m = &zip.entries[0];
        let local = m.header(false);
        let central = m.header(true);
        assert_eq!(local.len(), 31);
        assert_eq!(m.start(), offset + 31);
        assert_eq!(le32(&local, 18), 77);
        assert_eq!(le32(&central, 20), 77);
        assert_eq!(le32(&central, 24), 77);
        assert_eq!(le32(&central, 42), offset.min(OFFSET_LIMIT) as u32);
        if offset < OFFSET_LIMIT {
            assert_eq!(central.len(), 47);
            assert_eq!(local[4], 20);
        } else {
            assert_eq!(local[4], 45);
            assert_eq!(&central[30..32], &[12, 0]);
            assert_eq!(&central[47..51], &[1, 0, 8, 0]);
            assert_eq!(le64(&central, 51), offset);
        }
    }
}

#[test]
fn zip64_directory_length_start_and_count_do_not_wrap() {
    let last = u16::MAX as u64;
    assert_eq!(footer(last - 1, 50, OFFSET_LIMIT - 73, false).0.len(), 22);
    for (count, length, start) in [
        (last - 1, 50, OFFSET_LIMIT - 72),
        (last, 55, 1),
        (last + 1, 70, 1),
        (4, OFFSET_LIMIT, 30),
        (4, OFFSET_LIMIT + 1, OFFSET_LIMIT + 1),
        (4, 300, OFFSET_LIMIT),
    ] {
        let (data, wide) = footer(count, length, start, false);
        assert!(wide);
        assert_eq!(data.len(), 98);
        assert_eq!(&data[0..4], b"PK\x06\x06");
        assert_eq!(le64(&data, 4), 44);
        assert_eq!(le64(&data, 24), count);
        assert_eq!(le64(&data, 32), count);
        assert_eq!(le64(&data, 40), length);
        assert_eq!(le64(&data, 48), start);
        assert_eq!(&data[56..60], b"PK\x06\x07");
        assert_eq!(le64(&data, 64), start + length);
        assert_eq!(le32(&data, 72), 1);
        assert_eq!(&data[76..80], b"PK\x05\x06");
        assert_eq!(le32(&data, 84), (count.min(last) * 65537) as u32);
        assert_eq!(le32(&data, 88), length.min(OFFSET_LIMIT) as u32);
        assert_eq!(le32(&data, 92), start.min(OFFSET_LIMIT) as u32);
    }
}

#[test]
fn invalid_entries_and_directory_overruns_fail_closed() {
    let mut file = tempfile::tempfile().unwrap();
    let mut zip = Archive::new(&mut file, i64::MAX as u64).unwrap();
    assert!(zip.reserve("bad", OFFSET_LIMIT).is_err());
    assert!(zip.reserve(&"x".repeat(65536), 1).is_err());
    zip.next = i64::MAX as u64 - 30;
    assert!(zip.reserve("bad", 1).is_err());
    zip.next = 0;
    let index = zip.reserve("short", 4).unwrap();
    assert!(zip.append(index, b"long!").is_err());
    zip.add("last", b"x").unwrap();
    assert!(zip.finish().unwrap_err().to_string().contains("short"));
    let mut file = tempfile::tempfile().unwrap();
    let mut zip = Archive::new(&mut file, 32).unwrap();
    zip.add("a", b"x").unwrap();
    assert!(zip.finish().is_err());
    assert_eq!(file.metadata().unwrap().len(), 32);
}

#[cfg(target_os = "linux")]
#[test]
fn space_is_rechecked_before_crossing_a_write_interval() {
    let mut file = tempfile::tempfile().unwrap();
    let mut zip = Archive::new(&mut file, i64::MAX as u64).unwrap();
    zip.written = SPACE_INTERVAL - 1;
    let err = zip.add("a", b"x").unwrap_err();
    assert!(err.to_string().contains("free space"));
    assert_eq!(file.metadata().unwrap().len(), 0);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a sparse filesystem, python3 and unzip"]
fn zip64_external_offset_readers() {
    use std::{os::unix::fs::MetadataExt, process::Command};
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let mut zip = Archive::new(file.as_file_mut(), OFFSET_LIMIT + 4096).unwrap();
    zip.add("start", b"begin").unwrap();
    zip.next = OFFSET_LIMIT;
    zip.add("edge", b"boundary").unwrap();
    zip.add("after", b"beyond").unwrap();
    assert!(zip.finish().unwrap());
    let meta = file.as_file().metadata().unwrap();
    assert!(meta.blocks() * 512 < 1 << 20);
    println!(
        "Sparse ZIP: {} logical bytes, {} allocated",
        meta.len(),
        meta.blocks() * 512
    );
    let script = r#"
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    assert [z.read(i) for i in z.infolist()] == [b'begin', b'boundary', b'beyond']
    assert [i.header_offset for i in z.infolist()] == [0, 0xffffffff, 0xffffffff + 42]
    print('ZIP64 offsets:', [(i.filename, i.header_offset, i.file_size) for i in z.infolist()])
"#;
    assert!(
        Command::new("python3")
            .args(["-I", "-c", script])
            .arg(file.path())
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("unzip")
            .arg("-t")
            .arg(file.path())
            .status()
            .unwrap()
            .success()
    );
}
