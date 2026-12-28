//! Just enough of ELF32 (little-endian, ARM) to take the loader's image out of its ELF file:
//! the entry point, the loadable segments, and the bytes of each.

/// A loadable segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub paddr: u32,
    pub filesz: u32,
    pub memsz: u32,
    pub data: Vec<u8>,
}

/// The parts of an ELF file the image builder uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf {
    pub entry: u32,
    pub segments: Vec<Segment>,
}

fn u16le(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn u32le(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Parses an ELF32 ARM executable.
pub fn parse(b: &[u8]) -> Result<Elf, String> {
    if b.get(0..4) != Some(b"\x7fELF") || b.get(4) != Some(&1) || b.get(5) != Some(&1) {
        return Err("not a 32-bit little-endian ELF file".into());
    }
    if u16le(b, 16) != Some(2) || u16le(b, 18) != Some(40) {
        return Err("not an ARM executable".into());
    }
    let entry = u32le(b, 24).ok_or("truncated")?;
    let phoff = u32le(b, 28).ok_or("truncated")? as usize;
    let phentsize = u16le(b, 42).ok_or("truncated")? as usize;
    let phnum = u16le(b, 44).ok_or("truncated")? as usize;
    if phentsize < 32 {
        return Err("bad program header size".into());
    }
    let mut segments = Vec::new();
    for i in 0..phnum {
        let p = phoff + i * phentsize;
        let field = |k: usize| u32le(b, p + 4 * k).ok_or_else(|| "truncated program header".to_string());
        if field(0)? != 1 {
            continue; // not PT_LOAD
        }
        let offset = field(1)? as usize;
        let paddr = field(3)?;
        let filesz = field(4)?;
        let memsz = field(5)?;
        let data = b.get(offset..offset + filesz as usize).ok_or("segment past the end of the file")?.to_vec();
        segments.push(Segment { paddr, filesz, memsz, data });
    }
    Ok(Elf { entry, segments })
}
